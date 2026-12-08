// Writes the fixtures the Rust tests of mcp_calc compare against: the TypeScript of the bridge as it was at BASE (read
// from git, so this keeps working after that code left the webview), run on seeded synthetic images. The images are
// rebuilt in Rust from the same seeds (tests.rs), so only the figures are stored.
//
//   node src-tauri/src/mcp_calc/fixtures/generate.mjs
//
// esbuild comes from the repository's node_modules.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createRequire } from 'node:module';

const BASE = '92d83fa0';
const here = dirname(fileURLToPath(import.meta.url));
const top = execFileSync('git', ['rev-parse', '--show-toplevel'], { cwd: here }).toString().trim();
const show = (p) => execFileSync('git', ['show', `${BASE}:${p}`], { cwd: top, maxBuffer: 1 << 26 }).toString();
const esbuild = createRequire(join(here, 'x.js'))('esbuild');

// ---------- cutting the pure parts out of the bridge source ----------
const skipString = (s, i, q) => {
  for (i++; i < s.length; i++) {
    if (s[i] === '\\') i++;
    else if (s[i] === q) return i;
  }
  throw new Error('unterminated string');
};
const skipTemplate = (s, i) => {
  for (i++; i < s.length; i++) {
    if (s[i] === '\\') i++;
    else if (s[i] === '`') return i;
    else if (s[i] === '$' && s[i + 1] === '{') i = matchClose(s, i + 1);
  }
  throw new Error('unterminated template');
};
// Index of the bracket that closes the one at `open`.
function matchClose(s, open) {
  let depth = 0;
  for (let i = open; i < s.length; i++) {
    const c = s[i];
    if (c === '/' && s[i + 1] === '/') i = s.indexOf('\n', i);
    else if (c === '/' && s[i + 1] === '*') i = s.indexOf('*/', i) + 1;
    else if (c === '"' || c === "'") i = skipString(s, i, c);
    else if (c === '`') i = skipTemplate(s, i);
    else if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c) && --depth === 0) return i;
  }
  throw new Error('unbalanced');
}
// `const name = ...;` as written in the source.
const statement = (s, marker) => {
  const at = s.indexOf(marker);
  if (at < 0) throw new Error(`not found: ${marker}`);
  for (let i = at + marker.length; i < s.length; i++) {
    const c = s[i];
    if (c === '"' || c === "'") i = skipString(s, i, c);
    else if (c === '`') i = skipTemplate(s, i);
    else if ('([{'.includes(c)) i = matchClose(s, i);
    else if (c === ';') return s.slice(at, i + 1);
  }
  throw new Error(`no end: ${marker}`);
};
// The inside of the block that `marker` opens.
const block = (s, marker) => {
  const at = s.indexOf(marker);
  if (at < 0) throw new Error(`not found: ${marker}`);
  const open = s.indexOf('{', at + marker.length - 1);
  return s.slice(open + 1, matchClose(s, open));
};

const bridge = show('src/hooks/useMcpBridge.ts');
const pure = bridge.slice(bridge.indexOf('type Args = Record<string, any>;'), bridge.indexOf('export function useMcpBridge('));
const inner = ['const toPixelParams = ', 'const toLines = ', 'const brief = ', 'const solveStyle = ', 'const assessOne = '].map((m) => statement(bridge, m)).join('\n');
const autoGrade = block(bridge, "case 'auto_grade': {");

