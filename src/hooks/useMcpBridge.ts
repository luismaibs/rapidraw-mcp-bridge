import { useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { v4 as uuidv4 } from 'uuid';
import { useEditorStore } from '../store/useEditorStore';
import { useLibraryStore } from '../store/useLibraryStore';
import { useSettingsStore } from '../store/useSettingsStore';
import { useUIStore } from '../store/useUIStore';
import { ImageFile, ImageFlag, Invokes } from '../components/ui/AppProperties';
import {
  Adjustments,
  COLOR_LABELS,
  INITIAL_ADJUSTMENTS,
  INITIAL_MASK_ADJUSTMENTS,
  INITIAL_MASK_CONTAINER,
  MaskContainer,
  normalizeLoadedAdjustments,
} from '../utils/adjustments';
import { createSubMask } from '../utils/maskUtils';
import { FACE_PARTS, Mask, SubMask } from '../components/panel/right/Masks';
import { computeSortedLibrary } from './useSortedLibrary';
import { debouncedSave, debouncedSetHistory, getOriginalAdjustments, useEditorActions, withRotation } from './useEditorActions';
import { calculateCenteredCrop } from '../utils/cropUtils';
import { useAiMasking } from './useAiMasking';

export interface McpHandlers {
  handleImageSelect: (path: string, openInEditor?: boolean) => Promise<void> | void;
  handleSelectSubfolder: (path: string | null, isNewRoot?: boolean) => Promise<void> | void;
  executeDelete: (paths: string[], options?: { includeAssociated: boolean }) => Promise<void>;
  handleCopyAdjustments: (path?: string) => Promise<void>;
  handlePasteAdjustments: (paths?: string[]) => void;
  handleResetAdjustments: (paths?: string[]) => void;
  handleZoomChange: (zoom: number, fit?: boolean) => void;
}

type Args = Record<string, any>;
type Request = { id: string; op: string; args: Args };

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const norm = (p: string) => p.replace(/\//g, '\\').toLowerCase();
const MAX_PAGE = 500;
const MAX_REPLY_BASE64 = 2_900_000;
const FORBIDDEN_PATCH_KEYS = new Set(['masks', 'aiPatches']);

const fail = (message: string): never => {
  throw new Error(message);
};

let ROOTS: string[] = [];

// Relative to the first root when inside it, otherwise absolute; always forward slashes.
const trimSlash = (p: string) => norm(p).replace(/\\+$/, '');
const relPath = (root: string, p: string) => {
  const r = trimSlash(root);
  const n = trimSlash(p);
  if (n === r) return '.';
  if (n.startsWith(r + '\\')) return p.slice(r.length + 1).replace(/\\/g, '/');
  return p.replace(/\\/g, '/');
};
const isRoot = (p: string) => ROOTS.some((r) => trimSlash(r) === trimSlash(p));

const colorOf = (image: ImageFile) => image.tags?.find((t) => t.startsWith('color:'))?.substring(6) ?? null;

const revisionOf = (adjustments: unknown) => {
  const text = JSON.stringify(adjustments);
  let hash = 5381;
  for (let i = 0; i < text.length; i++) hash = ((hash * 33) ^ text.charCodeAt(i)) >>> 0;
  return hash.toString(16).padStart(8, '0');
};

const isPlainObject = (v: unknown): v is Record<string, any> => !!v && typeof v === 'object' && !Array.isArray(v);

const deepMerge = (base: any, patch: any): any => {
  if (!isPlainObject(base) || !isPlainObject(patch)) return patch;
  const out: Record<string, any> = { ...base };
  for (const [k, v] of Object.entries(patch)) out[k] = isPlainObject(v) && isPlainObject(base[k]) ? deepMerge(base[k], v) : v;
  return out;
};

const isSubset = (patch: any, actual: any): boolean => {
  if (isPlainObject(patch)) return isPlainObject(actual) && Object.entries(patch).every(([k, v]) => isSubset(v, actual[k]));
  if (typeof patch === 'number' && typeof actual === 'number') return Math.abs(patch - actual) < 1e-6;
  return JSON.stringify(patch) === JSON.stringify(actual);
};

// Drop AI bitmaps so mask descriptions stay small and are never echoed back as edits.
const describeSubMask = (sm: SubMask) => {
  const { maskDataBase64, ...params } = sm.parameters || {};
  return {
    id: sm.id,
    type: sm.type,
    mode: sm.mode,
    invert: sm.invert,
    opacity: sm.opacity,
    visible: sm.visible,
    parameters: params,
    has_mask_data: !!maskDataBase64,
  };
};

const describeMask = (c: MaskContainer) => {
  const changed = Object.keys(c.adjustments).filter(
    (k) => k !== 'activeTools' && JSON.stringify(c.adjustments[k]) !== JSON.stringify((INITIAL_MASK_ADJUSTMENTS as any)[k]),
  );
  return {
    id: c.id,
    name: c.name,
    visible: c.visible,
    invert: c.invert,
    opacity: c.opacity,
    sub_masks: c.subMasks.map(describeSubMask),
    adjustments: Object.fromEntries(changed.map((k) => [k, c.adjustments[k]])),
  };
};

const blobToBase64 = (blob: Blob) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });

const bytesToBitmap = (bytes: ArrayBuffer, type: string) => createImageBitmap(new Blob([bytes], { type }));

const canvasJpeg = async (canvas: HTMLCanvasElement) => {
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/jpeg', 0.9));
  if (!blob) fail('Could not encode the preview');
  const data = await blobToBase64(blob!);
  if (data.length > MAX_REPLY_BASE64) fail('Image exceeds the bridge limit; request a smaller max_dimension or region');
  return data;
};

const canvasFrom = (width: number, height: number) => {
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(width));
  canvas.height = Math.max(1, Math.round(height));
  const ctx = canvas.getContext('2d');
  if (!ctx) fail('Canvas unavailable');
  return { canvas, ctx: ctx! };
};

type Stats = {
  mean_rgb: number[];
  luminance: { mean: number; p5: number; p50: number; p95: number };
  clipped_shadows_pct: number;
  clipped_highlights_pct: number;
  saturation_pct: number;
  warm_minus_cool: number;
  note: string;
};

