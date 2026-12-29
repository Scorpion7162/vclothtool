# vClothTool usability and accessibility audit

Windows, 29 December 2026. The starting point was the local 0.1.127 working tree, including its existing performance changes. Findings describe that tree. Earlier material in `docs/ux-audit/` is historical context. The current studio uses dark panels, blue selection and Segoe UI. This pass preserves those tokens.

The first pass recorded 44 findings with implemented changes. A second pass addressed all seven follow-up areas below, with the remaining limits called out separately. A third pass extended per-control Windows accessibility, keyboard navigation and editing. A fourth pass added text navigation, wrapped Notes, display scaling, theme colours and point-by-point keyboard mesh inspection. The highest-impact changes prevent incorrect builds, lost edits and actions on the wrong asset.

## Method

Follow a first-time creator from an empty profile to a checked FiveM resource. Repeat as a creator maintaining multiple projects, editing variants, comparing outfits and rebuilding after repairs. These are expert walkthroughs. No user participants were observed. Use isolated Windows desktops, temporary profiles and disposable fixtures for native runs. Distinguish native results, simulated GPUI interaction, command-line integration, unit tests and source inspection.

High severity covers lost edits, wrong output, inaccessible primary tasks or actions applied to the wrong asset. Medium covers recoverable mistakes, hidden features and repeated work. Low covers local presentation and wording.

## Findings and changes

The steps below reproduce the original problems. The last column describes the implemented behaviour. The evidence section distinguishes tests on Windows from simulated interactions and review of the code. Severity reflects the likely consequence for a creator.

### Starting, opening and navigating

| Severity | Reproduction and impact | Change |
| --- | --- | --- |
| High | On a short window use Shift+Tab through New project, then Enter on Project settings. Focus could leave the visible actions or open tattoo setup instead. | Build focus order from the same actions as the screen. Scroll the active choice into view, including reverse traversal. |
| Medium | Start a pack without knowing the effect of Stable IDs, linked files or a drop. Return to two recent projects with the same path prefix. | Explain setup choices and drop destinations, preserve the distinguishing end of the path and expose the full path on hover. Omit meaningless arrows for a single makeup choice. |
| Medium | In an open project try Quick Look from Commands. It was offered even where it would fail. | Offer it on Home. Allow commands opened over Quick Look to own keyboard input until dismissed. |
| High | Open a menu while a folder field or a modal is active. Type a command, hold Enter or press Escape. A background action could run or consume the key. | Prioritise the visible overlay, isolate file drops and suppress repeated commits and unintended modified shortcuts. Preserve repeat for typing and navigation. |
| Medium | Open File and try to import using just the keyboard. Previously only horizontal movement and Escape worked. | Alt+F opens File. Arrows, Tab, Home, End, Enter, Space and Escape navigate the displayed commands. Align the Import submenu to the trigger and distinguish focus from hover. |
| Medium | Use F6 with folded panels, then open Commands. Region mode could linger or target an invisible panel. | Reveal the chosen region, show the active action and clear navigation state when another surface takes focus. Shift+F10 opens the selected garment menu. |
| Medium | Open Keyboard shortcuts in Commands and attempt to reach Remove shortcut with the pointer. Search prompts could also become part of the query. | Scroll and page through results, keep focus visible, separate the prompt from typed text and handle clipboard actions. |
| High | Begin renaming or editing a texture from a context menu, then try to finish or cancel. Modified keys could edit text, delete a row or trigger the wrong shortcut. | Close the invoking menu, guard editing modes, support validated paste in inline fields and prevent Ctrl+S inserting text. Support Ctrl+Shift+Z alongside Ctrl+Y in applicable histories. |
| Medium | Open Settings or Build pack and try to finish without a mouse. A replacement project could also show an add-on-only dump option. | Arrow keys and Space operate settings. Use arrows for the build target, Tab and Space for options and Ctrl+Enter to proceed. Limit options and commands to applicable targets. |

### Finding, selecting and comparing garments

