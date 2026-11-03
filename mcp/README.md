# RapidRAW MCP connector

Lets an AI agent (Claude Code, Codex, OpenCode, DeepSeek Harness, any stdio MCP client) drive a running
RapidRAW through its real editor: library, develop, local masks (including AI segmentation),
previews and export. The agent works on the same state the user sees; manual changes in the
window are visible to the agent and vice versa.

```
agent (MCP client) -> rapidraw-mcp.exe (stdio) -> authenticated named pipe -> RapidRAW bridge
```

## Install (one time)

```powershell
cd mcp
cargo build                  # the MCP server
# build the app once (see "Building" below), then:
.\install.ps1               # installs "MCP RapidRAW" and registers the agents
```

`install.ps1` copies the MCP-enabled RapidRAW and the server to
`%LOCALAPPDATA%\Programs\MCP RapidRAW`, creates `%APPDATA%\RapidRAW-MCP\config.json` (private random secret +
allowed folders, default `Pictures\RapidRAW-MCP`), registers the server in Claude Code, Codex, OpenCode and
DeepSeek Harness, and puts a **MCP RapidRAW** shortcut on the Desktop and in the Start menu. Run it again after
a rebuild. `setup.ps1 -Roots <folder>` allows more folders.

Nothing else is needed afterwards:

- **Agents open the editor by themselves.** When an agent calls a tool and no editor is running, the server
  starts the installed MCP RapidRAW and waits for it (about 10 s). If the regular RapidRAW is open instead,
  the call explains it must be closed (it has no bridge and would share the same settings).
- **Same sessions as RapidRAW.** The app uses the same data folder and settings as the regular RapidRAW
  (`%APPDATA%\io.github.CyberTimon.RapidRAW`), so your open folders, last session and edits are the same ones.
  When an agent opens a folder it is saved like a manual "Open folder".
- RapidRAW and the server both read the config file, so **no client needs environment variables or secrets**
  (this also works for agents that scrub the environment of the servers they start).

Without a config file RapidRAW behaves exactly like stock RapidRAW: the bridge never starts.

### Client entries (if you register by hand)

| Client | Entry |
|---|---|
| Claude Code | `claude mcp add rapidraw --scope user -- "<path>\rapidraw-mcp.exe"` |
| Codex | `[mcp_servers.rapidraw]` with `command = '<path>\rapidraw-mcp.exe'`, `tool_timeout_sec = 900` |
| OpenCode | `"mcp": {"rapidraw": {"type": "local", "command": ["<path>\\rapidraw-mcp.exe"], "enabled": true, "timeout": 900000}}` |
| DeepSeek Harness | entry in `~/.dsh/profiles/desktop/cordis.patch.yml`: `- id: mcp-rapidraw`, `name: '@deepseek-ai/dsh-mcp-client'`, `config: {serverName: rapidraw, transport: stdio, command: '<path>\rapidraw-mcp.exe', toolCallTimeoutMs: 900000}` (default tool timeout is 60 s) |

AI masks and exports can take minutes on CPU: keep the tool timeout generous (defaults of 60-120 s
are too short for text segmentation on a 24 MP photo). DeepSeek Harness forwards tool images to the model only
when the model accepts image input; `analyze_photo` numbers work either way.

## Safety model

- Only the folders in `config.json` are reachable. Relative paths resolve against the first folder;
  absolute paths must be inside an allowed folder. `..`, other drives and non-image files are refused.
- Exports go to a subfolder and are refused if that folder holds the originals.
- `trash_photos` needs an explicit list (max 200) and reports per file whether the file really left the disk.
- Edits are non-destructive RapidRAW sidecars; originals are never rewritten.
- Mutating tools verify the saved result (rating/flag/color/tags re-read from metadata, adjustments
  compared with the persisted sidecar, export checked on disk) instead of trusting the UI.
- `set_adjustments` can carry `expected_revision` to refuse edits on a photo that changed meanwhile.
  Values outside the slider range are kept inside it and reported in `clamped`.