// Numeric description of what an image looks like, for agents that cannot see pictures.
// `weights` (0..1 per pixel) restricts the statistics to a mask; omitted means the whole frame.
const statsOf = (canvas: HTMLCanvasElement, weights?: Float32Array | null, invert = false): Stats | null => {
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
  const hist = new Float64Array(256);
  let total = 0;
  let r = 0, g = 0, b = 0, sat = 0;
  for (let i = 0, px = 0; i < data.length; i += 4, px++) {
    const w = weights ? (invert ? 1 - weights[px] : weights[px]) : 1;
    if (w <= 0.01) continue;
    const R = data[i], G = data[i + 1], B = data[i + 2];
    const y = Math.round(0.2126 * R + 0.7152 * G + 0.0722 * B);
    hist[y] += w;
    total += w;
    r += R * w; g += G * w; b += B * w;
    const mx = Math.max(R, G, B);
    sat += (mx === 0 ? 0 : (mx - Math.min(R, G, B)) / mx) * w;
  }
  if (total === 0) return null;
  const quantile = (q: number) => {
    let acc = 0;
    for (let k = 0; k < 256; k++) {
      acc += hist[k];
      if (acc >= q * total) return k;
    }
    return 255;
  };
  let lum = 0, dark = 0, bright = 0;
  for (let k = 0; k < 256; k++) {
    lum += k * hist[k];
    if (k <= 3) dark += hist[k];
    if (k >= 252) bright += hist[k];
  }
  const mean = [r / total, g / total, b / total].map((v) => Math.round(v * 10) / 10);
  const warm = Math.round((mean[0] - mean[2]) * 10) / 10;
  const cast = Math.abs(warm) < 6 ? 'neutral' : warm > 0 ? 'warm (red above blue)' : 'cool (blue above red)';
  return {
    mean_rgb: mean,
    luminance: { mean: Math.round(lum / total), p5: quantile(0.05), p50: quantile(0.5), p95: quantile(0.95) },
    clipped_shadows_pct: Math.round((dark / total) * 1000) / 10,
    clipped_highlights_pct: Math.round((bright / total) * 1000) / 10,
    saturation_pct: Math.round((sat / total) * 1000) / 10,
    warm_minus_cool: warm,
    note: `color balance ${cast}`,
  };
};

const smallCanvas = (source: CanvasImageSource & { width: number; height: number }, sx = 0, sy = 0, sw = source.width, sh = source.height, side = 480) => {
  const k = Math.min(1, side / Math.max(sw, sh));
  const { canvas, ctx } = canvasFrom(sw * k, sh * k);
  ctx.drawImage(source, sx, sy, sw, sh, 0, 0, canvas.width, canvas.height);
  return canvas;
};

// Mask coverage figures from the overlay bitmap (its alpha is half the mask intensity).
const coverageOf = (overlay: ImageBitmap | null, width: number, height: number) => {
  const { canvas, ctx } = canvasFrom(width, height);
  if (overlay) ctx.drawImage(overlay, 0, 0, width, height);
  const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
  const weights = new Float32Array(canvas.width * canvas.height);
  let sum = 0, cx = 0, cy = 0, x0 = 1, y0 = 1, x1 = 0, y1 = 0;
  for (let px = 0; px < weights.length; px++) {
    const w = Math.min(1, (data[px * 4 + 3] * 2) / 255);
    weights[px] = w;
    sum += w;
    if (w > 0.5) {
      const x = (px % canvas.width) / canvas.width, y = Math.floor(px / canvas.width) / canvas.height;
      cx += x; cy += y;
      x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y);
    }
  }
  const hard = weights.reduce((n, w) => n + (w > 0.5 ? 1 : 0), 0);
  const round = (v: number) => Math.round(v * 1000) / 1000;
  return {
    weights,
    size: { width: canvas.width, height: canvas.height },
    summary: {
      coverage_pct: Math.round((sum / weights.length) * 1000) / 10,
      empty: hard === 0,
      bbox: hard ? { x: round(x0), y: round(y0), width: round(x1 - x0), height: round(y1 - y0) } : null,
      centroid: hard ? { x: round(cx / hard), y: round(cy / hard) } : null,
    },
  };
};

const GRID = 3;
// Mean luminance per cell of a 3x3 grid: a coarse map of where the light is.
const lumaGrid = (canvas: HTMLCanvasElement) => {
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  const rows: number[][] = [];
  for (let gy = 0; gy < GRID; gy++) {
    const row: number[] = [];
    for (let gx = 0; gx < GRID; gx++) {
      const w = Math.max(1, Math.floor(canvas.width / GRID)), h = Math.max(1, Math.floor(canvas.height / GRID));
      const { data } = ctx.getImageData(gx * w, gy * h, w, h);
      let sum = 0;
      for (let i = 0; i < data.length; i += 4) sum += 0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2];
      row.push(Math.round(sum / (data.length / 4)));
    }
    rows.push(row);
  }
  return rows;
};