| Severity | Reproduction and impact | Change |
| --- | --- | --- |
| High | Expand both sidebars, then shrink to a 1,000 px window. Saved widths could consume the preview and hide actions. | Constrain effective pane widths around a 340 px preview allowance while retaining preferred widths for a later resize. Wrap library filters and keep compact fields and focus indicators visible. |
| Medium | Press Ctrl+F during setup or with a collapsed library. Input could go to an invisible search. | Require a library context, reveal the field and distinguish active search. Caret-only moves reuse the filtered rows. |
| Medium | Search for an alternate YDD or YTD by filename, or look for a reserved ID among similar garments. | Match explicit .ydd and .ytd queries against asset filenames, including alternates. Prefer English display names when present, identify reservations and retain source filenames on hover. |
| Medium | Filter to Clothing, then select a prop category. Some categories were unavailable and conflicting choices produced an empty list. | Offer all 25 supported slots with names and game codes. Clear conflicting kind filters. Alt+Down opens the list. Arrows, Home, End and paging move focus. Enter or Space selects and Escape cancels. |
| Low | At 1,000 × 640 open Category. Only five rows fit, with no indication more choices exist. Press F1 or Alt+F. | Display the category count and a scroll cue. Close the list when opening Commands or File. Verified in the compact desktop capture and GPUI shortcut tests. |
| Medium | Combine Issues, marked items and text until no garments match. A hidden scope could survive resetting the view. | Differentiate clearing text from resetting filters, expose scope changes and provide recovery actions in the empty state. |
| High | Shift-select in a folded or filtered list, then use a bulk action or change marks in duplicate comparison. The operation could target an unexpected set or exit early. | Use the visible row order and larger mark targets. Re-mark matches with Ctrl+A in comparison, retain the comparison while marks remain and restore the previous view when the last mark disappears, including through undo. |
| Medium | Move through folders, Recent or grid pages and compare the highlighted row to the rendered item. | Keep the selected identity and preview consistent. Regression checks compare the row, filename and rendered garment and verify page boundaries. |

### Import, matching and review

| Severity | Reproduction and impact | Change |
| --- | --- | --- |
| High | Scan gender-specific folders with a fallback gender, then inspect the review. Review could classify the same files differently. | Use the same gender evidence for scanning and review. Report actual matches separately from reserved rows and unmatched textures. |
| Medium | Drop a folder containing unsupported files, a model without its dictionary or a damaged ZIP. Errors made it difficult to identify the file to repair. | Identify unsupported input, unmatched files, failed extraction members and archives. Include the offending texture in batch errors. Keep failed imports unpublished. |
| High | In texture-size review press Ctrl+S or Ctrl+R, or hold a decision key. A modified key could silently choose an action. | Require deliberate decisions, keep numeric toggles aligned with visible rows and reject modified and repeated actions. |
| Medium | Filter a long import review after selecting several rows. Check the selection, page forward and toggle a row. | Show hidden selections and warnings, page through results and map visible positions back to the original records. |
| High | Start a picker or background import and change active context before it returns. | Limit restoration to the originating context, keep busy overlays in control and prevent a delayed completion from silently applying to an unrelated tab. |
| Medium | In the grzy or Durty picker search for male, paste a query or remove every match. Previously female could match male. | Match gender words distinctly, allow paste and clear, and make empty results explicit. |
| Medium | Inspect a filtered project difference, migration record or shop item, then return. Focus and the current page could be lost. | Follow the actual filtered row, scroll keyboard selections into view and preserve the relevant search and page on return. |

### Viewport, Fit to Body and texture editing

| Severity | Reproduction and impact | Change |
| --- | --- | --- |
| High | Show a pinned image or Wipe, then paint or change the camera over hidden live pixels. | Guard hidden edits, restrict painting to live pixels and let Escape return to the live view without losing edits. Shift+Left and Shift+Right position the divider. |
| Medium | Repeatedly tilt with the keyboard, recall an empty camera slot or inspect a mesh in Quick Look. | Match drag limits, expose saved views, disable empty recall and clarify mesh actions. Test real framing through both wide and portrait resizes. |
| High | Choose an alternate model with the inspector collapsed, then invoke Fit to Body. Fitting could use the base mesh with its controls out of sight. | Open and reveal the fit controls and use the displayed alternate. Rebuild the fitted preview after LOD or map changes and preserve view settings. |
| High | Change fit inputs while texture layers or equip edits are pending. Retry with an ambiguous or malformed body or cancel batch review. | Preserve other drafts, allow clearing the map, identify the bad input by role and filename, warn about ambiguity and stop cancelled review before publishing. |
| Medium | Start a mixed-category bulk fit or wait for a long-running operation. | Identify the incompatible project row and categories. Limit unnecessary fit polling and remove a misleading fixed progress percentage. |
| High | Leave modified texture layers and cancel a discard. Compare with leaving an empty editor. | Confirm discarding actual work, preserve the editor on cancellation and avoid a redundant empty-session prompt. Mark original and edited states. |
| High | Export an edited image to its linked source, including a missing source or a Windows case variant. | Refuse to overwrite or recreate the linked input. Report required dimensions on link failure and retain layer history. |
| Medium | Inspect a dictionary with many entries or export a batch where a later YTD is invalid. | Virtualise long lists and make the selected entry clearer. Report per-file progress and source errors, handle cancellation and stage output before publication. |