const work = mkdtempSync(join(tmpdir(), 'mcp-calc-fixtures-'));
writeFileSync(join(work, 'mcpLook.ts'), show('src/hooks/mcpLook.ts'));
writeFileSync(join(work, 'mcpPalette.ts'), show('src/hooks/mcpPalette.ts'));
writeFileSync(
  join(work, 'bridge.ts'),
  `// @ts-nocheck
import { Grade, Knob, coherent, describeLook, lookNumbers, lookOf, spreadOf, targetFor } from './mcpLook';
import { adviceFor, describePalette, paletteNumbers, paletteOf } from './mcpPalette';
const Mask = { Linear: 'linear', Radial: 'radial' };
const INITIAL_ADJUSTMENTS = { aspectRatio: null };
const Invokes = { GenerateAiFaceMask: 'generate_ai_face_mask' };
const getTransformAdjustments = (a) => a;
const getOriginalAdjustments = (a) => a;
const uuidv4 = () => 'id';
${pure}
export const hookParts = (env) => {
  const { lookAt, render, handle, entryFor, editor, invoke, adjustmentsFor } = env;
  ${inner}
  return { toPixelParams, toLines, brief, solveStyle, assessOne };
};
export async function autoGrade(args, env) {
  const { entryFor, activeReady, editor, resolveRegion, render, regionPixels, statsOf, regionDetail, findMask, handle, root } = env;
  ${autoGrade}
}
export { statsOf, regionDetail, coverageOf, lumaGrid, looksIncomplete, drawScopes, cleanDress, rankAssessments, SCOPE_NAMES };
export { Grade, Knob, coherent, describeLook, lookNumbers, lookOf, spreadOf, targetFor, adviceFor, describePalette, paletteNumbers, paletteOf };
`,
);
const outFile = join(work, 'bridge.mjs');
esbuild.buildSync({ entryPoints: [join(work, 'bridge.ts')], bundle: true, format: 'esm', platform: 'node', outfile: outFile, logLevel: 'error' });

// ---------- a canvas that only holds pixels ----------
class FakeImageData {
  constructor(a, b, c) {
    if (typeof a === 'number') Object.assign(this, { width: a, height: b, data: new Uint8ClampedArray(a * b * 4) });
    else Object.assign(this, { data: a, width: b, height: c });
  }
}
globalThis.ImageData = FakeImageData;
const log = { puts: [], rects: [] };
const makeCanvas = (width = 0, height = 0, data = null) => {
  const canvas = { width, height, data };
  const ctx = new Proxy(
    { fillStyle: '' },
    {
      get(t, k) {
        if (k === 'getImageData') {
          return (x, y, w, h) => {
            const out = new Uint8ClampedArray(w * h * 4);
            for (let yy = 0; yy < h; yy++)
              for (let xx = 0; xx < w; xx++) {
                const sx = x + xx, sy = y + yy;
                if (sx < 0 || sy < 0 || sx >= canvas.width || sy >= canvas.height) continue;
                for (let c = 0; c < 4; c++) out[(yy * w + xx) * 4 + c] = canvas.data[(sy * canvas.width + sx) * 4 + c];
              }
            return new FakeImageData(out, w, h);
          };
        }
        if (k === 'createImageData') return (w, h) => new FakeImageData(w, h);
        if (k === 'putImageData') return (img) => log.puts.push({ width: img.width, height: img.height, hash: fnv(img.data) });
        if (k === 'drawImage') {
          return (src, ...a) => {
            // Only a copy of a whole picture onto a canvas of its size is modelled.
            const [W, H] = [canvas.width, canvas.height];
            const sameSize = src.width === W && src.height === H;
            const whole = a.length === 2 ? a[0] === 0 && a[1] === 0
              : a.length === 4 ? a.join() === [0, 0, W, H].join()
              : a.join() === [0, 0, W, H, 0, 0, W, H].join();
            if (src.data && sameSize && whole) canvas.data.set(src.data);
          };
        }
        if (k === 'fillRect') return (x, y, w, h) => log.rects.push({ style: t.fillStyle, h });
        if (k in t) return t[k];
        return () => {};
      },
      set(t, k, v) {
        t[k] = v;
        return true;
      },
    },
  );
  canvas.getContext = () => {
    canvas.width = Math.trunc(canvas.width);
    canvas.height = Math.trunc(canvas.height);
    if (!canvas.data) canvas.data = new Uint8ClampedArray(canvas.width * canvas.height * 4);
    return ctx;
  };
  return canvas;
};
globalThis.document = { createElement: () => makeCanvas() };

const B = await import(pathToFileURL(outFile).href);
rmSync(work, { recursive: true, force: true });

