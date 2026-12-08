// The parametric curve is stored as slider settings (parametricCurve) but rendered from points (curves). The curve
// panel turns the settings into points whenever a slider moves; anything else that writes parametricCurve (the MCP
// bridge) must do the same, or the photo keeps rendering the old points. Both use the functions in this file.
import { Coord, Curves, DEFAULT_PARAMETRIC_CURVE_SETTINGS, ParametricCurveSettings, getDefaultCurves } from './adjustments';

export const CURVE_CHANNELS = ['luma', 'red', 'green', 'blue'] as const;
type Channel = (typeof CURVE_CHANNELS)[number];

export function buildParametricPoints(settings: ParametricCurveSettings): Array<Coord> {
  const vH = settings.highlights / 100;
  const vL = settings.lights / 100;
  const vD = settings.darks / 100;
  const vS = settings.shadows / 100;

  const blackYOffset = settings.blackLevel;
  const whiteYOffset = settings.whiteLevel;

  const s1 = settings.split1 / 100;
  const s2 = settings.split2 / 100;
  const s3 = settings.split3 / 100;

  const xH = (s3 + 1) / 2;
  const xS = s1 / 2;
  const xs = [0, xS, s1, s2, s3, xH, 1];

  const SLIDER_GAIN = 1.2;
  const MAX_DISPLACEMENT = 0.35;

  const response = (v: number, x: number): number => {
    const headroom = v >= 0 ? 1 - x : x;
    const compressedHeadroom = Math.sqrt(headroom);
    const sigmoid = Math.tanh(v * SLIDER_GAIN);
    return sigmoid * MAX_DISPLACEMENT * compressedHeadroom;
  };

  const ys = [
    0,
    xS + response(vS, xS),
    s1 + (response(vS, s1) + response(vD, s1)) / 2,
    s2 + (response(vD, s2) + response(vL, s2)) / 2,
    s3 + (response(vL, s3) + response(vH, s3)) / 2,
    xH + response(vH, xH),
    1,
  ];

  const clamp = (v: number) => Math.max(0, Math.min(1, v));

  const points = xs.map((x, i) => ({
    x: x * 255,
    y: clamp(ys[i]) * 255,
  }));

  if (points.length >= 2) {
    points[0].y = Math.max(0, Math.min(255, points[0].y + blackYOffset));

    const lastIndex = points.length - 1;
    points[lastIndex].y = Math.max(0, Math.min(255, points[lastIndex].y + whiteYOffset));
  }

  return points;
}

// The ranges of the curve panel's sliders and splitters.
export const PARAMETRIC_LIMITS: Record<keyof ParametricCurveSettings, [number, number]> = {
  darks: [-100, 100],
  shadows: [-100, 100],
  lights: [-100, 100],
  highlights: [-100, 100],
  whiteLevel: [-100, 0],
  blackLevel: [0, 100],
  split1: [10, 90],
  split2: [10, 90],
  split3: [10, 90],
};
const SPLIT_GAP = 10;

/** The curve fields of global or mask adjustments. */
export interface CurveFields {
  curveMode?: string;
  curves?: Curves;
  pointCurves?: Curves;
  parametricCurve?: Partial<Record<Channel, Partial<ParametricCurveSettings>>>;
}
type Patch = Record<string, unknown>;

export interface CurveSync {
  /** The patch to merge: the caller's, with curves, pointCurves and curveMode made consistent with it. */
  patch: Patch;
  notes: string[];
  clamped: Record<string, { asked: number; used: number }>;
}

/**
 * Make a patch render what it says, the way the curve panel would. `current` holds the adjustments the patch is
 * merged into (global or a mask's). parametricCurve renders only in parametric mode and only through curves, so:
 * - a patch with parametricCurve switches to parametric mode (unless it asks for point mode) and rebuilds curves of
 *   every channel from the settings, saving the point curves in pointCurves as the panel does;
 * - a patch with curves and no parametricCurve on a photo in parametric mode is a point-curve edit: point mode;
 * - a patch that asks for point mode on a photo in parametric mode restores the saved point curves.
 * Values outside the panel's ranges are clamped and reported; unknown keys are refused.
 */