### Bulk changes, outfits and artwork

| Severity | Reproduction and impact | Change |
| --- | --- | --- |
| High | Review a proposed merge, change the target to a similarly named file or let the review fail, then apply. Old choices could still appear actionable. | Validate the target row and path at approval, disable stale choices and identify which records survive. Preserve variation metadata and flag conflicts. |
| Medium | Open a long optimisation review, then try to preview or apply the last rows without a pointer. | Give the first row focus, scroll with Ctrl+Up and Ctrl+Down, use Space to preview or change a proposal and Ctrl+Enter to apply. Keep warnings separate from actions. |
| High | Preview makeup, switch head or dictionary entry, then return. The stack could be lost or shown on the wrong skin. | Pause the preview and bind it to the original head, dictionary and entry across navigation and managed saves. Reject ambiguous diffuse dictionaries. Explain the separate stack save in the README. |
| High | Save an outfit with a misleading extension or start another tattoo from a new PNG. | Require the outfit extension and reset stale artwork metadata on new input. Keep explicit project and artwork exports separate. |
| Medium | Navigate a long tattoo catalogue, adjust a design and hold the add key. | Keep the action footer available and virtualise the saved names. Use arrows for positioning, X for gender and Z for zone. Suppress repeated additions. |

### Saving, recovery, checking and publishing

| Severity | Reproduction and impact | Change |
| --- | --- | --- |
| High | Remove an open project's file externally, try to reopen it from Recent or attempt to save a conflicting copy. | Check open tabs and current paths again before acting, avoid duplicate documents and preserve the editable version after a failed save. |
| High | Open recovery with corrupt or missing versions and try to restore a row while navigating. | Keep a visible cursor, guard restoration keys and permit explicit recovery from a usable older version. Keep the original unchanged until a deliberate save. Undo can return to the saved state. |
| Medium | Press Undo without a pending edit, then inspect history after a settings change or filtered operation. | Avoid a needless reload, identify the affected setting and retain the original counts. Improve issue navigation back to the relevant row. |
| High | Exchange real Legacy YDD and YTD payloads but keep the names, or keep only the first 128 bytes of either file. The original build could accept swapped assets. | Check type against known Legacy versions 165 and 13, and block failed bounded payload decoding in project checks, builds and verification. Muting texture advice cannot silence a blocker. |
| High | Switch export scope after a filtered check or cleanup. A subset could be presented as a valid full pack or rows could be mapped incorrectly. | Separate full and subset results, respect the active build scope and carry the row mapping through cleanup. Check names, size limits and collisions before publication. |
| High | Choose a destination within an existing resource, including its stream folder, or try to replace a protected source. | Reject conflicting destinations before writing and protect managed inputs and linked paths. Keep existing outputs intact on failure. |
| High | Lock an existing report, try to replace it or run Verify again on invalid output. A partial report or stale success could mislead the next build. | Stage text and JSON reports, validate output extensions, retain the old report on a failed replace and clear stale verification success. |

## Validation evidence

### Build and regression checks

- Baseline and revised Windows debug builds completed with `cargo build --locked`. The later text editing pass uses unicode-segmentation 1.13.3 directly in GPUI and Studio. The version was already in Cargo.lock.
- Run `cargo test --locked --features ui-tests --no-fail-fast -- --test-threads=4`. The first full integration pass found four failures. Three tests dispatched project commands from the welcome screen and now create a project first. The fourth exposed reverse traversal losing focus at short heights. That was fixed in the setup screen. Subsequent runs passed 1,080 and then 1,081 tests with 93 ignored by default.
- The GPUI tests include keyboard input, modal priority, short-window focus, contrast tokens, category selection, import shortcuts, stale decisions, text editing, review paging, fit and comparison state. Geometry checks cover 220, 278 and 560 px libraries, 960 × 540 dialogs and 1,000 × 640 and 1,920 × 640 layouts with enlarged panes.
- Independent review revisited keyboard scope, hidden filters and comparison selection, fit and preview state, file protection and output checks. Follow-up changes included guarded modifiers, restoring comparison scope, fitting the displayed LOD and checking nested resource paths.
- The Python regression scripts compile and `git diff --check` passed.