// ---------- seeded images (tests.rs builds the same ones) ----------
function fnv(bytes) {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) h = Math.imul(h ^ bytes[i], 16777619) >>> 0;
  return h;
}
const mulberry32 = (seed) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
const inEllipse = (fx, fy, cx, cy, rx, ry) => {
  const dx = (fx - cx) / rx, dy = (fy - cy) / ry;
  return dx * dx + dy * dy <= 1;
};
const STRIPE = [[220, 40, 40], [230, 140, 30], [220, 210, 40], [40, 190, 60], [40, 200, 200], [50, 80, 220], [150, 60, 210], [210, 50, 160]];
function scene(seed, W, H, warm) {
  const rnd = mulberry32(seed);
  const data = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const fx = x / W, fy = y / H;
      let r, g, b;
      if (fy < 0.4) { r = 90 + 80 * fy; g = 120 + 60 * fy; b = 200 - 40 * fy; }
      else { r = 50 + 30 * fx; g = 110 + 40 * fy; b = 40 + 20 * fx; }
      if (fy >= 0.42 && fy < 0.5) [r, g, b] = STRIPE[Math.floor(fx * 8)];
      if (inEllipse(fx, fy, 0.5, 0.65, 0.2, 0.3)) { r = 235 - 25 * fy; g = 236 - 20 * fy; b = 240 - 10 * fx; }
      if (inEllipse(fx, fy, 0.5, 0.25, 0.07, 0.09)) { r = 205; g = 150; b = 120; }
      if (inEllipse(fx, fy, 0.5, 0.17, 0.09, 0.05)) { r = 30; g = 22; b = 18; }
      if (inEllipse(fx, fy, 0.8, 0.6, 0.06, 0.08)) { r = 200; g = 30; b = 40; }
      if (fx < 0.12 && fy > 0.85) { r = 3; g = 3; b = 4; }
      if (fx > 0.9 && fy < 0.1) { r = 255; g = 255; b = 255; }
      const n1 = rnd() - 0.5, n2 = rnd() - 0.5;
      const o = (y * W + x) * 4;
      data[o] = Math.round(clamp(r + n1 * 24 + warm, 0, 255));
      data[o + 1] = Math.round(clamp(g + n1 * 19 + n2 * 6, 0, 255));
      data[o + 2] = Math.round(clamp(b + n1 * 24 - warm + n2 * 8, 0, 255));
      data[o + 3] = 255;
    }
  }
  return data;
}
// Overlay as the editor draws it: alpha is half the mask intensity.
function overlay(W, H) {
  const data = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      const dx = (x / W - 0.5) / 0.3, dy = (y / H - 0.6) / 0.35;
      const d = dx * dx + dy * dy;
      const o = (y * W + x) * 4;
      data[o] = 255;
      data[o + 3] = d <= 1 ? Math.floor(127 * (1 - d)) + (d < 0.3 ? 128 : 0) : 0;
    }
  return data;
}
// One byte a pixel, 255 inside the ellipses.
function ellipses(W, H, list) {
  const out = new Uint8Array(W * H);
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) if (list.some(([cx, cy, rx, ry]) => inEllipse(x / W, y / H, cx, cy, rx, ry))) out[y * W + x] = 255;
  return out;
}
const FACES = [[0.5, 0.25, 0.08, 0.1], [0.25, 0.3, 0.05, 0.06]];
const SILHOUETTE = [[0.5, 0.55, 0.25, 0.42], [0.85, 0.75, 0.06, 0.1]];
const rgbaOfGray = (gray) => {
  const out = new Uint8ClampedArray(gray.length * 4);
  gray.forEach((v, i) => out.set([v, v, v, 255], i * 4));
  return out;
};
const weightsOf = (W, H) => B.coverageOf({ width: W, height: H, data: overlay(W, H) }, W, H).weights;
const f32hash = (w) => fnv(new Uint8Array(w.buffer, w.byteOffset, w.byteLength));
const write = (name, value) => writeFileSync(join(here, name), JSON.stringify(value, null, 1) + '\n');

