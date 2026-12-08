// The MCP bridge's maths runs in Rust (src-tauri/src/mcp_calc): measurements of renders, the palette and look of a
// photo, scopes, dress cleaning, sharpness, and the controllers that move sliders toward a target. This file packs a
// request for the `mcp_calc` command and unpacks its reply. Pixels travel as bytes: `[u32 LE length of the JSON]
// [JSON][blob 0][blob 1]...`, the JSON naming the blob lengths in `_blobs`, both ways.
import { invoke } from '@tauri-apps/api/core';

type Bytes = Uint8Array | Uint8ClampedArray | Float32Array | null | undefined;

const encoder = new TextEncoder();
const decoder = new TextDecoder();

const bytesOf = (b: Bytes): Uint8Array =>
  !b ? new Uint8Array(0) : b instanceof Uint8Array ? b : new Uint8Array(b.buffer, b.byteOffset, b.byteLength);

/** One op of `mcp_calc`, with its blobs both ways. */
export async function calcRaw<T>(op: string, args: Record<string, unknown>, blobs: Bytes[] = []): Promise<{ value: T; blobs: Uint8Array<ArrayBuffer>[] }> {
  const parts = blobs.map(bytesOf);
  const json = encoder.encode(JSON.stringify({ ...args, op, _blobs: parts.map((p) => p.byteLength) }));
  const body = new Uint8Array(4 + json.byteLength + parts.reduce((n, p) => n + p.byteLength, 0));
  new DataView(body.buffer).setUint32(0, json.byteLength, true);
  body.set(json, 4);
  let at = 4 + json.byteLength;
  for (const p of parts) {
    body.set(p, at);
    at += p.byteLength;
  }
  let reply: ArrayBuffer;
  try {
    reply = await invoke<ArrayBuffer>('mcp_calc', body);
  } catch (e) {
    throw e instanceof Error ? e : new Error(String(e));
  }
  const bytes = new Uint8Array(reply);
  const n = new DataView(reply).getUint32(0, true);
  const head = JSON.parse(decoder.decode(bytes.subarray(4, 4 + n))) as { value: T; _blobs: number[] };
  let from = 4 + n;
  const out = head._blobs.map((len) => {
    const b = bytes.slice(from, from + len);
    from += len;
    return b;
  });
  return { value: head.value, blobs: out };
}

export const calc = async <T>(op: string, args: Record<string, unknown>, blobs: Bytes[] = []): Promise<T> =>
  (await calcRaw<T>(op, args, blobs)).value;

/** RGBA pixels as a canvas gives them. */
export type Pixels = { data: Uint8ClampedArray; width: number; height: number };

export const pixelsOf = (canvas: HTMLCanvasElement): Pixels => {
  const data = (canvas.getContext('2d') as CanvasRenderingContext2D).getImageData(0, 0, canvas.width, canvas.height).data;
  return { data, width: canvas.width, height: canvas.height };
};

const size = (p: Pixels) => ({ width: p.width, height: p.height });

// ---------- what the Rust side returns ----------

/** [warm, green]: warm = R - B, green = G - (R + B) / 2, on the 0-255 scale. Positive warm is orange, negative blue. */
export type Chroma = [number, number];

export type Look = {
  luma: { p5: number; p25: number; p50: number; p75: number; p95: number };
  /** Mean HSV saturation, percent. */
  saturation: number;
  shadows: Chroma;
  mids: Chroma;
  highlights: Chroma;
};

/** Where one photo should end up. Colours are the midtone cast and the shadow and highlight casts RELATIVE to it. */
export type Targets = {
  p5: number;
  p25: number;
  p50: number;
  p75: number;
  p95: number;
  saturation: number;
  mids: Chroma;
  dShadows: Chroma;
  dHighlights: Chroma;
};

/** How far each family moves toward the reference: 0 leaves the photo as it is, 1 copies the reference. */
export type Mix = { tone: number; color: number; grading: number; saturation: number };

export type Brief = { shadows_p5: number; brightness_p50: number; highlights_p95: number; warm: number; green: number; saturation_pct: number };