The first pass ended with **1,081 tests with zero failures and 93 ignored by default**. Separately, 14 distinct opt-in tests passed across the implementation runs. These covered catalogue actions, tattoo export options, stale preview frames, missing-asset location, automatic import review, alternate shader editing, layer visibility, thumbnails, variation dictionaries, background selection, garment round trips, UV rendering, a rigged preview and the studio workflow.

Initial opt-in runs used too few textured garments for the four-thumbnail assertion and lacked the expected gender context and embedded skeleton for the studio workflow. The successful runs used four textured garments for thumbnails, two tops under the female freemode directory for bulk editing and a rigged head for the skeleton check. The studio test exercised saving, reopening, tagging, undo and redo, 28 mixed YTD, PNG, JPEG and DDS variations, texture tools, motion and link watching. The optional 100,000-row branch was excluded with `VCLOTH_SKIP_SCALE_FIXTURE=1`. The independent scale runs below used different fixtures.

### Windows desktop

Real Windows runs used an isolated desktop, temporary project files and separate profile directories. The tests sent keyboard and mouse input and checked rendered pixels, visible dialogs or saved bytes. They did not exercise assistive technology.

| Scenario | Result |
| --- | --- |
| Welcome → New project → Stable IDs → save → cancel folder import | Passed with keyboard input at 1,260 × 820 and 100% scale. |
| Compact studio with 12 garments, long names, two variations and 11 warnings | Inspected File and Import alignment, F6, Commands, Settings, Build pack, empty search and categories at 1,000 × 640. Expanded to 1,600 × 900, closed cleanly and confirmed identical project bytes. |
| Folded folders and Recent with distinct YDD models | Up and Down kept the highlighted row, filename and rendered model together. A separate 48-row fixture moved 10 rows per list page and 6 per grid page, reaching both endpoints. |
| Quick Look and the bundled native viewport | Model framing stayed centred through wide and portrait resizes. Checked zoom, pan, reset, wireframe, surface selection, hide, solo and restore. Separate YTD viewing and bundled camera and animation checks passed. |
| Texture menu and external files | Escape dismissed the menu. Variation switching, JPEG and DDS links, original versus edited pixels and both answers to the discard prompt passed. The YTD stayed byte-identical. |
| Diagnostics export | Verified version, counts, frame timing, scene information and omission of the fixture's private names. The project file did not change. |
| Locked save, invalid manifest and older recovery | A manual save with autosave off retained edits through a file lock and succeeded after release. An invalid setting did not trigger relinking or overwrite. Recovery passed a corrupt backup and missing assets, opened the third version and preserved the manifest until explicit save. |

Three desktop checks initially relied on obsolete pixel positions or fixed dimensions. The browser check now finds the folder header independently of the highlighted row. Quick Look measures the actual drawable region, margins, centre and fill. The linked-image test locates the control and uses the source dimensions. Recovery waits for the palette before typing. These were harness corrections. The revised checks passed.

### Asset integrity and scale

- Run `py -B scripts/test_usability_import.py target/debug/vclothtool.exe`. The script uses the bundled archive, a temporary directory and the app's MCP interface. It passed FBX-only input, a damaged ZIP header, a corrupt member, swapped assets, truncated YDD and YTD, a deleted managed texture and a successful build after restoration. It checked unsuccessful destinations were absent and original source and manifest bytes were preserved.
- Importing the bundled freemode archive produced 80 garment records, six warnings and no errors. Check, build and Verify succeeded. Project setup, linked files, loose and multi-ZIP import and pack-integrity scripts also passed during the implementation batches.
- A 50,000-row index, 1,000-model split ZIP and managed projects of 2,000 and 12,000 models with three textures each passed the relevant project paging, round-trip and integrity checks. These synthetic fixtures measure project handling. They do not represent 12,000 simultaneous rendered models.
- Terminating a staged import of 1,200 synthetic models left the destination unpublished and the sources intact. Retry succeeded. A forced process kill can leave temporary staging files. Normal cancellation has a separate cleanup path.

## Follow-up on the seven remaining findings