// ---------- look and palette ----------
{
  const W = 96, H = 72;
  const shots = [[1, 0], [2, 18], [3, -14]].map(([seed, warm]) => {
    const data = scene(seed, W, H, warm);
    const look = B.lookOf(data, W * H);
    const palette = B.paletteOf(data, W * H);
    return {
      seed, warm, look, palette,
      look_numbers: B.lookNumbers(look), look_words: B.describeLook(look),
      palette_numbers: B.paletteNumbers(palette), palette_words: B.describePalette(palette),
    };
  });
  const advice = [[0, 1], [1, 2], [2, 0], [0, 0]].map(([a, b]) => ({ photo: a, reference: b, tips: B.adviceFor(shots[a].palette, shots[b].palette) }));
  const mixes = [{ tone: 0.8, color: 0.8, grading: 0.4, saturation: 0.8 }, { tone: 1, color: 0, grading: 1, saturation: 0.3 }];
  const targets = mixes.map((mix) => {
    const owns = [1, 2].map((k) => shots[k].look);
    const each = owns.map((own) => B.targetFor(own, shots[0].look, mix));
    return { mix, coherence: 0.5, targets: B.coherent(each, 0.5) };
  });
  write('look_palette.json', { width: W, height: H, shots, advice, targets, spread: B.spreadOf(shots.map((s) => s.look)) });
}

// ---------- statistics, coverage, light map ----------
{
  const W = 96, H = 72;
  const data = scene(7, W, H, 5);
  const canvas = makeCanvas(W, H, data);
  const cov = B.coverageOf({ width: W, height: H, data: overlay(W, H) }, W, H);
  const tiny = makeCanvas(2, 2, scene(8, 2, 2, 0));
  const strip = (W2, H2, kind) => {
    const d = scene(9, W2, H2, 0);
    for (let y = 0; y < H2; y++)
      for (let x = 0; x < W2; x++) {
        const white = kind === 'all' || (kind === 'right' && x >= W2 - Math.max(2, Math.floor(W2 * 0.2))) || (kind === 'bottom' && y >= H2 - Math.max(2, Math.floor(H2 * 0.2)));
        if (white) d.set([255, 255, 255, 255], (y * W2 + x) * 4);
      }
    return { kind, incomplete: B.looksIncomplete({ width: W2, height: H2, data: d }) };
  };
  write('stats.json', {
    width: W, height: H,
    stats: B.statsOf(canvas),
    stats_inside: B.statsOf(canvas, cov.weights),
    stats_outside: B.statsOf(canvas, cov.weights, true),
    detail: B.regionDetail(canvas),
    detail_inside: B.regionDetail(canvas, cov.weights),
    detail_outside: B.regionDetail(canvas, cov.weights, true),
    grid: B.lumaGrid(canvas),
    grid_tiny: B.lumaGrid(tiny),
    coverage: cov.summary,
    weights_hash: f32hash(cov.weights),
    coverage_empty: B.coverageOf(null, 8, 6).summary,
    incomplete: [strip(64, 48, 'none'), strip(64, 48, 'right'), strip(64, 48, 'bottom'), strip(64, 48, 'all'), strip(48, 64, 'right')],
  });
}

// ---------- scopes ----------
{
  const W = 64, H = 48;
  const data = scene(11, W, H, 8);
  const runs = [
    { which: [...B.SCOPE_NAMES], weighted: false, invert: false },
    { which: ['vectorscope', 'false_color', 'luma', 'histogram'], weighted: true, invert: true },
    { which: ['parade', 'rgb_histogram'], weighted: true, invert: false },
  ].map((run) => {
    log.puts = [];
    log.rects = [];
    const out = B.drawScopes(makeCanvas(W, H, data), run.weighted ? weightsOf(W, H) : null, run.invert, run.which);
    return { ...run, false_color_share_pct: out.false_color_share_pct, vectorscope: out.vectorscope, puts: log.puts, bars: log.rects.filter((r) => ['#d8d8d8', 'rgb(255,40,40)', 'rgb(40,255,40)', 'rgb(60,90,255)'].includes(r.style)) };
  });
  write('scopes.json', { width: W, height: H, runs });
}

// ---------- dress ----------
{
  const W = 96, H = 80;
  const rgba = scene(21, W, H, -6);
  const gray = ellipses(W, H, SILHOUETTE);
  const runs = [{}, { chroma_scale: 1.6, dark_ratio: 0.3 }, { region: { x1: 0.2, y1: 0.3, x2: 0.8, y2: 1 }, exclude: [{ x1: 0.4, y1: 0.1, x2: 0.6, y2: 0.35 }] }].map((options) => {
    const out = B.cleanDress(gray, rgba, W, H, options);
    return { options, report: out.report, keep_hash: fnv(out.keep) };
  });
  const none = B.cleanDress(new Uint8Array(W * H), rgba, W, H, {});
  write('dress.json', { width: W, height: H, runs, empty: { report: none.report, keep_hash: fnv(none.keep) } });
}