export function syncCurvePatch(current: CurveFields | undefined, input: Patch): CurveSync {
  const patch: Patch = { ...input };
  const notes: string[] = [];
  const clamped: Record<string, { asked: number; used: number }> = {};
  if (['curves', 'pointCurves', 'parametricCurve', 'curveMode'].every((k) => patch[k] === undefined)) {
    return { patch, notes, clamped };
  }
  const asked = patch.curveMode;
  if (asked !== undefined && asked !== 'point' && asked !== 'parametric') {
    throw new Error('curveMode must be "point" or "parametric"');
  }
  const before: 'point' | 'parametric' = current?.curveMode === 'parametric' ? 'parametric' : 'point';
  const hasParametric = patch.parametricCurve !== undefined;
  const hasCurves = patch.curves !== undefined;
  let mode = asked ?? before;
  if (hasParametric && asked === undefined && before !== 'parametric') {
    mode = 'parametric';
    notes.push('curveMode set to parametric: parametricCurve only renders in that mode');
  }
  if (hasCurves && !hasParametric && asked === undefined && before === 'parametric') {
    mode = 'point';
    notes.push('curves given without parametricCurve: curveMode set to point, which renders those points');
  }

  let settings: Record<Channel, ParametricCurveSettings> | undefined;
  if (hasParametric) {
    if (typeof patch.parametricCurve !== 'object' || patch.parametricCurve === null || Array.isArray(patch.parametricCurve)) {
      throw new Error('parametricCurve must be an object of channels (luma, red, green, blue)');
    }
    const cleanPatch: Partial<Record<Channel, Partial<ParametricCurveSettings>>> = {};
    for (const [channel, values] of Object.entries(patch.parametricCurve)) {
      if (!(CURVE_CHANNELS as readonly string[]).includes(channel)) throw new Error(`Unknown parametricCurve channel: ${channel}`);
      if (typeof values !== 'object' || values === null) throw new Error(`parametricCurve.${channel} must be an object`);
      const out: Partial<ParametricCurveSettings> = {};
      for (const [key, value] of Object.entries(values as Record<string, unknown>)) {
        const range = PARAMETRIC_LIMITS[key as keyof ParametricCurveSettings];
        if (!range) throw new Error(`Unknown parametricCurve setting: ${channel}.${key}`);
        if (typeof value !== 'number' || !Number.isFinite(value)) throw new Error(`parametricCurve.${channel}.${key} must be a number`);
        const used = Math.min(range[1], Math.max(range[0], value));
        if (used !== value) clamped[`parametricCurve.${channel}.${key}`] = { asked: value, used };
        out[key as keyof ParametricCurveSettings] = used;
      }
      cleanPatch[channel as Channel] = out;
    }
    settings = {} as Record<Channel, ParametricCurveSettings>;
    for (const channel of CURVE_CHANNELS) {
      const merged: ParametricCurveSettings = {
        ...DEFAULT_PARAMETRIC_CURVE_SETTINGS,
        ...(current?.parametricCurve?.[channel] ?? {}),
        ...(cleanPatch[channel] ?? {}),
      };
      // The splitters keep their order with a gap between them, as when dragged.
      const s1 = Math.min(merged.split1, merged.split2 - SPLIT_GAP);
      const s3 = Math.max(merged.split3, merged.split2 + SPLIT_GAP);
      if (s1 < PARAMETRIC_LIMITS.split1[0] || s3 > PARAMETRIC_LIMITS.split3[1]) {
        throw new Error(`parametricCurve.${channel}: split1 < split2 < split3 need ${SPLIT_GAP} points between them, within 10-90`);
      }
      if (s1 !== merged.split1 || s3 !== merged.split3) {
        notes.push(`parametricCurve.${channel}: splits moved apart to keep ${SPLIT_GAP} points between them`);
        merged.split1 = s1;
        merged.split3 = s3;
        cleanPatch[channel] = { ...(cleanPatch[channel] ?? {}), split1: s1, split3: s3 };
      }
      settings[channel] = merged;
    }
    patch.parametricCurve = cleanPatch;
  }

  if (mode === 'parametric') {
    const source: Record<Channel, ParametricCurveSettings> =
      settings ??
      (Object.fromEntries(
        CURVE_CHANNELS.map((c) => [c, { ...DEFAULT_PARAMETRIC_CURVE_SETTINGS, ...(current?.parametricCurve?.[c] ?? {}) }]),
      ) as Record<Channel, ParametricCurveSettings>);
    if (before !== 'parametric' && patch.pointCurves === undefined) {
      patch.pointCurves = structuredClone(current?.curves ?? getDefaultCurves());
    }
    if (hasCurves) notes.push('in parametric mode the curve points come from parametricCurve; the curves given were replaced');
    patch.curves = Object.fromEntries(CURVE_CHANNELS.map((c) => [c, buildParametricPoints(source[c])]));
  } else if (before === 'parametric' && !hasCurves) {
    patch.curves = structuredClone(current?.pointCurves ?? getDefaultCurves());
  }
  if (mode !== before || asked !== undefined) patch.curveMode = mode;
  return { patch, notes, clamped };
}