The retest used the same Windows workspace, separate desktop sessions and disposable copies of the supplied assets. No global display or accessibility settings were changed.

At the end of the second pass the locked Windows debug build passed. The UI-enabled Rust suite then passed **1,094 tests, zero failures and 94 ignored by default**. The opt-in simulated monitor changes, catalogue actions and full studio workflow also passed separately. The studio run again omitted its optional 100,000-row fixture. Independent review found additional issues with paused and maximum-opacity makeup commands, keyboard tilt direction, import clipboard handling, editor announcements and the timing of cleanup. The fixes were included in the final build.

The first accessibility pass added 24 passing Rust tests to the second-pass total. Its locked Windows debug build and UI-enabled suite passed **1,118 tests with zero failures and 94 ignored by default**. Isolated Windows runs covered new-project setup, Stable IDs, save and cancellation, navigating folded folders and Recent with distinct rendered models, the Studio workflow and simulated monitor changes. The Studio run skipped the optional 100,000-row fixture. No system-wide accessibility settings were changed.

**Latest accessibility pass, 29 December 2026** The locked Windows build passed. The UI-enabled Rust suite passed **1,128 tests with zero failures and 95 ignored by default**. All six isolated Windows scripts listed below passed on the rebuilt app, covering control navigation, composition, text ranges, Notes, notifications and mesh picking. The separate Windows content zoom, simulated monitor changes and Studio workflow tests passed. The Studio run omitted the optional 100,000-row fixture. A regression at 800 × 360 exposed a temporary loss of the active Notes field during resize. The revised test verifies focus after the resize frame, selection of the last empty line and a return to the first line. Native text automation also verified the caret at a soft wrap and after 80 line breaks. The tests used temporary profiles and isolated desktops. No system-wide settings changed.

To repeat the primary checks from the workspace root on Windows, run the following commands.

```powershell
cargo build --locked
cargo test --locked --features ui-tests --no-fail-fast -- --test-threads=4
py scripts/isolated_desktop.py scripts/test_windows_accessibility.py target/debug/vclothtool.exe
py scripts/isolated_desktop.py scripts/test_windows_ime.py target/debug/vclothtool.exe
py scripts/isolated_desktop.py scripts/test_windows_text.py target/debug/vclothtool.exe
py scripts/isolated_desktop.py scripts/test_windows_notes.py target/debug/vclothtool.exe
py scripts/isolated_desktop.py scripts/test_windows_reader.py target/debug/vclothtool.exe
py scripts/isolated_desktop.py scripts/test_windows_mesh.py target/debug/vclothtool.exe
py -B scripts/test_import_interruption.py target/debug/vclothtool.exe
py -B scripts/test_usability_import.py target/debug/vclothtool.exe --large
```

### 1. Windows screen readers · High · Partial

**Reproduce** by inspecting the window through Windows UI Automation, switching between garments, pressing F6 and Tab, then opening Commands and Settings. Originally the only exposed element was a window named vClothTool. The selection and active command were silent to an automation client.

**Implemented** a Windows provider in the vendored GPUI integration using the existing Windows crate. A readable text element, window ItemStatus, HelpText, property-change events and notifications expose the current keyboard context. The app supplies descriptions for setup, the garment and its texture, warning or blocking state, filters, focus regions, menus, commands, settings, review dialogs, progress, texture editing and mesh inspection. Only changed snapshots raise events. The provider does not access application state from a COM callback.

**Initial validation** with `scripts/test_windows_accessibility.py` covered 12 native states before control-level support was added. A separate UI Automation listener received both old and new garment names. The text child could be read after each transition, including the Draft autosave setting. The project stayed byte-identical.

**Further reproduction** Open a two-garment project, inspect Settings, mark a row, filter the list, then open a dialog and invoke a control held from the previous screen. A single status element could describe the window but offered no way to inspect or operate its buttons and fields.

**Further changes** GPUI records named controls and their clipped bounds while painting. Windows receives a per-window tree with text, buttons, checkboxes and edits. The provider reports state, focused control and screen coordinates, supports point queries and sends focus, structure, toggle, value and enabled-state changes. Invoke, Toggle, SetFocus and writable Value requests go back to real UI listeners. The provider checks the current control when queuing and delivering a request. It rejects expired references and disabled controls and excludes the content behind a modal dialog. Review also identified shifting makeup rows and per-frame timing labels as unstable targets. The revised labels identify the asset and retain a stable renderer name during playback.