export function useMcpBridge(handlers: McpHandlers) {
  const handlersRef = useRef(handlers);
  handlersRef.current = handlers;
  const { setAdjustments, selectCompareMode, handleAutoAdjustments } = useEditorActions();
  const ai = useAiMasking();
  const toolsRef = useRef({ setAdjustments, selectCompareMode, handleAutoAdjustments, ai });
  toolsRef.current = { setAdjustments, selectCompareMode, handleAutoAdjustments, ai };

  useEffect(() => {
    let disposed = false;

    const library = () => useLibraryStore.getState();
    const editor = () => useEditorStore.getState();
    const visibleList = () => computeSortedLibrary(library(), useSettingsStore.getState());

    const entryFor = (path: string): ImageFile => {
      const key = norm(path);
      return (
        library().imageList.find((img) => norm(img.path) === key) ??
        fail(`Photo is not in the open library view; call open_folder first: ${path}`)
      );
    };

    const summary = (root: string, image: ImageFile) => ({
      path: relPath(root, image.path),
      rating: library().imageRatings[image.path] ?? image.rating ?? 0,
      flag: image.flag ?? null,
      color: colorOf(image),
      edited: image.is_edited,
      raw: image.is_raw,
    });

    const waitReady = async (path: string, timeoutMs = 30000) => {
      const deadline = Date.now() + timeoutMs;
      for (;;) {
        const s = editor().selectedImage;
        if (s && norm(s.path) === norm(path) && s.isReady) return s;
        if (Date.now() >= deadline || disposed) fail('Photo did not finish loading in the editor');
        await sleep(80);
      }
    };

    const activeReady = (path: string) => {
      const s = editor().selectedImage;
      if (!s || norm(s.path) !== norm(path) || !s.isReady) fail('Photo is not the active, loaded photo; call open_photo first');
      return s!;
    };

    // Autosave runs on a debounce; commit it now and confirm from the persisted sidecar.
    const persist = async (path: string, expectedPatch?: any) => {
      debouncedSetHistory.flush();
      await sleep(120);
      debouncedSave.flush();
      await sleep(250);
      const meta: any = await invoke(Invokes.LoadMetadata, { path });
      if (!meta?.adjustments || meta.adjustments.is_null) return expectedPatch === undefined;
      const saved = normalizeLoadedAdjustments(meta.adjustments);
      const edited = revisionOf(saved) !== revisionOf(INITIAL_ADJUSTMENTS);
      library().setLibrary((state) => ({
        imageList: state.imageList.map((img) => (norm(img.path) === norm(path) ? { ...img, is_edited: edited } : img)),
      }));
      return expectedPatch === undefined || isSubset(expectedPatch, saved);
    };

    const settle = async () => {
      await sleep(60);
    };

    const adjustmentsFor = async (path: string): Promise<Adjustments> => {
      const s = editor().selectedImage;
      if (s && norm(s.path) === norm(path) && s.isReady) return editor().adjustments;
      const meta: any = await invoke(Invokes.LoadMetadata, { path });
      return meta?.adjustments && !meta.adjustments.is_null
        ? normalizeLoadedAdjustments(meta.adjustments)
        : INITIAL_ADJUSTMENTS;
    };

    const render = async (path: string, adjustments: Adjustments, maxDimension: number) => {
      const buffer = await invoke<ArrayBuffer>('generate_preview_for_path', {
        path,
        jsAdjustments: adjustments,
        maxDimension,
      });
      return bytesToBitmap(buffer, 'image/jpeg');
    };

    // Coordinates are fractions of the oriented, uncropped image; masks are stored in image pixels.
    const imageSpace = () => {
      const s = editor().selectedImage!;
      const steps = editor().adjustments.orientationSteps || 0;
      const swap = steps % 2 === 1;
      const width = swap ? s.height : s.width;
      const height = swap ? s.width : s.height;
      return { width, height, long: Math.max(width, height) };
    };

    const toPixelParams = (type: string, params: Args, dim: { width: number; height: number; long: number }) => {
      const p = { ...params };
      const px = (key: string, axis: 'width' | 'height') => {
        if (typeof p[key] === 'number') p[key] = p[key] * dim[axis];
      };
      if (type === Mask.Linear) {
        px('startX', 'width');
        px('startY', 'height');
        px('endX', 'width');
        px('endY', 'height');
      } else if (type === Mask.Radial) {
        px('centerX', 'width');
        px('centerY', 'height');
        px('radiusX', 'width');
        px('radiusY', 'width');
      }
      return p;
    };

    const toLines = (lines: any[], dim: { width: number; height: number; long: number }) =>
      lines.map((line) => {
        if (!Array.isArray(line.points) || line.points.length === 0) fail('Brush strokes need at least one point');
        const flow = typeof line.flow === 'number' ? { flow: line.flow } : {};
        return {
          tool: line.tool === 'eraser' ? 'eraser' : 'brush',
          brushSize: Math.max(1, (line.size ?? 0.03) * dim.long),
          feather: line.feather ?? 0.5,
          ...flow,
          points: line.points.map((pt: any) => ({ x: pt.x * dim.width, y: pt.y * dim.height })),
        };
      });

    const setMasks = (mutate: (masks: MaskContainer[]) => MaskContainer[]) =>
      toolsRef.current.setAdjustments((prev: Adjustments) => ({ ...prev, masks: mutate(prev.masks || []) }));

    const findMask = (id: string) =>
      (editor().adjustments.masks || []).find((m: MaskContainer) => m.id === id) ?? fail(`Unknown mask id: ${id}`);

    const metadataOp = async (
      root: string,
      args: Args,
      command: string,
      payload: (paths: string[]) => Args,
      check: (meta: any) => boolean,
    ) => {
      if (!Array.isArray(args.paths) || args.paths.length === 0) fail('paths is required');
      const targets = args.paths.map((p: string) => entryFor(p));
      const paths = targets.map((t: ImageFile) => t.path);
      let batchError: string | null = null;
      try {
        await invoke(command, payload(paths));
      } catch (e) {
        batchError = String(e);
      }
      const files = [];
      for (const image of targets) {
        try {
          const meta: any = await invoke(Invokes.LoadMetadata, { path: image.path });
          library().setLibrary((state) => ({
            imageRatings: { ...state.imageRatings, [image.path]: meta.rating },
            imageList: state.imageList.map((img) =>
              img.path === image.path ? { ...img, flag: meta.flag ?? null, tags: meta.tags ?? null } : img,
            ),
          }));
          const ok = check(meta);
          files.push({
            path: relPath(root, image.path),
            ok,
            rating: meta.rating,
            flag: meta.flag ?? null,
            color: (meta.tags as string[] | null)?.find((t) => t.startsWith('color:'))?.substring(6) ?? null,
            ...(ok ? {} : { error: batchError ?? 'Persisted value differs from requested value' }),
          });
        } catch (e) {
          files.push({ path: relPath(root, image.path), ok: false, error: String(e) });
        }
      }
      return { ok: files.every((f) => f.ok), files };
    };

    const overlayParts = async (path: string, maskId: string, maxDimension: number) => {
      const s = activeReady(path);
      const adjustments = editor().adjustments;
      const container = findMask(maskId);
      const base = await render(s.path, adjustments, maxDimension);
      const steps = adjustments.orientationSteps || 0;
      const orientedWidth = steps % 2 === 1 ? s.height : s.width;
      const cropWidth = adjustments.crop?.width || orientedWidth;
      const scale = base.width / cropWidth;
      const def = structuredClone(container);
      def.subMasks.forEach((sm: any) => {
        if (sm.parameters?.maskDataBase64 !== undefined && editor().patchesSentToBackend.has(sm.id)) {
          sm.parameters.maskDataBase64 = null;
        }
      });
      const buffer = await invoke<ArrayBuffer>(Invokes.GenerateMaskOverlay, {
        cropOffset: [adjustments.crop?.x || 0, adjustments.crop?.y || 0],
        height: base.height,
        width: base.width,
        maskDef: def,
        scale,
        jsAdjustments: adjustments,
      });
      const overlay = buffer && buffer.byteLength > 0 ? await bytesToBitmap(buffer, 'image/png') : null;
      return { base, overlay };
    };

    // Where the mask lands and how the pixels inside and outside it look, as numbers.
    const maskReport = (base: ImageBitmap, overlay: ImageBitmap | null) => {
      const cov = coverageOf(overlay, base.width, base.height);
      const baseCanvas = smallCanvas(base, 0, 0, base.width, base.height, base.width);
      return {
        ...cov.summary,
        inside_mask: statsOf(baseCanvas, cov.weights),
        outside_mask: statsOf(baseCanvas, cov.weights, true),
      };
    };

    const overlayImage = async (path: string, maskId: string, maxDimension: number) => {
      const { base, overlay } = await overlayParts(path, maskId, maxDimension);
      const { canvas, ctx } = canvasFrom(base.width, base.height);
      ctx.drawImage(base, 0, 0);
      if (overlay) ctx.drawImage(overlay, 0, 0, base.width, base.height);
      return { canvas, width: base.width, height: base.height, empty: !overlay, report: maskReport(base, overlay) };
    };

    const handle = async (op: string, args: Args): Promise<unknown> => {
      const root: string = args.root;
      ROOTS = Array.isArray(args.roots) ? args.roots : [args.root];
      const h = handlersRef.current;
      const tools = toolsRef.current;

      switch (op) {
        case 'status': {
          const { selectedImage, historyIndex, history, zoom, compareView } = editor();
          const lib = library();
          const visible = visibleList();
          return {
            bridge_version: 2,
            view: useUIStore.getState().activeView,
            folder: lib.currentFolderPath ? relPath(root, lib.currentFolderPath) : null,
            photos_total: lib.imageList.length,
            photos_visible: visible.length,
            selection: lib.multiSelectedPaths.map((p) => relPath(root, p)),
            active_photo: selectedImage ? relPath(root, selectedImage.path) : null,
            active_ready: !!selectedImage?.isReady,
            filter: lib.filterCriteria,
            sort: lib.sortCriteria,
            zoom,
            compare_view: compareView,
            can_undo: historyIndex > 0,
            can_redo: historyIndex < history.length - 1,
          };
        }

        case 'open_folder': {
          const folder: string = args.folder;
          const lib = library();
          if (!lib.rootPaths.includes(folder) && isRoot(folder)) {
            lib.setLibrary({ rootPaths: [...lib.rootPaths, folder] });
            // Same as the "Open folder" button: the new root belongs to the saved session.
            const { appSettings, handleSettingsChange } = useSettingsStore.getState();
            if (appSettings) handleSettingsChange({ ...appSettings, rootFolders: [...lib.rootPaths, folder] } as any);
            try {
              const tree = await invoke(Invokes.GetFolderTree, {
                path: folder,
                expandedFolders: [folder],
                showImageCounts: false,
              });
              library().setLibrary((s) => ({ folderTrees: [...s.folderTrees, tree] }));
            } catch (e) {
              console.warn('MCP: folder tree unavailable', e);
            }
          }
          await h.handleSelectSubfolder(folder, isRoot(folder));
          const deadline = Date.now() + 30000;
          await sleep(150);
          while (library().isViewLoading && Date.now() < deadline) await sleep(100);
          return {
            folder: relPath(root, folder) || '.',
            photos_total: library().imageList.length,
            photos_visible: visibleList().length,
          };
        }

        case 'list_photos': {
          const scope = args.scope === 'all' ? 'all' : 'visible';
          const list = scope === 'all' ? library().imageList : visibleList();
          const offset = Math.max(0, Number(args.offset) || 0);
          const limit = Math.min(MAX_PAGE, Math.max(1, Number(args.limit) || 100));
          return {
            scope,
            total: list.length,
            offset,
            items: list.slice(offset, offset + limit).map((img) => summary(root, img)),
          };
        }

        case 'select_photos': {
          let targets: ImageFile[];
          if (Array.isArray(args.paths)) targets = args.paths.map((p: string) => entryFor(p));
          else if (args.scope === 'visible') targets = visibleList();
          else if (args.scope === 'all') targets = library().imageList;
          else if (args.scope === 'none') targets = [];
          else return fail('Provide paths or scope (visible, all, none)');
          const paths = targets.map((t) => t.path);
          library().setLibrary({
            multiSelectedPaths: paths,
            libraryActivePath: paths[0] ?? null,
            selectionAnchorPath: paths[0] ?? null,
          });
          return { selected: paths.length, paths: paths.slice(0, MAX_PAGE).map((p) => relPath(root, p)) };
        }

        case 'open_photo': {
          const image = entryFor(args.path);
          library().setLibrary({
            multiSelectedPaths: [image.path],
            libraryActivePath: image.path,
            selectionAnchorPath: image.path,
          });
          await h.handleImageSelect(image.path, true);
          const s = await waitReady(image.path);
          return { ...summary(root, image), width: s.width, height: s.height, revision: revisionOf(editor().adjustments) };
        }

        case 'get_photo': {
          const image = entryFor(args.path);
          const s = editor().selectedImage;
          const active = !!s && norm(s.path) === norm(image.path);
          return {
            ...summary(root, image),
            active,
            ...(active && s!.isReady
              ? {
                  width: s!.width,
                  height: s!.height,
                  revision: revisionOf(editor().adjustments),
                  history_index: editor().historyIndex,
                  history_length: editor().history.length,
                  masks: (editor().adjustments.masks || []).length,
                }
              : {}),
          };
        }

        case 'set_rating': {
          const stars = args.stars;
          if (!Number.isInteger(stars) || stars < 0 || stars > 5) fail('stars must be an integer from 0 to 5');
          return metadataOp(root, args, Invokes.SetRatingForPaths, (paths) => ({ paths, rating: stars }), (m) => m.rating === stars);
        }

        case 'set_flag': {
          const flag = args.flag === 'pick' ? ImageFlag.Pick : args.flag === 'reject' ? ImageFlag.Reject : null;
          if (args.flag != null && flag === null) fail("flag must be 'pick', 'reject' or null");
          return metadataOp(root, args, Invokes.SetFlagForPaths, (paths) => ({ paths, flag }), (m) => (m.flag ?? null) === flag);
        }

        case 'set_color': {
          const color: string | null = args.color ?? null;
          if (color !== null && !COLOR_LABELS.some((c) => c.name === color)) {
            fail(`color must be one of ${COLOR_LABELS.map((c) => c.name).join(', ')} or null`);
          }
          return metadataOp(
            root,
            args,
            Invokes.SetColorLabelForPaths,
            (paths) => ({ paths, color }),
            (m) => ((m.tags as string[] | null)?.find((t) => t.startsWith('color:'))?.substring(6) ?? null) === color,
          );
        }

        case 'set_filter': {
          const criteria: Args = {};
          if (args.clear) Object.assign(criteria, { colors: [], rating: 0, ratingOperator: 'gte', rawStatus: 'all', editedStatus: 'all', flagStatus: 'all' });
          if (args.rating !== undefined) criteria.rating = args.rating;
          if (args.rating_operator !== undefined) criteria.ratingOperator = args.rating_operator;
          if (args.colors !== undefined) criteria.colors = args.colors;
          if (args.raw_status !== undefined) criteria.rawStatus = args.raw_status;
          if (args.edited_status !== undefined) criteria.editedStatus = args.edited_status;
          if (args.flag_status !== undefined) criteria.flagStatus = args.flag_status;
          library().setFilterCriteria(criteria);
          await sleep(100);
          return { filter: library().filterCriteria, photos_visible: visibleList().length };
        }

        case 'trash': {
          if (!Array.isArray(args.paths) || args.paths.length === 0) fail('paths is required');
          if (args.paths.length > 200) fail('At most 200 photos per trash request');
          const targets = args.paths.map((p: string) => entryFor(p).path);
          await h.executeDelete(targets, { includeAssociated: false });
          return { requested: targets.length };
        }

        case 'copy_adjustments': {
          await h.handleCopyAdjustments(entryFor(args.path).path);
          return { copied_from: relPath(root, entryFor(args.path).path), keys: Object.keys(editor().copiedAdjustments || {}).length };
        }

        case 'paste_adjustments': {
          if (!editor().copiedAdjustments) fail('Nothing copied; call copy_adjustments first');
          const targets = (args.paths as string[]).map((p) => entryFor(p).path);
          h.handlePasteAdjustments(targets);
          await sleep(600);
          return { pasted_to: targets.map((p) => relPath(root, p)) };
        }

        case 'set_view': {
          if (args.zoom !== undefined) {
            if (args.zoom === 'fit') h.handleZoomChange(1, true);
            else if (typeof args.zoom === 'number') h.handleZoomChange(args.zoom, false);
            else fail("zoom must be 'fit' or a number (1 = 100%)");
          }
          if (args.compare !== undefined) {
            const mode = args.compare;
            if (mode === 'off') editor().setEditor({ showOriginal: false, previewOverride: null, compareView: 'off' });
            else if (['toggle', 'vertical', 'horizontal', 'sideBySide'].includes(mode)) tools.selectCompareMode(mode);
            else fail('compare must be off, toggle, vertical, horizontal or sideBySide');
          }
          await sleep(150);
          return { zoom: editor().zoom, compare_view: editor().compareView, show_original: editor().showOriginal };
        }

        case 'get_adjustments': {
          activeReady(args.path);
          const { masks, aiPatches, ...rest } = editor().adjustments as any;
          const changed = Object.keys(rest).filter(
            (k) => JSON.stringify(rest[k]) !== JSON.stringify((INITIAL_ADJUSTMENTS as any)[k]),
          );
          return {
            revision: revisionOf(editor().adjustments),
            changed_keys: changed,
            adjustments: rest,
            masks: (masks || []).length,
            ai_patches: (aiPatches || []).length,
          };
        }

        case 'set_adjustments': {
          const s = activeReady(args.path);
          const patch = args.patch;
          if (!isPlainObject(patch) || Object.keys(patch).length === 0) fail('patch must be a non-empty object');
          const current = editor().adjustments as any;
          if (args.expected_revision && args.expected_revision !== revisionOf(current)) {
            fail(`Stale revision: the photo changed (now ${revisionOf(current)}). Read get_adjustments and retry.`);
          }
          for (const [key, value] of Object.entries(patch)) {
            if (FORBIDDEN_PATCH_KEYS.has(key)) fail(`${key} are edited with the mask tools, not set_adjustments`);
            if (!(key in INITIAL_ADJUSTMENTS)) fail(`Unknown adjustment: ${key}`);
            const reference = (INITIAL_ADJUSTMENTS as any)[key];
            if (typeof reference === 'number' && typeof value !== 'number') fail(`${key} must be a number`);
            if (typeof reference === 'boolean' && typeof value !== 'boolean') fail(`${key} must be a boolean`);
          }
          const before = revisionOf(current);
          const merged = deepMerge(current, patch);
          tools.setAdjustments(() => merged);
          await settle();
          const saved = await persist(s.path, patch);
          return {
            applied: true,
            saved,
            revision: revisionOf(editor().adjustments),
            previous_revision: before,
            history_index: editor().historyIndex,
          };
        }

        case 'reset_adjustments': {
          const targets = (args.paths as string[]).map((p) => entryFor(p).path);
          h.handleResetAdjustments(targets);
          await sleep(500);
          return { reset: targets.map((p) => relPath(root, p)) };
        }

        case 'undo':
        case 'redo': {
          const s = activeReady(args.path);
          debouncedSetHistory.flush();
          const before = editor().historyIndex;
          if (op === 'undo') editor().undo();
          else editor().redo();
          if (editor().historyIndex === before) fail(op === 'undo' ? 'Nothing to undo' : 'Nothing to redo');
          await settle();
          const saved = await persist(s.path);
          return { saved, revision: revisionOf(editor().adjustments), history_index: editor().historyIndex, history_length: editor().history.length };
        }

        case 'preview': {
          const image = entryFor(args.path);
          const adjustments = await adjustmentsFor(image.path);
          const maxDim = Math.min(2400, Math.max(200, Number(args.max_dimension) || 1200));
          const compare: string = args.compare || 'after';
          const region = args.region;
          const targetAdjustments = compare === 'before' ? getOriginalAdjustments(adjustments) : adjustments;
          const sources: Array<{ label: string; bitmap: ImageBitmap }> = [];
          const renderDim = region ? 0 : maxDim;
          if (compare === 'before' || compare === 'after') {
            sources.push({ label: compare, bitmap: await render(image.path, targetAdjustments, renderDim) });
          } else if (compare === 'side_by_side') {
            sources.push({ label: 'before', bitmap: await render(image.path, getOriginalAdjustments(adjustments), renderDim) });
            sources.push({ label: 'after', bitmap: await render(image.path, adjustments, renderDim) });
          } else fail("compare must be 'after', 'before' or 'side_by_side'");

          const cropped = sources.map(({ bitmap }) => {
            let sx = 0, sy = 0, sw = bitmap.width, sh = bitmap.height;
            if (region) {
              const { x, y, width, height } = region;
              if ([x, y, width, height].some((v) => typeof v !== 'number') || width <= 0 || height <= 0 || x < 0 || y < 0 || x + width > 1.0001 || y + height > 1.0001) {
                fail('region needs normalized x, y, width, height within 0..1');
              }
              sx = Math.round(x * bitmap.width);
              sy = Math.round(y * bitmap.height);
              sw = Math.max(1, Math.round(width * bitmap.width));
              sh = Math.max(1, Math.round(height * bitmap.height));
            }
            const k = Math.min(1, maxDim / Math.max(sw, sh));
            return { bitmap, sx, sy, sw, sh, dw: Math.round(sw * k), dh: Math.round(sh * k) };
          });
          const totalWidth = cropped.reduce((sum, c) => sum + c.dw, 0);
          const totalHeight = Math.max(...cropped.map((c) => c.dh));
          const { canvas, ctx } = canvasFrom(totalWidth, totalHeight);
          let cursor = 0;
          for (const c of cropped) {
            ctx.drawImage(c.bitmap, c.sx, c.sy, c.sw, c.sh, cursor, 0, c.dw, c.dh);
            cursor += c.dw;
          }
          const active = editor().selectedImage;
          const analysis = Object.fromEntries(
            cropped.map((c, i) => {
              const small = smallCanvas(c.bitmap, c.sx, c.sy, c.sw, c.sh);
              return [sources[i].label, { ...statsOf(small), luma_grid_3x3: lumaGrid(small) }];
            }),
          );
          return {
            path: relPath(root, image.path),
            revision: revisionOf(adjustments),
            compare,
            analysis,
            region: region ?? null,
            width: canvas.width,
            height: canvas.height,
            native_size: { width: cropped[0].sw, height: cropped[0].sh },
            source: active && norm(active.path) === norm(image.path) ? 'editor' : 'saved',
            jpeg: await canvasJpeg(canvas),
          };
        }

        case 'list_masks': {
          activeReady(args.path);
          return { revision: revisionOf(editor().adjustments), masks: (editor().adjustments.masks || []).map(describeMask) };
        }

        case 'add_mask': {
          const s = activeReady(args.path);
          const specs: Args[] = args.sub_masks;
          if (!Array.isArray(specs) || specs.length === 0) fail('sub_masks must list at least one component');
          const dim = imageSpace();
          const adjPatch = args.adjustments ?? {};
          for (const key of Object.keys(adjPatch)) {
            if (!(key in INITIAL_MASK_ADJUSTMENTS)) fail(`Unknown mask adjustment: ${key}`);
          }
          const allowed = new Set<string>([Mask.Linear, Mask.Radial, Mask.Brush, Mask.All, Mask.AiSubject, Mask.AiForeground, Mask.AiSky, Mask.AiText, Mask.AiFace]);
          const generators: Array<() => Promise<void>> = [];
          const subMasks = specs.map((spec) => {
            if (!allowed.has(spec.type)) fail(`Unsupported mask type ${spec.type}`);
            const sm: any = createSubMask(spec.type, { width: dim.width, height: dim.height }, spec.mode);
            const params = spec.params ?? {};
            if (spec.type === Mask.Brush) {
              sm.parameters = { lines: toLines(params.lines ?? [], dim) };
            } else if (spec.type === Mask.AiText) {
              if (!params.prompt) fail('ai-text needs params.prompt');
              sm.parameters = { ...sm.parameters, prompt: params.prompt, grow: params.grow ?? 0, feather: params.feather ?? 0 };
              generators.push(() => tools.ai.handleGenerateAiTextMask(sm.id, params.prompt));
            } else if (spec.type === Mask.AiFace) {
              const parts: string[] = params.parts ?? ['faceSkin'];
              if (parts.some((p) => !(FACE_PARTS as readonly string[]).includes(p))) fail(`parts must be among ${FACE_PARTS.join(', ')}`);
              sm.parameters = { ...sm.parameters, parts, grow: params.grow ?? 0, feather: params.feather ?? 0 };
              generators.push(() => tools.ai.handleGenerateAiFaceMask(sm.id, parts));
            } else if (spec.type === Mask.AiForeground) {
              sm.parameters = { ...sm.parameters, grow: params.grow ?? 0, feather: params.feather ?? 0 };
              generators.push(() => tools.ai.handleGenerateAiForegroundMask(sm.id));
            } else if (spec.type === Mask.AiSky) {
              sm.parameters = { ...sm.parameters, grow: params.grow ?? 0, feather: params.feather ?? 0 };
              generators.push(() => tools.ai.handleGenerateAiSkyMask(sm.id));
            } else if (spec.type === Mask.AiSubject) {
              const box = params.box;
              if (!box) fail('ai-subject needs params.box {x1,y1,x2,y2} (fractions) around the subject');
              sm.parameters = { ...sm.parameters, grow: params.grow ?? 0, feather: params.feather ?? 0 };
              generators.push(() =>
                tools.ai.handleGenerateAiMask(sm.id, { x: box.x1 * dim.width, y: box.y1 * dim.height }, { x: box.x2 * dim.width, y: box.y2 * dim.height }),
              );
            } else {
              sm.parameters = toPixelParams(spec.type, { ...sm.parameters, ...params }, dim);
            }
            if (typeof spec.invert === 'boolean') sm.invert = spec.invert;
            if (typeof spec.opacity === 'number') sm.opacity = spec.opacity;
            return sm as SubMask;
          });
          const container: MaskContainer = {
            ...INITIAL_MASK_CONTAINER,
            id: uuidv4(),
            name: args.name || 'MCP mask',
            invert: !!args.invert,
            opacity: typeof args.opacity === 'number' ? args.opacity : 100,
            adjustments: deepMerge(INITIAL_MASK_ADJUSTMENTS, adjPatch),
            subMasks,
          };
          setMasks((masks) => [...masks, container]);
          await settle();
          for (const generate of generators) await generate();
          const result = findMask(container.id);
          const aiIds = new Set(specs.map((spec, i) => (String(spec.type).startsWith('ai-') ? subMasks[i].id : null)).filter(Boolean));
          const missing = result.subMasks.filter((sm: SubMask) => aiIds.has(sm.id) && !sm.parameters?.maskDataBase64);
          const saved = await persist(s.path);
          return {
            mask_id: container.id,
            sub_mask_ids: subMasks.map((sm) => sm.id),
            saved,
            revision: revisionOf(editor().adjustments),
            ...(missing.length ? { warning: `Segmentation produced no mask for ${missing.length} component(s); inspect with mask_overlay` } : {}),
          };
        }

        case 'update_mask': {
          const s = activeReady(args.path);
          const existing = findMask(args.mask_id);
          const dim = imageSpace();
          if (args.adjustments) {
            for (const key of Object.keys(args.adjustments)) {
              if (!(key in INITIAL_MASK_ADJUSTMENTS)) fail(`Unknown mask adjustment: ${key}`);
            }
          }
          const updates: Args[] = args.sub_masks ?? [];
          for (const u of updates) if (!existing.subMasks.some((sm: SubMask) => sm.id === u.id)) fail(`Unknown sub-mask id: ${u.id}`);
          setMasks((masks) =>
            masks.map((m) => {
              if (m.id !== args.mask_id) return m;
              return {
                ...m,
                ...(typeof args.name === 'string' ? { name: args.name } : {}),
                ...(typeof args.invert === 'boolean' ? { invert: args.invert } : {}),
                ...(typeof args.opacity === 'number' ? { opacity: args.opacity } : {}),
                ...(typeof args.visible === 'boolean' ? { visible: args.visible } : {}),
                adjustments: args.adjustments ? deepMerge(m.adjustments, args.adjustments) : m.adjustments,
                subMasks: m.subMasks.map((sm) => {
                  const u = updates.find((x) => x.id === sm.id);
                  if (!u) return sm;
                  let parameters = sm.parameters;
                  if (u.params) parameters = { ...parameters, ...toPixelParams(sm.type, u.params, dim) };
                  if (u.add_lines) parameters = { ...parameters, lines: [...(parameters?.lines ?? []), ...toLines(u.add_lines, dim)] };
                  if (u.clear_lines) parameters = { ...parameters, lines: [] };
                  return {
                    ...sm,
                    ...(u.mode ? { mode: u.mode } : {}),
                    ...(typeof u.invert === 'boolean' ? { invert: u.invert } : {}),
                    ...(typeof u.opacity === 'number' ? { opacity: u.opacity } : {}),
                    ...(typeof u.visible === 'boolean' ? { visible: u.visible } : {}),
                    parameters,
                  };
                }),
              };
            }),
          );
          await settle();
          const saved = await persist(s.path);
          return { saved, mask: describeMask(findMask(args.mask_id)), revision: revisionOf(editor().adjustments) };
        }

        case 'delete_mask': {
          const s = activeReady(args.path);
          findMask(args.mask_id);
          setMasks((masks) => masks.filter((m) => m.id !== args.mask_id));
          await settle();
          const saved = await persist(s.path);
          return { saved, remaining: (editor().adjustments.masks || []).length, revision: revisionOf(editor().adjustments) };
        }

        case 'mask_overlay': {
          const maxDim = Math.min(2400, Math.max(200, Number(args.max_dimension) || 1200));
          const out = await overlayImage(args.path, args.mask_id, maxDim);
          return {
            path: relPath(root, args.path),
            mask_id: args.mask_id,
            revision: revisionOf(editor().adjustments),
            width: out.width,
            height: out.height,
            coverage: out.empty ? 'empty: the mask selects nothing' : 'red overlay marks the selected area',
            mask_stats: out.report,
            jpeg: await canvasJpeg(out.canvas),
          };
        }

        case 'analyze': {
          const image = entryFor(args.path);
          const maxDim = Math.min(1200, Math.max(200, Number(args.max_dimension) || 600));
          const out: Record<string, unknown> = { path: relPath(root, image.path) };
          let bitmap: ImageBitmap;
          if (args.mask_id) {
            const { base, overlay } = await overlayParts(image.path, args.mask_id, maxDim);
            bitmap = base;
            out.mask = maskReport(base, overlay);
          } else {
            const adjustments = await adjustmentsFor(image.path);
            out.revision = revisionOf(adjustments);
            const use = args.compare === 'before' ? getOriginalAdjustments(adjustments) : adjustments;
            out.compare = args.compare === 'before' ? 'before' : 'after';
            bitmap = await render(image.path, use, maxDim);
          }
          const r = args.region;
          let sx = 0, sy = 0, sw = bitmap.width, sh = bitmap.height;
          if (r) {
            sx = Math.round(r.x * bitmap.width);
            sy = Math.round(r.y * bitmap.height);
            sw = Math.max(1, Math.round(r.width * bitmap.width));
            sh = Math.max(1, Math.round(r.height * bitmap.height));
          }
          const small = smallCanvas(bitmap, sx, sy, sw, sh, 640);
          out.region = r ?? null;
          out.stats = statsOf(small);
          out.luma_grid_3x3 = lumaGrid(small);
          return out;
        }

        case 'transform': {
          const s = activeReady(args.path);
          const cur = editor().adjustments;
          const patch: Record<string, unknown> = {};
          if (args.rotate_steps !== undefined) patch.orientationSteps = ((Math.round(args.rotate_steps) % 4) + 4) % 4;
          if (typeof args.flip_horizontal === 'boolean') patch.flipHorizontal = args.flip_horizontal;
          if (typeof args.flip_vertical === 'boolean') patch.flipVertical = args.flip_vertical;
          const steps = (patch.orientationSteps as number | undefined) ?? cur.orientationSteps ?? 0;
          const width = steps % 2 === 1 ? s.height : s.width;
          const height = steps % 2 === 1 ? s.width : s.height;
          let next: any = { ...cur, ...patch };
          if (typeof args.straighten_degrees === 'number') {
            if (Math.abs(args.straighten_degrees) > 45) fail('straighten_degrees must be within -45..45');
            next = withRotation(next, s, args.straighten_degrees);
          }
          if (args.clear_crop) {
            next.crop = null;
            next.aspectRatio = null;
          } else if (args.crop) {
            const { x, y, width: w, height: h } = args.crop;
            if ([x, y, w, h].some((v) => typeof v !== 'number') || w <= 0 || h <= 0 || x < 0 || y < 0 || x + w > 1.0001 || y + h > 1.0001) {
              fail('crop needs fractions x, y, width, height within 0..1 of the oriented image');
            }
            next.crop = { x: Math.round(x * width), y: Math.round(y * height), width: Math.round(w * width), height: Math.round(h * height) };
          } else if (typeof args.aspect_ratio === 'number' && args.aspect_ratio > 0) {
            next.aspectRatio = args.aspect_ratio;
            next.crop = calculateCenteredCrop(s.width, s.height, steps, args.aspect_ratio, next.rotation || 0);
          }
          tools.setAdjustments(() => next);
          await settle();
          const saved = await persist(s.path);
          const a = editor().adjustments;
          return {
            saved,
            revision: revisionOf(a),
            orientation_steps: a.orientationSteps,
            flip_horizontal: a.flipHorizontal,
            flip_vertical: a.flipVertical,
            straighten_degrees: a.rotation,
            aspect_ratio: a.aspectRatio,
            crop: a.crop,
            oriented_size: { width, height },
          };
        }

        case 'auto_adjust': {
          const s = activeReady(args.path);
          const mode = args.mode ?? 'normal';
          if (!['subtle', 'normal', 'strong'].includes(mode)) fail('mode must be subtle, normal or strong');
          const before = editor().adjustments as any;
          await tools.handleAutoAdjustments(mode);
          await settle();
          const after = editor().adjustments as any;
          const changed = Object.keys(after).filter((k) => JSON.stringify(after[k]) !== JSON.stringify(before[k]));
          if (changed.length === 0) fail('Auto adjust changed nothing');
          const saved = await persist(s.path);
          return {
            saved,
            mode,
            revision: revisionOf(after),
            changed: Object.fromEntries(changed.filter((k) => typeof after[k] !== 'object').map((k) => [k, after[k]])),
          };
        }

        case 'set_tags': {
          const clean = (list: unknown) => (Array.isArray(list) ? list : []).map((t) => String(t).trim()).filter(Boolean);
          const add = clean(args.add);
          const remove = clean(args.remove);
          if (add.length + remove.length === 0) fail('Provide add and/or remove tags');
          const targets = (args.paths as string[]).map((p) => entryFor(p));
          const paths = targets.map((t) => t.path);
          for (const tag of add) await invoke(Invokes.AddTagForPaths, { paths, tag: `user:${tag}` });
          for (const tag of remove) await invoke(Invokes.RemoveTagForPaths, { paths, tag: `user:${tag}` });
          const files = [];
          for (const image of targets) {
            const meta: any = await invoke(Invokes.LoadMetadata, { path: image.path });
            library().setLibrary((state) => ({
              imageList: state.imageList.map((img) => (img.path === image.path ? { ...img, tags: meta.tags ?? null } : img)),
            }));
            const have = ((meta.tags as string[] | null) ?? []).filter((t) => t.startsWith('user:')).map((t) => t.slice(5));
            files.push({
              path: relPath(root, image.path),
              ok: add.every((t) => have.includes(t)) && remove.every((t) => !have.includes(t)),
              tags: have,
            });
          }
          return { ok: files.every((f) => f.ok), files };
        }

        case 'list_presets': {
          const items: any[] = await invoke(Invokes.LoadPresets);
          const out: unknown[] = [];
          const visit = (item: any, folder?: string) => {
            if (item.preset) {
              const a = item.preset.adjustments || {};
              out.push({
                id: item.preset.id,
                name: item.preset.name,
                folder: folder ?? null,
                type: item.preset.presetType ?? 'style',
                changes: Object.keys(a).filter((k) => k !== 'masks'),
                has_masks: Array.isArray(a.masks) && a.masks.length > 0,
              });
            }
            if (item.folder) (item.children || []).forEach((c: any) => visit(c, item.folder.name));
          };
          items.forEach((i) => visit(i));
          return { presets: out };
        }

        case 'apply_preset': {
          const s = activeReady(args.path);
          const items: any[] = await invoke(Invokes.LoadPresets);
          const found: any[] = [];
          const visit = (item: any) => {
            if (item.preset) found.push(item.preset);
            if (item.folder) (item.children || []).forEach(visit);
          };
          items.forEach(visit);
          const needle = String(args.preset ?? '').toLowerCase();
          const preset = found.find((p) => p.id === args.preset) ?? found.find((p) => String(p.name).toLowerCase() === needle);
          if (!preset) fail(`Unknown preset: ${args.preset}. Use list_presets.`);
          const { masks, ...rest } = preset.adjustments || {};
          const hasAi = Array.isArray(masks) && masks.some((m: any) => (m.subMasks || []).some((sm: any) => String(sm.type).startsWith('ai-')));
          const before = revisionOf(editor().adjustments);
          tools.setAdjustments((prev: Adjustments) => ({ ...prev, ...rest, ...(masks && !hasAi ? { masks } : {}) }));
          await settle();
          const saved = await persist(s.path);
          return {
            saved,
            preset: preset.name,
            revision: revisionOf(editor().adjustments),
            changed: revisionOf(editor().adjustments) !== before,
            ...(hasAi ? { warning: 'This preset has AI masks; they were skipped. Recreate them with add_mask.' } : {}),
          };
        }

        case 'describe_adjustments': {
          const ranges: Record<string, [number, number]> = {
            exposure: [-5, 5], brightness: [-100, 100], contrast: [-100, 100], highlights: [-100, 100], shadows: [-100, 100],
            whites: [-100, 100], blacks: [-100, 100], saturation: [-100, 100], vibrance: [-100, 100], clarity: [-100, 100],
            structure: [-100, 100], dehaze: [-100, 100], temperature: [-100, 100], tint: [-100, 100], hue: [-100, 100],
            sharpness: [0, 100], lumaNoiseReduction: [0, 100], colorNoiseReduction: [0, 100], grainAmount: [0, 100],
            vignetteAmount: [-100, 100], rotation: [-45, 45],
          };
          const simple: Record<string, unknown> = {};
          const structured: Record<string, unknown> = {};
          for (const [key, value] of Object.entries(INITIAL_ADJUSTMENTS as Record<string, any>)) {
            if (['masks', 'aiPatches', 'activeTools'].includes(key)) continue;
            if (value !== null && typeof value === 'object') structured[key] = /curve/i.test(key) ? '(curve data; see get_adjustments)' : value;
            else simple[key] = { default: value, type: typeof value, ...(ranges[key] ? { range: ranges[key] } : {}) };
          }
          return {
            note: 'Ranges are the editor sliders; values outside may be clamped. Nested objects (hsl, colorGrading, ...) merge: send only the parts to change.',
            adjustments: simple,
            structured_defaults: structured,
            mask_local_adjustments: Object.keys(INITIAL_MASK_ADJUSTMENTS).filter((k) => k !== 'activeTools'),
          };
        }

        case 'export': {
          const paths: string[] = (args.paths || []).map((p: string) => entryFor(p).path);
          if (paths.length === 0) fail('paths is required');
          const format: string = args.format || 'jpeg';
          if (!['jpeg', 'png', 'tiff', 'webp'].includes(format)) fail('format must be jpeg, png, tiff or webp');
          debouncedSetHistory.flush();
          debouncedSave.flush();
          await sleep(300);
          const active = editor().selectedImage;
          const activeIncluded = !!active && paths.some((p) => norm(p) === norm(active.path));
          const exportSettings = {
            filenameTemplate: args.filename_template ?? '{original_filename}',
            jpegQuality: Math.min(100, Math.max(1, Number(args.quality) || 92)),
            tiffBitDepth: args.tiff_bit_depth === 8 ? 8 : 16,
            keepMetadata: args.keep_metadata !== false,
            preserveTimestamps: false,
            resize: args.max_dimension ? { mode: 'longEdge', value: Math.round(args.max_dimension), dontEnlarge: true } : null,
            border: null,
            pad: null,
            stripGps: !!args.strip_gps,
            watermark: null,
            exportMasks: false,
            preserveFolders: false,
            destinationType: 'customFolder',
            subfolder: '',
          };
          // export_images only starts the job; completion is announced by events.
          type Outcome = { kind: 'complete' | 'cancelled' | 'error'; message?: string };
          let finish: (o: Outcome) => void = () => {};
          const outcome = new Promise<Outcome>((resolve) => {
            finish = resolve;
          });
          const stops = await Promise.all([
            listen('export-complete', () => finish({ kind: 'complete' })),
            listen('export-cancelled', () => finish({ kind: 'cancelled' })),
            listen<string>('export-error', (event) => finish({ kind: 'error', message: String(event.payload) })),
          ]);
          try {
            await invoke(Invokes.ExportImages, {
              paths,
              outputFolderOrFile: args.output,
              isExplicitFilePath: false,
              baseOriginFolders: [root],
              exportSettings,
              outputFormat: format,
              currentEditPath: activeIncluded ? active!.path : null,
              currentEditAdjustments: activeIncluded ? editor().adjustments : null,
            });
            const timeout = new Promise<Outcome>((resolve) =>
              setTimeout(() => resolve({ kind: 'error', message: 'Export still running; check the output folder later' }), 540000),
            );
            const done = await Promise.race([outcome, timeout]);
            if (done.kind === 'error') fail(`Export failed: ${done.message}`);
            if (done.kind === 'cancelled') return { exported: 0, cancelled: true };
          } finally {
            stops.forEach((stop) => stop());
          }
          return { exported: paths.length, format };
        }

        case 'cancel_export':
          await invoke(Invokes.CancelExport);
          return { cancelled: true };

        default:
          return fail(`Unsupported operation: ${op}`);
      }
    };

    const listener = listen<Request>('rapidraw-mcp-request', async ({ payload }) => {
      if (disposed) return;
      let result: unknown;
      try {
        result = await handle(payload.op, payload.args ?? {});
      } catch (e) {
        result = { error: e instanceof Error ? e.message : String(e) };
      }
      await invoke('mcp_reply', { id: payload.id, result });
    });
    void listener.then(() => invoke('mcp_ready').catch(() => {}));
    return () => {
      disposed = true;
      void listener.then((off) => off());
    };
  }, []);
}