// ---------- assess ----------
{
  const W = 120, H = 90;
  const frames = [[31, 0, true], [32, 10, false], [33, -10, true]];
  const measured = [];
  for (const [seed, warm, faces] of frames) {
    const frame = { width: W, height: H, data: scene(seed, W, H, warm), close() {} };
    const mask = { width: W, height: H, data: rgbaOfGray(ellipses(W, H, FACES)), close() {} };
    globalThis.fetch = async () => ({ blob: async () => mask });
    globalThis.createImageBitmap = async (x) => x;
    const parts = B.hookParts({
      handle: async () => ({}),
      entryFor: (p) => ({ path: p }),
      editor: () => ({ adjustments: {} }),
      adjustmentsFor: async () => ({}),
      render: async () => frame,
      invoke: async () => (faces ? { maskDataBase64: 'data:mask' } : { noResult: 'none' }),
    });
    const row = await parts.assessOne(`p${seed}.cr2`, true, '', []);
    measured.push({ seed, warm, faces, row });
  }
  const rnd = mulberry32(77);
  const rows = [];
  for (let i = 0; i < 22; i++) {
    const face = rnd() < 0.6;
    const sharp = 20 + rnd() * 400;
    rows.push({
      path: `shots/p${i}.${i % 3 === 0 ? 'JPG' : 'cr2'}`,
      ok: i !== 5,
      ...(i === 5 ? { error: 'bad' } : {}),
      noise_floor: i === 7 ? 900 : Math.round(rnd() * 40 * 10) / 10,
      sharp_global: Math.round(rnd() * 300 * 10) / 10,
      sharp_region: Math.round(sharp * 10) / 10,
      luma_mean: i === 9 ? 20 : i === 10 ? 230 : Math.round(60 + rnd() * 120),
      clipped_shadows_pct: Math.round(rnd() * 8 * 10) / 10,
      clipped_highlights_pct: Math.round(rnd() * 8 * 10) / 10,
      faces: face ? 1 : 0,
      sharp_face: face ? (i === 3 ? 1.5 : Math.round(sharp * (0.2 + rnd()) * 10) / 10) : null,
      ...(face ? { face_area_pct: 2, face_vs_frame: i === 3 ? 0.01 : 0.5 } : {}),
    });
  }
  const input = JSON.parse(JSON.stringify(rows));
  const small = JSON.parse(JSON.stringify(rows.slice(0, 5)));
  const ranked = B.rankAssessments(rows, 2000);
  const rankedSmall = B.rankAssessments(small, 1200);
  write('assess.json', {
    width: W, height: H, measured,
    rank: { input, side: 2000, rows: ranked.ok, reference: ranked.reference, by_group: ranked.by_group, enough: ranked.enough },
    rank_small: { input: input.slice(0, 5), side: 1200, rows: rankedSmall.ok, reference: rankedSmall.reference, by_group: rankedSmall.by_group, enough: rankedSmall.enough },
  });
}

// ---------- mask coordinates ----------
{
  const parts = B.hookParts({});
  const dim = { width: 6000, height: 4000, long: 6000 };
  const cases = [
    ['linear', { startX: 0.1, startY: 0.2, endX: 0.9, endY: 0.8, range: 0.1, feather: 0.4, name: 'x' }],
    ['linear', { startX: 0.5, range: 250 }],
    ['radial', { centerX: 0.5, centerY: 0.4, radiusX: 0.2, radiusY: 0.3, rotation: 15, feather: 0.5 }],
    ['radial', { centerX: '0.5' }],
    ['brush', { startX: 0.5 }],
  ].map(([type, params]) => ({ type, params, out: parts.toPixelParams(type, params, dim) }));
  const lines = [
    { points: [{ x: 0.1, y: 0.2 }, { x: 0.3, y: 0.4 }] },
    { tool: 'eraser', size: 0.05, feather: 0.2, flow: 0.7, points: [{ x: 1, y: 1 }] },
    { tool: 'brush', size: 0.0001, points: [{ x: 0, y: 0 }] },
  ];
  let failure = null;
  try {
    parts.toLines([{ points: [] }], dim);
  } catch (e) {
    failure = e.message;
  }
  write('masks.json', { dim, cases, lines, lines_out: parts.toLines(lines, dim), failure });
}