**Native validation** The two-garment fixture exposed over 60 UIA descendants in the loaded workspace. In one startup run the project announcement arrived while Windows could still see only two elements. The provider now queues the announcement until the matching frame is painted. The test requires Search garments to be available when the first project status arrives. A separate Windows client located Settings by name and by screen position, inspected disabled Save, invoked Settings, verified modal isolation, and retried an expired checkbox during and after the dialog. It received selection, toggle and search-value events. It filtered garments and Commands, rejected multiline search input and verified keyboard focus and restoration. Project bytes were unchanged.

**Reading and editing text (High)** Open Commands and query TextPattern, then enter a word with a combining accent or joined emoji. Previously the field only exposed its entire value. In the first range implementation, moving one character could leave the caret inside an accented letter. A second reproduction in Project details showed Notes lacked ranges even after single-line search supported them.

**Changes** TextPattern and TextPattern2 now expose text, selection, caret, visible intervals, search, movement and bounding rectangles. The field supplies actual glyph positions and omits synthetic ellipses. Wrapped Notes use the painted rows. UI Automation and shared editors use the same Unicode segmentation library already in the lockfile. Selection requests include the field value they were made against. A change before delivery invalidates the request even if both offsets still fit. Inline drafts also block edits to the underlying search.

**Native checks** A Windows client queried text ranges, selected and replaced part of a value, moved through Unicode, checked clipped text at both ends, queried screen coordinates, received change events and retried a range from a closed editor. A separate IUIAutomation5 listener received nine expected notifications for Commands, Settings, texture quality, draft autosave and setup. TextPattern2 tracked typing, Home and suspension and restoration of the caret during F7 navigation. The listener requires the local MSVC toolchain and Windows SDK. Windows also navigated a combining accent and joined emoji as whole characters, selected a partial search match without losing the accent, and deleted the emoji with one Backspace. In Notes the client selected a second-line word, typed a replacement, cancelled and reopened the original value. ScrollIntoView moved between the ends of a 102-line draft while preserving the selection.

**Editing and review** With Project details open, enter a long note, resize the window, then use Home, End, Up, Down and Shift to select across wrapped lines. The editor now preserves the preferred column on vertical moves and Ctrl+Home or Ctrl+End jumps to the document boundaries. Resizing rechecks the focused row. An independent review identified old offsets being attached to a newer value, three hidden ASCII bytes having the same length as the ellipsis, and a scrolling request that returned success without revealing the requested text. The fixes carry the original value through dispatch, detect actual truncation and use the Notes scroll handle without changing the selection.

**Limit** Virtual lists expose painted rows. Some specialised editors expose only values or commands. The 3D canvas announces the current pick without listing every triangle. Wrapped Notes support ScrollIntoView without moving the selection. Clipped single-line fields follow the caret and cannot independently scroll to a hidden range. Actual Narrator, NVDA and braille output remain unverified. No conformance claim.

### 2. DPI and resizing · Medium · Fixed in tested configurations

**Reproduce** by moving a restored or maximized window between monitors with different scales, then opening Quick Look, fitting the asset and picking a mesh. Previously Quick Look sized the render from logical pixels alone. A maximized transition could confuse desktop work area with client area.

**Implemented** scale-aware preview sizing, client-size refresh and work-area limits for startup and restored windows. Pointer mapping stays in logical coordinates. GPU texture and pixel limits still apply.

**Evidence** from `simulated_monitor_dpi_changes` uses a real GPUI window, delivering WM_DPICHANGED at 100%, 125%, 150%, 200% and back to 100% in both restored and maximized modes. Physical client dimensions matched the logical viewport multiplied by its scale. Geometry tests covered a negative monitor origin, pointer alignment, renderer limits and a 940 × 472 layout. Native YDD and YTD Quick Look checks passed on a 100% desktop, including zoom, reset, fit and mesh selection.

**Further reproduction and changes** Enlarge Windows text, open a long File or context menu, then Tab through a short setup window. Previously labels could wrap and a selected setup step could disappear beyond the viewport. Studio reads Windows text size and high contrast, refreshes on system settings changes and enlarges menus to match the text. Setup scrolls to the focused choice. The first implementation forced a dark palette and capped text enlargement at 125%.

