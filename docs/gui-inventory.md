# GUI inventory: what a Rust client has to match

Taken from the legacy Electron client (`app/document`, `app/html`, `app/menu.js`). The conclusion
up front: **the look is the easy part. The work is behaviour**: the tools, keyboard handling, undo
and collaboration logic that make Moebius feel like Moebius. Users will forgive a slightly different
look as long as the tools behave exactly the same, so that is where the effort and the tests go.

## Size of the thing

| Area | Legacy code | Notes |
| --- | --- | --- |
| Drawing tools (`document/tools`) | ~2,500 lines | brush (6 modes), line, rectangle and ellipse (outline and filled), fill, select, shifter, sample, cursor/text, TDF font tool, clipboard, overlay |
| Document controller (`doc.js`) | ~1,830 lines, 154 methods | undo/redo, layers, animation frames, the collaboration client, canvas operations |
| Input (`input/`) | ~530 lines | mouse (with half-block y), keyboard (27 events), F-keys, numpad mappings |
| UI panels (`ui/`) | ~2,400 lines | layers, animation, chat, font/TDF panel, canvas, toolbar |
| Menus (`menu.js`) | ~750 lines | 167 items, 108 accelerators |
| Windows/modals | 16 screens | see below |

The pure editing maths (what each tool does to the cells) is the part to port first and test
hardest. Everything else is presentation around it.

## Widgets per screen (the easy part)

All screens use very ordinary controls. Totals: 5 dropdowns, 12 checkboxes, 3 number fields, 1 text
area, a handful of text fields, buttons, sliders, and canvases we draw ourselves.

| Screen | Controls | egui equivalent | Risk |
| --- | --- | --- | --- |
| Main window (`document`) | 3 selects, 13 buttons, 8 inputs, 21 canvases | panels, combo boxes, buttons, custom painting | low |
| Preferences | 12 checkboxes, 1 select, 2 numbers, 2 text fields | form window | low |
| SAUCE editor | text area, 3 inputs | form window | low (multi-line text edit behaviour) |
| Canvas resize | 2 inputs, 2 buttons | small modal | low |
| New connection / connecting | select, text field, buttons | modal / window | low |
| File picker | number, text, canvas (thumbnails) | custom list plus native dialog (`rfd`) | medium |
| Splash screen | text, 5 buttons, ANSI art canvas | window with our renderer | low |
| Attribute picker, numpad mappings, cheat sheet, control characters, F-key prefs | canvases and buttons | custom painting | low-medium |
| Changelog, acknowledgements, rendering | ANSI art / text | our renderer | low |

Cosmetic differences to accept: text rasterisation, form-control styling, in-app instead of OS
windows for dialogs, in-window menu bar unless native menus are added (`muda`), no Touch Bar.

## Behaviour to reproduce (the hard part)

### Tools

* **Freehand brush, six modes:** half-block (sub-cell vertical precision with `half_y`), custom block
  (F-key character), shading block, replace colour, blink, colorize (with separate fg/bg switches).
  Left button uses the foreground and the other the background, Shift erases, holding Tab draws a
  straight line from the previous point, and each stroke is one undo step ("chunked undo").
  Line interpolation between mouse samples is part of the behaviour (`brushes.js`, 17 functions).
* **Line, rectangle (outline/filled), ellipse (outline/filled):** each with its own rasterisation.
  The ellipse code alone is ~450 lines, and the output has to match pixel for pixel.
* **Fill, sample, select (with move/operation, flip, rotate), shifter, clipboard (cut/copy/paste,
  paste as selection), text cursor and TDF font tool, column/row insert/delete, scroll canvas.**
* **Keyboard:** 27 key events (cursor movement, insert/delete line, F-keys and F-key sets, toggling
  colours, start/end of row, page up/down), plus numpad mappings and user-defined F-keys.
* **Undo/redo:** snapshot-per-chunk, interacts with the collaboration client.
* **Collaboration client:** the other half of `docs/server-protocol.md`: joining, relaying our own
  edits, applying remote ones, remote cursors and selections, chat, status, animation frames.
* **Layers and animation frames:** panels, drag ordering, blend modes, frame operations.

### Why this is testable

The tools compute cell changes from a sequence of mouse/keyboard events. That is exactly the shape
the earlier ports had: run the legacy code on generated inputs, record the resulting cell grids, and
make Rust match. For the tools, the legacy modules need their `doc`, `ui`, `mouse` and `palette`
dependencies stubbed (they are plain `require`s), after which a node script can replay event
sequences (stroke from A to B in each brush mode, shapes with every modifier, fills on awkward
boundaries) and record the document afterwards. That gives byte-for-byte confidence without anyone
having to click through the UI.

## Proposed approach

1. **`editor` crate, no UI, no dependencies.** The tools, selection, clipboard, undo, keyboard
   command handling and the collaboration client state machine, operating on `Document` and driven
   by plain events. Oracle-tested against the JS exactly like the other crates. This is where the
   "functions exactly the same" promise is kept.
2. **Thin UI on top** (egui, in `gui/`, outside the dependency-free workspace). It translates
   pointer and key events into editor events and paints the result. Because the logic is separate,
   the UI toolkit stays replaceable.
3. **Order of work:** half-block brush and undo (the most used tool) -> other brush modes -> line,
   rectangle, ellipse, fill -> selection, clipboard, text/TDF -> keyboard and F-keys -> layers and
   animation -> collaboration client -> dialogs and menus.
4. **Ship a usable viewer-editor early,** then widen tool coverage. Each tool lands only when its
   oracle tests pass.

## Risks

* **Mouse model:** the JS emits `x`, `y` and `half_y` per event and relies on browser event timing
  between samples. The Rust UI has to produce equivalent samples, or fast strokes will leave
  different gaps. Worth a dedicated test.
* **Text input:** the canvas typing path is our own code, but chat and dialog text fields use egui's
  editing, with weaker IME and compose-key support than the web view.
* **Hidden behaviour in `doc.js`:** 154 methods, some of which carry rules that are not written down
  anywhere else. Reading it carefully before porting each tool is part of the job.
* **Size:** the mock-up's release build was 21 MB with eframe's defaults; a lighter backend choice
  should reduce this and is worth testing before committing to the toolkit.