- `saved: true` means the sidecar on disk was written and read back with the same masks (and the requested
  values). When it is `false`, `save_problem` says why. Masks are compared by id because AI bitmaps are stored apart.
- `open_photo` waits until the editor agrees with the saved sidecar and refuses otherwise, so an edit never
  starts from a stale cache. `paste_adjustments` and `reset_adjustments` return `ok` plus one row per photo,
  confirmed from the saved sidecar (both finish their writes after the editor has already answered).
- When a segmentation fails, the reply carries the real cause (`failure` / the warning text), not just "no mask".

## Diagnosing a failure

Every call is a line in `%APPDATA%\RapidRAW-MCP\bridge.log` (UTC; 2 MB, one older generation) written by the
server (`srv <pid>`), the bridge and the editor window (`app`), all with the same 8-character call id.
Look for `TIMEOUT`, `NOT delivered`, `OUT OF SYNC`, `STOPPED`, `rejected`. `rapidraw-mcp.exe --doctor` reads this
log, checks the configuration, the install and the bridge, and prints the fix for each problem.
RapidRAW's own `app.log` keeps the previous run as `app.previous.log`.

## Usage reports (one Markdown file per session)

Every agent session that uses the MCP leaves a report in `%APPDATA%\RapidRAW-MCP\reports\`, named
`<UTC date>-<UTC time>_pid<server pid>.md`. The server writes it after every call (so it is complete even if the
agent just closes; a connection that never calls a tool leaves none), and it holds:

- the verdict (`CLEAN`, `WITH WARNINGS` or `WITH FAILURES`), the start time (UTC), the agent that connected and the
  server version;
- **What needs attention**: each failed call (`FAIL`) and each call that succeeded but did not do everything
  (`WARN`: photos with `ok: false`, `saved: false`, warnings, a failed or cancelled job), with the `[code]` of the
  error and what to try; plus automatic observations (an automatic editor restart, bulk tools used without
  `plan_task`, calls over 45 s);
- a table per operation (calls, ok, warnings, failures, total time, slowest) and the call log, with the same 8
  character call id that `bridge.log` uses, so the technical detail is one search away. Past 400 calls the first
  and last ones and every problem are kept.

Only names, timings and error text go in: no images or file contents. To review how the MCP has been doing, open
the latest reports (or search them for `FAIL`).

## For agents that cannot see images

Every `preview_photo` carries an `analysis` block (mean RGB, luminance percentiles, clipped
shadows/highlights, saturation, warm/cool balance, 3x3 luminance map) and `analyze_photo` returns the
same without an image, optionally for a region or **inside vs outside a mask** (coverage, bounding box,
centroid). `mask_overlay` also includes those mask statistics. A vision model gets the picture *and* the numbers.

## Selecting a subject (the wedding dress): what we learned

Tried on 84 photos of a real wedding session, in this order, and what each taught:

| Method | Result |
|---|---|
| Brush strokes placed by eye | Scalloped edges, gaps in the skirt, strokes that spill onto the groom's blue suit. Fine for touching up, wrong for the outline. |
| `ai-text` ("white wedding dress of the bride") | Follows the real outline. But it often takes more than the dress: the bride's face and hair, arms, a bridesmaid's gown, the groom's shirt. |
| `ai-text` + subtractive `brush` | Clean when the extra piece is one known spot (the head). Brush edits (`add_lines`) on an AI component are ignored, so the cut must be a second component of the same mask. |
| **`ai-dress` / `select_dress`** | The AI outline cleaned automatically with the photo's own pixels. This is the method to use. |

How `ai-dress` cleans the silhouette (all in the editor, on the AI bitmap, at 800 px working size):

1. The dress colour is read from the calm, lit half of the silhouette, then re-read from its biggest piece.
2. Pixels are dropped when they are skin (judged by their own hue, so light that is warm on one side of the
   dress does not matter), dark (hair), strong colour outliers, or inside a box you excluded or outside a
   `region` you set. Lighting that changes across the dress is tolerated on purpose.
3. Thin bridges (hands and arms touching a bridesmaid) and hair strands are cut. The biggest piece is the
   dress; other pieces are kept only when they are small and next to it (bodice above the bouquet, lace on
   the train). A big separate piece is somebody else's gown and is dropped.
4. The result is multiplied into the AI bitmap at its original size, so the edge stays as sharp as the AI's.
5. The reply says what was removed (`removed_by_*_pct`, `pieces_dropped`) and where the mask landed
   (`check.coverage_pct`, `check.bbox`). A mask that still holds somebody else shows as a bbox that is too wide:
   rerun that photo with `exclude`.

Rules for agents:

- Use `select_dress` with a list of photos instead of one `open_photo` + `add_mask` + `mask_overlay` per photo.
  It returns one row per photo (`coverage_pct`, `bbox`, `removed_pct`, `masks_total`, warnings); ask for
  `preview: true` only to see a contact sheet of the red overlays, then look closer at the rows that look off.
- Photos without a bride (groom with friends, details of hands) come back `ok: false`. Leave them alone.
- If a bridesmaid or the groom is still inside, rerun just that photo with `exclude: [{x1,y1,x2,y2}]`, or
  `region` to keep only the bride's side. `chroma_scale` above 1 keeps more colour variation inside the dress.
- Re-running replaces the mask with the same name (`replace_name`), so there is never a duplicate. The reply's
  `masks_total` is the count after the change; `open_photo` now waits for the editor to agree with the saved
  sidecar, so the count it shows is trustworthy.
- Never delete the owner's own mask before the replacement is checked, and keep a backup of the sidecars
  (`.rrdata`) before bulk edits.
- Masks use the oriented, **uncropped** image. A cropped photo's preview shows different coordinates.
- `list_masks` summarises brush strokes (tool, size, point count, bounding box); `detail: "full"` returns every point.

## Long operations are jobs

`export_photos`, `select_dress`, AI masks and anything else that takes time never end in a client timeout.
If a call is still going after about 45 seconds, the reply is a **job id** (`state: running` or `queued`)
instead of a result, and the work carries on inside the editor even if the agent stops waiting, disconnects
or is closed:

- `job_status {job}`: state (`queued`, `running`, `cancelling`, `done`, `failed`, `cancelled`), progress
  (`done`/`total`/`last`), the results so far for `select_dress`, and the full result once done (for an export,
  the files that really landed on disk). Answers at once, even while the editor is busy.
- `cancel_job {job}`: removes a queued job, or asks a running one to stop at its next step (one photo, one
  segmentation). What was already done is kept and shown by `job_status`.
- Never repeat the call that returned a job id: it would queue the same work twice.
- `status` also shows what the editor is running and how many jobs wait. Jobs run one at a time, in order.
- A job counts as *overdue* only after a long silence (no progress, no answer). It keeps its place until the
  window answers or reloads, so nothing ever runs on top of it; `job_status` then says `quiet_for_s`.
- Finished jobs are kept for an hour (the last 12). `RAPIDRAW_MCP_DETACH_S` shortens the 45 s hand-off, for tests.

Errors carry a code in brackets that says what to fix: `[editor_not_open]`, `[editor_not_installed]`,
`[stock_rapidraw_open]`, `[bridge_not_started]`, `[ui_not_ready]`, `[ui_not_responding]`, `[ui_reloaded]`,
`[version_mismatch]`, `[unknown_job]`, `[bridge_connection]`, `[server_timeout]`.

## Planning, culling and recovery

- `plan_task {goal, folder}`: call it first for any request with several steps. The server reads the folder (images,
  RAW+JPEG pairs, edits already there) and returns an ordered plan built from these tools, with time estimates,
  warnings and the limits of the tools. It understands goals written in Spanish or English (cull, rate, a look, the
  dress, skin, export). Bulk and destructive tools (`trash_photos`, `select_dress`, `export_photos`, `assess_photos`)
  add a note to their reply when no plan was made in the session.
- `assess_photos {paths}`: measures instead of eyeballing. Per photo it takes the sharpness of the largest face (the
  face model runs on each photo), of the whole frame and of its sharpest region, with the photo's own noise floor
  taken off, plus exposure and clipping. It returns the suspected blurry shots (the face far softer than the rest of
  its frame, or far below the set), a suggested star rating per photo by position in the set, and with `apply_stars`
  writes the stars (a RAW+JPEG partner gets the same rating). A long job: follow it with `job_status`.
  It ranks photos against each other, so judge the doubtful ones with a zoomed `preview_photo` before trashing.
  Photos are compared with the others of their own file type (one camera: ARW, DNG, CR2 render very different
  amounts of fine detail at the same size) once a type has 8 photos; a photo is a blur suspect only when it is far
  below its type (z under -2 and under half its typical sharpness) or its face is far softer than its frame and (z under -1) than the faces of its type. With
  faces the frame is measured at 2000 px instead of 1200. While the bridge is on, the editor keeps at most two decoded
  photos in memory (the default of five ended in an out-of-memory abort after ~50 minutes on 7 GB).
- `job_status {job, wait_s}`: with `wait_s` (up to 40) the answer is held until the job finishes, so an agent can
  wait without a sleep of its own.
- `restart_editor`: when `status` keeps failing with `[ui_not_responding]` the window is frozen (usually after a GPU
  out-of-memory error). It closes MCP RapidRAW and opens it again; photos and edits are safe because they are saved
  as you go, jobs that were running are lost. If RapidRAW switched itself to its OpenGL backend after the crash (which
  closes at the first use on some cards), it puts the backend back to `auto`. A healthy editor is left alone.

Masks are transactional: when a mask cannot be made (no dress found, a segmentation error), the photo keeps the mask
it was to replace and the reply says `[mask_not_created]` with the cause. Memory errors and "No original image
loaded" are retried before a photo is given up on.

- `select_dress ... mode: "neutral_white"` nudges each dress mask's temperature and tint until the inside of the dress
  measures neutral, and reports the values it used.
- `select_skin {paths}` makes the face and body skin mask per photo, measures the skin inside it and tunes exposure,
  saturation and warmth (up to three steps, lift capped at +0.7 EV) toward a target luminance; rows warn when the skin
  is still dark, pale or grey.
- `open_photo` says `preview_only` when a RAW decodes to nothing but its embedded thumbnail; `paste_adjustments` lists
  the settings it pasted and, for big batches, returns counts and failures only.

Previews and analyses are rendered at the size that was asked for, not at full resolution and shrunk afterwards: a
24 MP frame processed whole costs hundreds of MB of GPU memory, and repeating that is what exhausted it.

## Copying the look of a reference photo

A look is copied the way a photographer does it: by understanding how the reference was made and then judging each
photo by eye. Averages of a picture follow its subject (a field makes every photo green), so a mechanical filter
makes a bad style; the tools below give the agent objective readings and the means to apply and re-check one photo
at a time.

- `analyze_reference {reference}`: the reference as a picture plus its palette. Whites and blacks are measured on
  near-neutral pixels (level and colour cast: the cast of the light and the grade, not of the objects) and every colour
  family the editor can adjust (reds ... magentas) with its share of the picture, saturation, luminance and hue.
  The reference must be a file inside an allowed folder (a chat attachment is not one: copy it into the work folder).
- `compare_to_reference {path, reference}`: one picture (reference, the photo now), both palettes, and
  `to_get_closer`: the measured differences as suggestions in the editor's controls (for example "greens 62% saturated
  against the reference's 34%: saturation about -40"; "this colour is 40% of the photo and almost absent from the
  reference: tame it"). Suggestions, not orders; changes nothing.
- `style_photo {path, reference, patch, reset}`: opens the photo, optionally clears its look (tone, colour, HSL,
  grading, curves; masks, crop and detail stay), applies the patch (global sliders, `hsl`, `colorGrading`, `curves`),
  saves it and returns one picture (reference, before, after) with both palettes. Each photo gets its own settings.
- `review_set {reference, paths}`: one numbered sheet of up to 24 photos next to the reference, with whites, blacks,
  brightness and green saturation per photo and the spread across the set, to judge the gallery.
- `match_style` is an experimental mechanical pass on tone only (colour families are off unless asked for): it does not
  understand whites or the light of each scene. Do not use it as the style.

Not measured: grain, vignette and halation. The protocol number did not change: an editor opened before these tools
existed answers `[editor_outdated]` for them and works as before for everything else until it is reopened.

## Tools (47)

Library: `status`, `list_folders`, `open_folder`, `list_photos`, `select_photos`, `open_photo`,
`get_photo`, `set_rating`, `set_flag`, `set_color`, `set_tags`, `set_filter`, `trash_photos`,
`copy_adjustments`, `paste_adjustments`, `set_view`.
Develop: `describe_adjustments`, `get_adjustments`, `set_adjustments`, `reset_adjustments`, `undo`,
`redo`, `transform_photo` (rotate/flip/straighten/crop), `auto_adjust`, `list_presets`, `apply_preset`.
Seeing: `preview_photo` (after/before/side_by_side, zoomed region), `analyze_photo`.
Masks: `list_masks`, `add_mask` (linear, radial, brush, all, ai-subject, ai-foreground, ai-sky, ai-text,
ai-face, ai-dress), `select_dress` (the dress in many photos at once), `select_skin` (lighter skin in many photos at
once), `update_mask`, `delete_mask`,
`mask_overlay`.
Output: `export_photos`, `cancel_export`.
Jobs: `job_status`, `cancel_job`.
Look: `analyze_reference`, `compare_to_reference`, `style_photo`, `review_set` (copy a reference look photo by photo), `match_style` (experimental, tone only).
Planning and recovery: `plan_task`, `assess_photos`, `restart_editor`.

## Checks

```powershell
.\target\debug\rapidraw-mcp.exe --doctor   # what is wrong and what to do (never starts or changes anything)
cargo test                 # scheduling of the bridge (queue, jobs, cancel, reload) against a fake editor
python smoke.py            # handshake, 47 tools, disconnected error path
python smoke.py --live     # full integrated suite against the running editor
python stress.py raw-copias  # 4 parallel clients, no crossed responses
python repro.py verify     # saved is real; ranges; paste/reset confirmed (also: busy abandon queue reload jobs)
python client.py <tool> '<json>'   # one-off call; SAVE_IMAGE=out.jpg keeps the returned image
```

`repro.py` works only on a throwaway folder it creates inside the first allowed folder (and deletes). For its
`jobs` scenario start the editor with `RAPIDRAW_MCP_DETACH_S=2`.

## Known limits

- Windows only (named pipe). The editor runs one job at a time, in order; reads (`status`, `list_folders`,
  `job_status`, `cancel_job`, `cancel_export`) are answered immediately.
- Text-prompt AI masks run on the CPU when the GPU provider fails (about 2 minutes for 24 MP).
- `ai-face` sometimes misses a face (seen on a veiled bride); add a brush component to cover it.
  `ai-foreground` can return no mask; the tool warns and `mask_overlay` shows it. A text prompt works as a fallback.
- Coordinates for masks and crops are fractions of the oriented, uncropped image.
- Virtual copies and library import are not exposed.

## Building (this PC)

Build with `RUSTUP_TOOLCHAIN=stable`, `CARGO_TARGET_DIR=C:\rr-target2`, `CARGO_BUILD_JOBS=2` and
`npx tauri build --debug --no-bundle`. The pinned 1.98 toolchain gets blocked by Windows app control, and
with 7 GB of RAM the build needs the regular RapidRAW closed. The result is a debug-profile build
(optimized, no LTO, no auto-update); it is the same code as RapidRAW plus the bridge.