**Further changes** Studio reads the Windows background, text, highlight, highlight text and link colours, correcting unreadable combinations while preserving preview and brush colours. Content zoom scales controls as well as type when there is space. At a 225% text setting, the layout allows 112.5% text at 1,000 × 640 logical pixels, about 127% at 1,280 × 720, about 190% at 1,920 × 1,080 and 225% at 2,000 × 1,280. Resizing recalculates the available space. Pointer input, drops, IME positioning and UIA screen bounds include both content zoom and monitor scale.

**Further validation** Tests cover light, dark and low-contrast colour pairs, selection, pressed states and focus. GPUI checks include a 225% text request in compact windows, File menu and filter reachability, category focus and file drops. The opt-in native_content_zoom test queried and clicked a control across five combinations of window size, content zoom and simulated DPI. The separate simulated_monitor_dpi_changes test passed again.

**Limit** Small windows still cap enlargement to keep controls reachable. The system colour query ran with high contrast off. Physical monitor transitions and live changes to system-wide contrast and text settings remain unverified.

### 3. Pointer-independent editing · Medium · Extended

**Reproduce** by opening Paint YTD texture without a pointer, trying to place a stroke, moving between layers and editing a layer name. Try inspecting individual meshes in Quick Look. These operations previously depended heavily on direct manipulation.

**Implemented** a visible keyboard reticle, fine and coarse positioning, paint, restore, sample, colour entry, radius adjustment, layer selection, visibility, reordering, rename, comparison and apply or discard actions. Ctrl+arrows pan and Ctrl+Shift+arrows orbit. Quick Look supports keyboard mesh selection. The README lists the keys. Tag, group, layer and import search fields now use shared caret, selection and clipboard behaviour. Rename preselects the existing value and protects against changing the wrong layer. Keyboard review navigation includes read-only results.

**Evidence** from an isolated 1,000 × 640 Windows run showed nine Up presses moved the reticle nine logical pixels, Space painted the expected pixel and E followed by Space restored it. Quick Look Tab, H, A, zoom and fit passed. Source assets and the project remained unchanged. GPUI checks cover Wipe, undo, layer movement, text editing and invalid paste.

**Further reproduction and changes** Open a long inspector and try to reach an action without a wheel, then try to resize a panel without dragging. F7 now outlines the first visible action. Tab and Shift+Tab move among enabled controls in the active scope. Enter or Space activates the current control. Escape returns to the underlying keyboard context. F6 reaches all six inspector tabs. Alt+Page Up, Page Down, Home and End scroll the active panel. Search for `resize sidebar` in Commands to change either panel width. Tags and saved tattoo designs gained page controls for long lists. Texture variants identify the file and missing or reserved positions. Optimisation comparisons support keyboard divider adjustment.

**Text input · High** In Commands, send a composition-start message and press Enter to confirm a character. The original window ran the selected command and started project creation. Active custom editors now let Windows handle candidate keys, accept committed Unicode and clear an incomplete surrogate on cancellation. F7 takes precedence while exploring controls. Shared single-line inputs use shaped glyph positions for click and Shift-click, including when the beginning of a long value is truncated. Dragging extends the selection, including when the pointer is released outside the field. A double click selects the field contents. Windows receives the caret position for candidate placement.

**Native validation** The isolated Windows composition test confirmed Enter, Escape, two CJK characters, a supplementary character, cancellation, Backspace, ordinary typing and F7 restoration. The test located the command field through UIA, clicked at its left edge and verified the next digit appeared before the existing Unicode text. GPUI tests cover reverse traversal, held keys, modal isolation, direct edits, invalid replacements, panel resizing, inspector paging and click selection with long values.

**Mesh inspection and placement (Medium)** Open a garment or launch a YDD directly. Selecting a mesh did not let a keyboard user inspect a specific point on its surface. Press M to start targeting. Arrows move one logical pixel, Shift+arrows move 16 and Home centres the target. Enter or Space announces the layer, triangle and UV coordinates when the target hits. Escape leaves targeting. In the tattoo editor, arrows move the design, Ctrl+arrows change its dimensions and Q or E rotates it. Shift gives finer movement and rotation. Ctrl+Shift+arrows orbit the 3D camera and plus or minus adjusts zoom.

**Native checks** The Windows composition test also dragged across text and replaced the selection. The bundled jacket returned triangle 166 in Studio and triangle 201 in standalone Quick Look, each with UV coordinates. Escape left both previews usable. In a separate tattoo run, Q and E rotated from 0 to 345 degrees and back, Right moved the position from 0.500 to 0.510 and zoom changed from 100% to 120%. The original project, YDD and YTD remained byte-identical.

