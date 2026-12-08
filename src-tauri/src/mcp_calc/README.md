# MCP bridge maths (`mcp_calc`)

The MCP bridge (`src/hooks/useMcpBridge.ts`) drives the editor for an agent. Its measurements and the small
controllers that move sliders toward a measured target are pure computation; they live here, in Rust, behind one
Tauri command, `mcp_calc`, whose request names an `op` (`read`, `measure`, `coverage`, `mask_report`, `incomplete`,
`scopes`, `clean_dress`, `assess`, `rank`, `advice`, `targets`, `spread`, `style_begin`, `style_step`,
`grade_round`, `mask_params`, `mask_lines`; see `mod.rs`). The webview keeps what only it can do: editor state,
renders, canvases.

Pixel data crosses the IPC boundary as raw bytes, not JSON: the request body is
`[u32 LE length of the JSON][JSON arguments][blob 0][blob 1]...`, the JSON naming the blob lengths in `_blobs`;
replies that carry pixels use the same layout (see `wire.rs` and `src/hooks/mcpCalc.ts`). The pixels are the ones the
webview read with `getImageData`, so the Rust figures are the TypeScript figures, bit for bit.

## Inventory (from `useMcpBridge.ts`, `mcpLook.ts`, `mcpPalette.ts`, `parametricCurve.ts` at 92d83fa0)

### Pure computation, moved to Rust

| TypeScript | Rust | What it is |
| --- | --- | --- |
| `mcpPalette.ts`: `paletteOf`, `paletteNumbers`, `describePalette`, `adviceFor` | `palette.rs` | whites/blacks cast and colour families of a render; the advice toward a reference |
| `mcpLook.ts`: `lookOf`, `lookNumbers`, `describeLook`, `targetFor`, `coherent`, `spreadOf` | `look.rs` | tone percentiles and zone casts; match_style targets and coherence |
| `mcpLook.ts`: `Knob`, `Grade` (and the WHEEL fit) | `control.rs` | slider and grading-wheel controllers, as serialisable state |
| `useMcpBridge.ts` `solveStyle` decisions (errors, score, best, staged steps), `brief` | `control.rs` (`StyleSolver`), `look.rs` | one round of match_style's loop |
| `useMcpBridge.ts` auto_grade `solve` decisions (score, best, knob steps) | `control.rs` (`grade_round`) | one round of auto_grade's loop |
| `useMcpBridge.ts`: `statsOf`, `lumaGrid`, `regionDetail`, `coverageOf`, `looksIncomplete` | `stats.rs` | analyze_photo / measure_regions figures, mask coverage, blank-edge check |
| `useMcpBridge.ts`: `drawScopes` (the accumulation and the pixel images) | `scopes.rs` | histograms, waveform, parade, vectorscope, false colour, their figures |
| `useMcpBridge.ts`: `LINEAR_RGB`, `labPixel`, `percentileOf`, `morph3`, `labelComponents`, `cleanDress` | `dress.rs` | dress silhouette cleaning |
| `useMcpBridge.ts`: `lumaPlane`, `laplacianEnergy`, `tileEnergies`, `faceSharpness`, `rankAssessments` and the measuring part of `assessOne` | `assess.rs` | assess_photos sharpness, noise floor and ranking |
| `useMcpBridge.ts`: `toPixelParams`, `toLines` | `masks.rs` | mask coordinates from fractions to image pixels |

### Editor state and webview work, kept in TypeScript

- The request loop, job bookkeeping, `handle` and every tool's orchestration: which photo, which call, in what order.
- Zustand stores (library, editor, settings, UI), React state, undo history (`setAdjustments`, `debouncedSetHistory`),
  `persist`, `waitReady`, `waitInSync`, `confirmSaved`, `refreshEdited`, `activeReady`, `entryFor`, `imageSpace`.
- Rendering and decoding: `render` (`generate_preview_for_path`), `overlayParts`, face/AI mask calls, `createImageBitmap`.
- Canvas work: `smallCanvas`/`canvasFrom` resizing (the browser's resampler defines the pixels every figure is read
  from), `getImageData`, JPEG/PNG encoding (`canvasJpeg`, `applyKeepToMask`), `contactSheet`, and the drawing half of
  the scopes (labels, grid lines, histogram bars, compositing the tiles Rust computes).
- The select_skin and neutral_white nudges: three lines of arithmetic each, interleaved with `handle()` calls that
  write the photo; a round trip to Rust would add a call per round and move nothing worth testing apart.
- Turning a face mask bitmap into weights in `resolveRegion` and `assessOne` (one channel read off `getImageData`).
- auto_grade's planning (which slider each target drives, gains, limits, tolerances) and reading its figures off
  the stats: it validates the agent's arguments and builds the goals each `grade_round` scores.
- Adjustment plumbing: `deepMerge`, `isSubset`, `revisionOf`, `lookResetPatch`, `withoutStyle`, `describeMask`, path
  helpers: they shape editor state, not measurements.
- `src/utils/parametricCurve.ts` (`buildParametricPoints`, `syncCurvePatch`): the curve panel calls
  `buildParametricPoints` synchronously while a slider is dragged and while it renders, and the bridge must build
  exactly the same points; one TypeScript implementation shared by both is what keeps them equal.

## Tests

`cargo test --lib mcp_calc` in `src-tauri`. The fixtures in `fixtures/` were written by `fixtures/generate.mjs`,
which runs the TypeScript of 92d83fa0 (read from git) on seeded synthetic images; the Rust tests rebuild the same
images from the same seeds and compare every figure.