// ---------- match_style's loop, on a modelled photo ----------
// The photo responds to its sliders by a fixed formula (styleModel, also in tests.rs); the loop decides the sliders.
const styleModel = (base, a) => {
  const e = a.exposure ?? 0, c = (a.contrast ?? 0) / 100;
  const shift = (40 * e) / (1 + Math.abs(e));
  const lum = (v) => Math.round(clamp(v, 0, 255));
  const grade = (zone) => {
    const z = a.colorGrading?.[zone] ?? { hue: 0, saturation: 0 };
    const t = (z.hue * Math.PI) / 180;
    return [z.saturation * 0.9 * Math.cos(t), z.saturation * 0.6 * Math.sin(t)];
  };
  const mids = [base.mids[0] + (a.temperature ?? 0) * 1.1 + e * 0.8, base.mids[1] - (a.tint ?? 0) * 0.7];
  const sh = grade('shadows'), hi = grade('highlights');
  return {
    luma: {
      p5: lum(base.p5 + shift * 0.5 - c * 10 + (a.blacks ?? 0) * 0.25),
      p25: lum(base.p25 + shift * 0.9 - c * 18),
      p50: lum(base.p50 + shift),
      p75: lum(base.p75 + shift * 1.1 + c * 18),
      p95: lum(base.p95 + shift * 1.2 + c * 8 + (a.highlights ?? 0) * 0.3),
    },
    saturation: base.sat + (a.saturation ?? 0) * 0.22 + (a.vibrance ?? 0) * 0.05 + e * 1.5,
    shadows: [mids[0] + base.dsh[0] + sh[0], mids[1] + base.dsh[1] + sh[1]],
    mids,
    highlights: [mids[0] + base.dhi[0] + hi[0], mids[1] + base.dhi[1] + hi[1]],
  };
};
{
  const bases = [
    { p5: 12, p25: 60, p50: 95, p75: 140, p95: 210, sat: 30, mids: [6, -2], dsh: [-4, 1], dhi: [5, 0] },
    { p5: 30, p25: 90, p50: 150, p75: 190, p95: 246, sat: 18, mids: [-10, 4], dsh: [3, -2], dhi: [-2, 3] },
  ];
  const ref = { luma: { p5: 20, p25: 70, p50: 120, p75: 170, p95: 228 }, saturation: 24, shadows: [-2, 2], mids: [8, -1], highlights: [14, -3] };
  const groupSets = [['tone'], ['tone', 'color', 'grading', 'saturation'], ['color', 'saturation']];
  const runs = [];
  for (const base of bases) {
    for (const groups of groupSets) {
      const own = styleModel(base, {});
      const target = B.targetFor(own, ref, { tone: 0.8, color: 0.8, grading: 0.4, saturation: 0.8 });
      const trace = [];
      const parts = B.hookParts({ lookAt: async (_p, adjustments) => (trace.push(JSON.parse(JSON.stringify(adjustments))), styleModel(base, adjustments)) });
      const solved = await parts.solveStyle({ path: 'x' }, {}, own, target, new Set(groups));
      runs.push({ base, groups, target, trace, solved, brief_look: parts.brief(solved.look), brief_target: parts.brief(target) });
    }
  }
  const knob = new B.Knob(0, -50, 50, -0.8, 10);
  const knobTrace = [[12, 0, 0.65, true], [9, 0, 0.65, true], [7.5, 0, 0.65, false], [2, 0, 0.5, true], [-1, 0, 0.65, true]].map(([m, t, d, l]) => knob.step(m, t, d, l));
  const grade = new B.Grade(0.1, 20);
  const gradeTrace = [[[0, 0], [5, -3]], [[0.3, -0.2], [5, -3]], [[2, -1], [5, -3]], [[4.5, -2.8], [5, -3]]].map(([m, t]) => (grade.step(m, t), { hue: grade.hue, saturation: grade.saturation, x: grade.x, y: grade.y }));
  write('style.json', { runs, knob_trace: knobTrace, grade_trace: gradeTrace });
}