**Limit** Composition was tested with Windows messages. Actual IME candidate placement, complex bidirectional shaping and every freehand gesture remain unverified.

### 4. Unsaved makeup · Medium · Fixed

**Reproduce** by creating a preview layer, saving the clothing project and closing its tab. The project save did not include the editable stack, so closing could lose the work.

**Implemented** separate unsaved-state tracking, save and cancellation prompts when replacing a stack, closing a tab, exiting or restarting for an update, and retention through project reload and restore. Paused layers remain attached to their original head, skin and entry. Commands respect the current target, visibility and opacity limits. The existing portable .vmakeup format remains independent of clothing saves and builds.

**Evidence** from the native makeup workflow covers cancelling close, cancelling Save As, preserving preview pixels, saving on close, verifying pixels and layer names, reopening offline and preserving clothing project bytes. A separate run exercised PNG and YTD import, opacity, visibility, ordering, deletion and exports. Tab, save-failure and reload tests cover changes outside the visible preview.

### 5. Oversized or unfamiliar assets · Medium · Fixed within documented limits

**Reproduce** by checking and building a known Legacy resource larger than the 256 MiB decoded preview limit. Verify the result, repeat with truncated input, then try an unknown RSC7 version. Project checks and Verify previously disagreed about oversized inputs.

**Implemented** cancellable streaming validation against declared page lengths, with a 512 MiB expansion ceiling. The 256 MiB preview limit is unchanged. Skipped content checks and unrecognised versions now produce specific warnings. Invalid known streams block output.

**Evidence** from the large asset test covers a synthetic stream declaring 256 MiB plus 512 bytes. A valid stream built with a warning and verified. Truncation blocked a new build and invalidated damaged output. Changing a bundled dictionary version to 999 produced one named compatibility warning in each check.

**Limit** Stream length alone cannot certify geometry, materials or target-game compatibility. Unknown layouts are not automatically treated as valid Legacy assets.

### 6. Interrupted import · Medium · Fixed on verified retry

**Reproduce** by terminating the process during extraction or managed copy, then retrying the same destination. Temporary data could previously survive the successful retry.

**Implemented** per-import private staging and locked profile receipts. A retry checks the destination, lease, directory identity and contents before removing verified duplicate or partial files. Cleanup refuses active, unrelated, linked, changed and unrecognised trees. The managed destination is published before old managed files are reclaimed. No general temporary-folder sweep runs.

**Evidence** from `scripts/test_import_interruption.py` covers forced termination with 1,200 assets for both folder and ZIP imports. Separate probes covered termination during ZIP extraction, a modified orphan YDD and a lookalike folder. Retry completed, matching staging was reclaimed and other data survived. Loose and multi-ZIP import and merge regressions passed.

**Limit** A matching retry and writable profile are required. Older untracked folders, changed files and unverified stages are intentionally retained. A large abandoned tree adds one comparison pass and temporary file metadata and directory handles during recovery.

### 7. Exact filename search · Low · Fixed

**Reproduce** with a female garment whose file is named male prop (1).ydd. A normal multiword query can interpret male and prop as filters.

**Implemented** case-insensitive, quoted filename matching in library and import review. Enter `female "male prop (1).ydd"` to combine a filter with a literal filename. Unquoted filters keep their existing meaning. Exact matches compare the leaf filename including its extension. The search hint explains the syntax.

**Evidence** covers Windows paths, alternate models, YTD entries, physics files, filter words, punctuation, accented characters, internal spaces, negative matches and pasting a quoted filename into import review without changing the selection.

### Coverage boundaries

The scope included startup, recent projects, setup choices, menus, tabs, shortcuts, context menus, library list, grid and catalogue, preview surfaces, inspector tabs, garment identity and behaviour, layers, outfit and artwork tools, project settings, import and conflict reviews, recovery, comparison, checks, build targets and exports. Inspection covered empty and busy states, validation text, disabled actions, focus, hover and cancellation. Desktop evidence above applies only to the named scenarios. Other branches were examined through code and automated tests.

No live FiveM server, CodeWalker, physical multi-monitor rig or user study was used. Real third-party Durty and grzy projects, all migration and shop variants, unusual custom bodies, every alternate platform, public updates and release packaging were not exercised end to end. These require separate compatibility and participant testing before making broader claims.