export type Band = { share: number; sat: number; lum: number; hue: number };
export type Ends = { level: number; rgb: [number, number, number]; cast: Chroma };
export type Palette = { whites: Ends | null; blacks: Ends | null; bands: Record<string, Band>; colored: number };

/** A render's look and palette, with the numbers and words the replies quote. */
export type Reading = {
  look: Look;
  brief: Brief;
  look_numbers: Record<string, unknown>;
  look_words: string[];
  palette: Palette;
  palette_numbers: Record<string, unknown>;
  palette_words: string[];
};

export type Stats = {
  mean_rgb: number[];
  luminance: { mean: number; p5: number; p50: number; p95: number };
  clipped_shadows_pct: number;
  clipped_highlights_pct: number;
  saturation_pct: number;
  warm_minus_cool: number;
  note: string;
};

export type Detail = { exposure_stops: number; hue_deg: number } & Record<string, unknown>;

export type Coverage = {
  coverage_pct: number;
  empty: boolean;
  bbox: { x: number; y: number; width: number; height: number } | null;
  centroid: { x: number; y: number } | null;
};

export type MaskReport = Coverage & { inside_mask: Stats | null; outside_mask: Stats | null };

/** A slider controller's state; the Rust side fills in what it learns. */
export type Knob = { value: number; min: number; max: number; gain: number; max_step: number } & Record<string, unknown>;

export const knob = (value: number, min: number, max: number, gain: number, maxStep: number): Knob => ({ value, min, max, gain, max_step: maxStep });

// ---------- pixels ----------

export const readPixels = (p: Pixels) => calc<Reading>('read', size(p), [p.data]);

export const measurePixels = (p: Pixels, weights: Float32Array | null, invert: boolean, want: { detail?: boolean; grid?: boolean } = {}) =>
  calc<{ stats: Stats | null; detail?: Detail | null; grid?: number[][] }>('measure', { ...size(p), invert, ...want }, [p.data, weights]);

/** Coverage of an overlay drawn at the render's size, and the weights that cut the mask out of the render. */
export const coverageOf = async (overlay: Uint8ClampedArray | null, width: number, height: number) => {
  const out = await calcRaw<Coverage>('coverage', { width, height }, [overlay]);
  const w = out.blobs[0];
  return { summary: out.value, weights: new Float32Array(w.buffer, w.byteOffset, w.byteLength / 4) };
};

export const maskReportOf = (base: Pixels, overlay: Uint8ClampedArray | null) => calc<MaskReport>('mask_report', size(base), [base.data, overlay]);

export const looksIncomplete = (p: Pixels) => calc<boolean>('incomplete', size(p), [p.data]);

export type ScopeTile = { name: string; width: number; height: number; pixels: Uint8ClampedArray<ArrayBuffer> };
export type ScopeFigures = {
  false_color_share_pct: Record<string, number>;
  vectorscope: Record<string, unknown>;
  hists: { luma: number[]; r: number[]; g: number[]; b: number[] } | null;
};

export const scopesOf = async (p: Pixels, weights: Float32Array | null, invert: boolean, which: string[]) => {
  const out = await calcRaw<(ScopeFigures & { tiles: Array<{ name: string; width: number; height: number }> }) | null>('scopes', { ...size(p), invert, which }, [p.data, weights]);
  if (!out.value) return null;
  const tiles: ScopeTile[] = out.value.tiles.map((t, i) => ({ ...t, pixels: new Uint8ClampedArray(out.blobs[i].buffer, out.blobs[i].byteOffset, out.blobs[i].byteLength) }));
  return { ...out.value, tiles };
};

export const cleanDressOf = async (gray: Uint8Array, photo: Pixels, options: Record<string, unknown>) => {
  const out = await calcRaw<Record<string, unknown>>('clean_dress', { ...size(photo), options }, [gray, photo.data]);
  return { report: out.value, keep: out.blobs[0] };
};

export const assessPixels = (frame: Pixels, faceMask: Uint8Array | null) => calc<Record<string, unknown>>('assess', size(frame), [frame.data, faceMask]);