// ---------- auto_grade's loop, on a modelled photo ----------
// Region readings come from gradeModel (also in tests.rs): the face follows mask m1 strongly, the background weakly.
const gradeModel = (adj, region) => {
  const m = adj.masks.find((x) => x.id === 'm1').adjustments;
  const face = region === 'face';
  const E = (adj.exposure ?? 0) + (m.exposure ?? 0) * (face ? 0.9 : 0.1);
  const T = (adj.temperature ?? 0) + (m.temperature ?? 0) * (face ? 0.8 : 0.1);
  const S = (adj.saturation ?? 0) + (face ? m.saturation ?? 0 : 0);
  const lum = (face ? 90 : 120) + (120 * E) / (1 + Math.abs(E));
  const r1 = (v) => Math.round(v * 10) / 10;
  const mean = [r1(lum + T * 0.9 + 6), r1(lum + 1 - (adj.tint ?? 0) * 0.5), r1(lum - T * 0.7 - 2)];
  return {
    stats: { mean_rgb: mean, luminance: { p50: Math.round(clamp(lum, 0, 255)) }, warm_minus_cool: Math.round((mean[0] - mean[2]) * 10) / 10, saturation_pct: r1(18 + S * 0.3 + E * 2) },
    detail: { exposure_stops: r1((lum - 118) / 40) },
  };
};
{
  const runs = [];
  const scenarios = [
    { name: 'face then background', steps: [{ name: 'face', face: true, apply_to: 'm1', target: { luma_p50: 140, warm_minus_cool: 8 } }, { name: 'bg', mask_id: 'm1', outside: true, target: { vs: { step: 'face', exposure_stops: -1 }, saturation_pct: 20 } }] },
    { name: 'far target, few rounds', max_rounds: 3, steps: [{ name: 'frame', target: { exposure_stops: 2.5, saturation_pct: 10 } }] },
  ];
  for (const sc of scenarios) {
    let live = { exposure: 0, temperature: 0, tint: 0, saturation: 0, crop: null, masks: [{ id: 'm1', adjustments: { exposure: 0, temperature: 0, saturation: 0 } }] };
    const trace = [];
    const env = {
      root: '',
      entryFor: (p) => ({ path: p }),
      activeReady: () => ({}),
      editor: () => ({ adjustments: live }),
      findMask: (id) => live.masks.find((m) => m.id === id) ?? (() => { throw new Error(`Unknown mask id: ${id}`); })(),
      resolveRegion: async (spec) => ({
        info: { name: spec.name, source: spec.face ? 'face' : spec.mask_id ? `outside of mask ${spec.mask_id}` : 'whole frame', coverage_pct: 30 },
        bitmap: { close() {} },
        weights: spec.mask_id || spec.face ? 'w' : null,
        rect: null,
        invert: !!spec.outside,
        kind: spec.face ? 'face' : 'frame',
        region: spec.face ? 'face' : 'bg',
      }),
      render: async (_p, adjustments) => (trace.push(JSON.parse(JSON.stringify({ exposure: adjustments.exposure, temperature: adjustments.temperature, saturation: adjustments.saturation, m1: adjustments.masks[0].adjustments }))), { adjustments, close() {} }),
      regionPixels: (res, bitmap) => ({ region: res.region, adjustments: bitmap.adjustments }),
      statsOf: (c) => gradeModel(c.adjustments, c.region).stats,
      regionDetail: (c) => gradeModel(c.adjustments, c.region).detail,
      handle: async (op, a) => {
        if (op === 'set_adjustments') live = { ...live, ...a.patch };
        else live = { ...live, masks: live.masks.map((m) => (m.id === a.mask_id ? { ...m, adjustments: { ...m.adjustments, ...a.adjustments } } : m)) };
        return { saved: true };
      },
    };
    const out = await B.autoGrade({ path: 'x', steps: sc.steps, ...(sc.max_rounds ? { max_rounds: sc.max_rounds } : {}) }, env);
    runs.push({ name: sc.name, max_rounds: sc.max_rounds ?? 6, trace, steps: out.steps, final: { exposure: live.exposure, temperature: live.temperature, saturation: live.saturation, m1: live.masks[0].adjustments } });
  }
  write('grade.json', { runs });
}
console.log('fixtures written to', here);
