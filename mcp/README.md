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
Look for `TIMEOUT`, `NOT delivered`, `OUT OF SYNC`, `STOPPED`, `rejected`. `python repro.py <busy|abandon|reopen|minimized|verify>`
provokes the usual suspects on disposable copies.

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
- Re-running replaces the mask with the same name (`replace_name`), so there is never a duplicate. Do not
  rely on `delete_mask` right after `open_photo` of a photo edited earlier in the session: the editor can
  report a stale mask count. Check `masks_total` in the reply instead.
- Never delete the owner's own mask before the replacement is checked, and keep a backup of the sidecars
  (`.rrdata`) before bulk edits.
- Masks use the oriented, **uncropped** image. A cropped photo's preview shows different coordinates.
- `list_masks` summarises brush strokes (tool, size, point count, bounding box); `detail: "full"` returns every point.

## Tools (36)

Library: `status`, `list_folders`, `open_folder`, `list_photos`, `select_photos`, `open_photo`,
`get_photo`, `set_rating`, `set_flag`, `set_color`, `set_tags`, `set_filter`, `trash_photos`,
`copy_adjustments`, `paste_adjustments`, `set_view`.
Develop: `describe_adjustments`, `get_adjustments`, `set_adjustments`, `reset_adjustments`, `undo`,
`redo`, `transform_photo` (rotate/flip/straighten/crop), `auto_adjust`, `list_presets`, `apply_preset`.
Seeing: `preview_photo` (after/before/side_by_side, zoomed region), `analyze_photo`.
Masks: `list_masks`, `add_mask` (linear, radial, brush, all, ai-subject, ai-foreground, ai-sky, ai-text,
ai-face, ai-dress), `select_dress` (the dress in many photos at once), `update_mask`, `delete_mask`,
`mask_overlay`.
Output: `export_photos`, `cancel_export`.

## Checks

```powershell
python smoke.py            # handshake, 36 tools, disconnected error path
python smoke.py --live     # full integrated suite against the running editor
python stress.py raw-copias  # 4 parallel clients, no crossed responses
python client.py <tool> '<json>'   # one-off call; SAVE_IMAGE=out.jpg keeps the returned image
```

## Known limits

- Windows only (named pipe). One editor request at a time; the server queues, the editor serializes.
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
