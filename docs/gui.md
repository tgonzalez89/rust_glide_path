# Glide Path — The Window and Its Art

How the graphical front end (`glide-path-app`, the default with the `bevy` feature) is built,
how hand-drawn art plugs in, and what to do when the rules grow. For the rest of the program see
[architecture.md](architecture.md).

---

## 1. Principles

1. **A scene between the view and Bevy.** Plain Rust (no Bevy types) turns a `CockpitView`
   and the acting seat's choices into elements on boards. Each element has:
   - an art key (`Station(Gear)`, `Die(Captain, 4)`)
   - its text
   - a look (idle, playable, selected, disabled)
   - the anchor it sits on
   - what clicking it does
   - a hover hint

   Bevy only draws the elements and sends clicks back, and the scene is tested without a
   window.
2. **Every action is always reachable.** Most choices are clicks on the boards. Steps with no
   spot (Ready, Focus, abilities, passing, confirming a reroll) are buttons. The full choice
   list, built from the `ActionTree`, stays as a folded fallback, so a new module or ability
   is playable before it has a drawing.
3. **Drawn in code by default, hand-drawn where art exists.** Every art key has a code-drawn
   look built at runtime from the data, so every route, profile, module and ability works
   with no image files. A skin replaces any part, from one token to a whole board, without
   code changes. There is no offline art generator.
4. **Layout through anchors.** A board is a *plate* (its static background), *anchors* (named
   spots where live things go) and *pieces* (what moves or changes). The code layout computes
   anchors from the data; a hand-drawn plate brings its own.
5. **Rules → art links are checked.** Art keys are a Rust enum built from the rule enums
   (`StationKind`, `AbilityId`, `ModuleTag`, `FaultId`, `Weather`, seats). The code-drawn
   looks and colours are exhaustive `match`es, so a new variant does not compile until it has
   a drawing. Skins use the same keys and are checked by tests.
6. **Hot-seat aware.** Only the acting seat's dice are shown. A hand-over curtain comes
   between seats, and the game pauses meanwhile.

---

## 2. Code map

All under `crates/glide-path-app/src/`.

| File | What |
|---|---|
| `flight.rs` | Play logic shared with the terminal: who acts, hot-seat hand-overs, narration, building an action step by step. |
| `menu.rs` | The menus (shared), including the scenario card data (`Settings::briefing`). |
| `ui/art.rs` | `Board`, `ArtKey`, `Anchor`, `module_name`. `ArtKey::all()` (tests) lists every key. |
| `ui/layout.rs` | `Rect`, `BoardLayout`, the `Layout` trait, `CodeLayout` (anchors from the data), `Row` for the modules board. |
| `ui/scene/` | `build(Input, &impl Layout) -> Scene`. `boards.rs` (route, descent, panel, hand, instruments), `modules.rs` (module widgets, badges, ability cards), `hints.rs` (hover texts and the guide line), `debrief.rs` (the win or loss card), `tests.rs`. |
| `ui/motion.rs` | What moved between two scenes, for the animations. |
| `ui/skin.rs` | `Skin` (`skin.ron`), loading and checks, `SkinLayout`, `assets_root`. |
| `ui/asset_paths.rs` | Conventional paths, labels, and portable ID filename encoding. |
| `ui/bevy_ui/` | `state.rs` (phases, overlays, `UiAction`), `screens.rs` (rebuilds the screen, the menus, the scenario card), `play.rs` (game screen, side column, debrief), `draw.rs` (code-drawn looks, skin images, F3 overlay), `animate.rs` (motions, UI scaling), `systems.rs` (input, hover, hints, keys), `widgets.rs`. |
| `ui/bevy_ui/editor.rs`, `ui/skin/editor.rs` | Isolated skin-editor window, authored-document edits, undo/redo, validation and conflict-checked saving. |

How a frame is made: when the game or the menu changes, `rebuild_screen` builds the scene and
diffs it with the last one the same pilot saw (`motion::changes`). It then respawns the screen.
Each element becomes an absolutely placed node at its anchor, with an image if the skin has
one. The status line, the hint line and the hover colours update every frame without a
rebuild.

---

## 3. Screen and controls

- `UiScale` fits the actual scene dimensions to the window, including larger custom boards;
  the minimum window is 640×400.
- **Menus:** the setup screens show a card for the selected scenario: a stripe and badge in
  the tier's colour, the route and descent with their lengths, a chip per module, and the
  number of abilities.
- **Game screen:** the approach and descent tracks slide behind the left and right
  openings in the main-board header. Approach and altitude artwork, generated tracks and
  scenario headers resolve independently. The header
  is attached above the runway and slides with the approach track. The openings show the
  current spaces; the exposed lengths above and below the board fit both tracks throughout
  their movement. The default skin combines the common controls and instruments on the main
  board; the hand, readouts and module-specific slots remain beside it. Without that artwork,
  the panel and instruments use the separate code-drawn layout.
  On the right:
  - the guide line, which shows the hint of whatever is under the pointer
  - the buttons, "Back a step", and "All choices (n)"
  - the modules board
  - the latest narration
- **After the game:** a win or loss card (outcome, reasons, round, altitude, distance from
  the runway, tilt, speed against brakes, fuel) and the after-game menu.
- **Keys:** 1–9 pick from the list, Backspace goes back a step, Enter makes the only choice,
  Esc opens the game menu, F2 switches to the text cockpit, F3 outlines every anchor.

---

## 4. Boards

| Board | Code layout | Notes |
|---|---|---|
| Track frame | 485.6×80, below the track previews | Its left and right openings indicate the current route and descent spaces. |
| Main | 485.6×680 in the default skin | Common die spaces, live switches, axis indicator, aerodynamic and brake markers, and held tokens. Tracks slide behind its openings. |
| Module artwork | Fuel left, Trainee below, Wind and Faults right, Icy over the brakes | Interactive spaces and markers follow the rules state; nonstandard tracks or missing artwork fall back to the code-drawn module widgets and slots. Fault blockers prohibit placement until cleared. |
| Route | A column of 124×72 spaces, the runway and scenario header on top | Illustrated tracks retain printed setup symbols; live traffic planes are overlaid. Generated tracks show traffic dice, heading limits and event badges from the rules. |
| Descent | A column of 124×72 steps, the ground on top | Illustrated profiles retain their printed player and weather symbols; live retry tokens are overlaid. Generated profiles show all details. |
| Panel | Stations in rows wrapping at 420 px; more than six slots take two rows | 46 px slots, lights under ordered stations, blockers, placed dice. |
| Instruments | 424×156 | Tilt dial with a turning horizon bar, speed scale 2–12 coloured by drag zone, focus and retry token spots, readouts. |
| Hand | A row of dice | Click to choose, or to mark for a reroll. |
| Modules | 464 px wide, rows stacked | Code-drawn fallback widgets, scenario and weather badges, then ability cards. Working Together shows the offered die on its card. Trainee pieces use numbered token art both in the row and when placed; revealed faults use their matching face art. |

What a skin might draw, and what it varies with:

| Element | Varies with |
|---|---|
| Dice | seat × value 1–6 |
| Panel | `StationKind`; per slot: seat, values, occupant, light, blocker |
| Route and descent tiles | route and profile data (the code stacks the tiles) |
| Instruments | tilt, drag thresholds, speed, tokens |
| Tokens | focus, retry, traffic, blocker, faults F1–F6, trainee 1–6 |
| Module widgets and badges | `ModuleTag` |
| Ability cards | `AbilityId` and state (always on, ready, armed, used) |
| Weather badges | `Weather` |

---

## 5. Skins

External skins configure board openings and sliding-track geometry alongside main and
module board geometry.

### 5.1 Format

A minimal token-only skin, alongside the optional default skin:

```text
assets/
  default/                  (optional, separately distributed)
  my-skin/
    skin.ron
    pieces/tokens/focus.png
```

`my-skin/skin.ron`:

```ron
Skin(version: 5)
```

Select `my-skin` in Options. Its Focus image overrides the default; other images fall back
independently to default and then code-drawn graphics. Without a default skin, they are drawn
in code. The PNG need not have an entry in `skin.ron`.

- Version 5 uses the paths below, with no manifest entry for each image. A skin containing
  an illustrated main or module board must also provide that board's geometry in `plates`.
  A token-only skin needs no plate entries. Unknown fields, missing versions and unsupported
  versions are reported.
- `glide-path --skin-version` prints the supported version. It is independent of the app,
  rules, save and network versions. Only the exact version is accepted; a breaking change to
  the tree, naming, geometry or rendering contract increments it. Skin authors will need to
  migrate their metadata to the new contract when it changes. To migrate version 1, remove
  `art` and move images to the standard paths; to migrate version 2, add the required
  geometry for each illustrated board; to migrate version 3, add `ApproachWindow` and
  `DescentWindow` to Main and add track geometry for illustrated tracks. To migrate version 4,
  rename ID-based PNGs from their hex-encoded filenames to their exact current rules IDs
  (including the renamed route and scenario IDs), then set `version: 5`. The
  [transcription reference](../crates/glide-path-rules/tests/fixtures/approach-tracks.txt)
  maps each old sheet-and-column identifier to its new airport ID.
  Existing saves retain their old IDs, so renamed artwork may fall back to generated graphics
  unless the skin also supplies images under those old IDs.
- **ID-based images:** `tracks/approach/<id>.png`, `tracks/altitude/<id>.png` and
  `scenarios/<id>.png` each use the respective route, profile or scenario rules ID, not its
  RON filename. Use the exact ID followed by `.png`, for example
  `tracks/approach/YUL.png`, `tracks/approach/DUS-1.png`, or
  `tracks/altitude/Calm.png`. IDs must be 1–100 UTF-8 bytes and be portable filenames:
  no control characters, `/`, `\`, `:`, `*`, `?`, `"`, `<`, `>`, or `|`, trailing
  spaces or periods, or Windows reserved device names. Case-colliding names in the same
  directory are rejected; IDs differing only in case cannot be represented portably.
  Invalid filenames are reported.
- Route, profile and scenario images resolve independently by ID; their printed contents
  are the skin author's responsibility. Track row counts must match the live rules.
  Retry tokens reflect live state.
- **Plates:** see the geometry contract below. The optional generated route, descent and
  track-frame plates retain the code dimensions and anchors.
- A valid main image and geometry opt into the combined board. Without them the separate
  panel and instruments remain available. Missing or unsupported module boards retain their
  code-drawn slots and widgets.
- **Fallback is per element.** A hand-drawn plate with code-drawn dice works, and so do
  code-drawn tracks with hand-drawn traffic. Art can arrive one piece at a time.
- Images are PNG. Draw at twice the board size for sharpness. Keep SVG or other sources next
  to them if you like; only PNGs are loaded.

#### Token appearance

The optional `token_scales` field in `skin.ron` adjusts a token's visual size everywhere
it appears, including dedicated reserves, occupied die spaces and editor previews:

```ron
token_scales: [(Trainee, 1.5454545), (FuelLeak, 1.25)],
```

Each factor multiplies both dimensions of the destination rectangle, keeping its centre
fixed. It does not resize or move the underlying logical space. Board Game scale still
applies normally. A 55 x 55 base space and a factor of `85 / 55` give an 85 x 85 token
before board scaling. Dedicated token spaces use the same multiplier as die spaces.
Existing rectangle sizes are not automatically changed.

Supported types are `Trainee`, `FuelLeak`, `Focus`, `Retry`, `Traffic`, `Penguin`, `Fault`,
`Blocker`, `BlueDrag`, `OrangeDrag`, `Brake` and `Fuel`.
All six trainee faces share one factor; alarm fronts and backs also share one.
Missing factors default to 1. Factors must be finite and positive, and each type may be
listed only once. Invalid scale metadata is reported and ignored without discarding the
skin's other assets. A selected skin overrides only its listed factors, independently
of artwork fallback; explicit `1` resets a factor inherited from the default skin.
Enlarged or rotated token artwork is included in gameplay's fitted bounds.

#### Board geometry

The separately distributed `default/skin.ron` and the synthetic
[test fixture](../crates/glide-path-app/tests/fixtures/board-geometry.ron) show complete
definitions. Each `plates` entry has `board`, `width`, `height`, `scale`, and `anchors`:
`width` and `height` define a reference canvas, and `scale` (default 1) converts all its
coordinates to display pixels. The image is stretched to that canvas: use the same aspect
ratio, but any resolution, such as twice the reference size. Each rectangle is
`(x, y, width, height)` from the canvas's top-left. Slot rectangles control both the clickable
space and the placed piece, including its size. Dimensions, scales and rectangles must be
finite, with positive dimensions and scales. Coordinates may be negative and rectangles
may extend outside the canvas. Entries and anchors must be
unique. F3 outlines the resulting anchors.

An anchor looks like `(Slot((station: Attitude, index: 0)), (112, 126, 60, 60))`.
The required entries are:

| Board | Required geometry |
|---|---|
| `Main` | `ApproachWindow` and `DescentWindow`; `Slot` for all base panel spaces; `SlotLight` and both `SlotSwitch(..., false/true)` for each Gear, Flaps and Brakes space; `Axis`; `IcyOrigin`; `LowDrag`, `HighDrag`, and `Brakes` tracks; `Focus` and `Retry` supplies. The top-left of `IcyOrigin` positions the Icy board; its width and height are only required to be positive. |
| `Fuel` | `Slot((station: Fuel, index: 0))` and `Fuel` track. |
| `Trainee` | Two `Training` slots, indices 0–1, and `ModuleCell(Trainee, n)` for n 0–5. |
| `Icy` | Eight `IcyRung` slots, indices 0–7, and `Icy` track. The board is placed at `IcyOrigin` and may extend beyond Main. |
| `Faults` | `ModuleCell(SystemFaults, n)` for n 0–5 and six `fault_slots` rectangles, ordered top to bottom. Revealed faults use the corresponding slot rectangle. |
| `Wind` | `WindPlane`. |

Main may also contain `(ModuleOrigin(Fuel), (x, y, 1, 1))` anchors, likewise for
`Trainee`, `Faults` and `Wind`. The top-left is in Main's reference coordinates;
width/height are positive placeholders, not module sizes. Omit an origin to retain the
legacy automatic position (fuel left, intern below, wind/alarms right). Only active modules
are rendered or included in the cockpit's fitted bounds. Icy retains its existing `IcyOrigin`.
Each module's own `scale` scales its image **and** elements, independently of Main's scale.

`tracks` is a list of `(name, [rectangles...])`: `LowDrag` and `HighDrag` each have 11
positions in speed order 2–12; `Brakes` has seven in rating order 0–6; `Fuel` has 22
in level order 20 down to -1 (X); `Icy` has five in completed-rung order 0–4. Values
outside these ranges are clamped. Each rectangle specifies the marker's position and size.
Optional `track_rotations` entries use the same track names and one clockwise angle in degrees
per position, for example `(Brakes, [0, 0, -20, -40, -60, -80, -100])`. Omitted tracks
default to zero rotation.
`supplies` is a list such as `(Focus, (area: (26, 726, 145, 96), size: 36, columns: 6,
fill: 0.9))`. The grid fits the current number of tokens inside `area`, caps each grid cell
at `size`, uses at most `columns` columns, and sizes the token to `fill` (0–1] of the cell.
The same fields are required for `Retry`. Optional `positions: [(x, y, w, h), ...]` places
tokens in those exact rectangles in order; if there are more tokens than positions, the grid
is used instead.

Optional `pivots` entries are `(Axis, (x, y))` on Main and `(WindPlane, (x, y))` or
`(Board, (x, y))` on Wind. The point is relative to that anchor's top-left; the default is
its centre. The pivot stays fixed during rotation and animation.

Main also accepts `axis_step: Some(25)` (degrees per tilt position). Omission defaults
to 25 degrees, including for older skins. The Axis editor's Step deg property saves this
value; it drives both preview steps and gameplay rotation, independently of the rules'
spin limit. Values must be finite and in (0, 360]. This changes presentation only, not rules.
WindPlane's step is not skin-configurable: it is 360 divided by the rules' standard wind
ring length (20 spaces), hence 18 degrees.

The main opening rectangles must not overlap. Their scaled width and height must each be
between 0.01 and 1,000,000 display pixels. The generated frame uses its own openings.
Nonstandard fuel, wind or icy rules, or a current view whose spaces cannot be represented,
use the next compatible board layer or generated controls. The interface scales to fit the
current board arrangement, including large custom boards.

#### Sliding-track geometry

Define `track_layouts` in the same file. Each entry describes a vertical strip in a
resolution-independent reference canvas. One entry per `kind` is shared; an entry with
`id: Some("exact rules ID")` overrides it for that image. For example:

```ron
track_layouts: [
    (kind: Approach, width: 173, top: 5, pitch: 96, bottom: 10,
     space: (0, 0, 173, 90.94737), traffic: Some((6, 22.74, 67, 55.58)),
     token_size: Some(16.7)),
    (kind: Altitude, width: 173, top: 40, pitch: 96, bottom: 8,
     space: (0, 0, 173, 90.94737), retry: Some((123, 24, 28, 28))),
]
```

`width`, `top`, `pitch` and `bottom` describe the strip: its height is
`top + row_count * pitch + bottom`. `space` is the current-space rectangle within each
pitch, while `traffic` is the region for traffic tokens and `retry` is the retry-token
rectangle; all are `(x, y, width, height)` relative to a row. `token_size` caps the
traffic-token cell. Rows run from runway or ground at the top to the first space at the
bottom. Width and pitch must be 0.01–100,000; space dimensions must be at least 0.01.
The space rectangle must fit its row, and traffic and retry rectangles must fit inside the
space. Images must have 2–512 rows matching the configured
pitch and margins. Images can use any resolution with the same proportions.

Each track's `space` is fitted exactly to its opening, scaling horizontally and vertically
independently; all its artwork and overlays use that same transform. Each strip is clipped
to the opening's horizontal bounds. A scenario header uses its image's aspect ratio, fits
the approach strip's width and is placed immediately above it.

For an optional additional check, an altitude entry may provide
`printed_steps: Some([...])`, with one `(altitude: 6000, first: Captain, retry: true,
weather: [])`-style record per row in rules order (highest first). If provided, altitude,
first player and weather are compared to the live profile; live retry state controls the
token overlay. This metadata is not required for default or custom profiles. A mismatch
uses the next compatible layer or generated track and is reported. Missing, invalid or
incompatible geometry never borrows geometry from another skin's image.

### 5.2 Standard image paths

Paths are relative to each skin. All images are optional PNGs. For fixed names, live labels
are hidden on boards, dice, cards, markers and tokens listed first; labels remain visible on
the optional generated-widget replacements listed last. Generated route tiles and the runway
are always drawn by code.

| Category | Paths |
|---|---|
| Boards | `boards/{main,panel,route,descent,hand,instruments,modules,fuel,trainee,icy,fault,wind,track_frame}.png` |
| Cards | `cards/{anticipation,adaptation,mastery,synchronisation,working_together,control}.png` |
| Dice | `pieces/dice/{cpt,fo}_1.png` through `_6.png`; `pieces/dice/traffic_1.png` through `traffic_6.png` (result value) |
| Tokens | `pieces/tokens/{plane,traffic,penguin,retry,focus,blocker,fuel_leak}.png`; `pieces/tokens/trainee_1.png` through `_6.png` |
| Faults | `pieces/fault/{back,focus,brakes,gear,flaps,cpt_comms,fo_comms}.png` |
| Markers | `pieces/markers/{fuel,brake,drag_low,drag_high,switch}.png` |
| Indicators | `pieces/indicators/{attitude,wind}.png` |
| ID-based art | `tracks/approach/<id>.png`, `tracks/altitude/<id>.png`, `scenarios/<id>.png` (exact IDs as above) |
| Generated-widget replacements (labels shown) | `boards/station_<station>.png`, `boards/module_<module>.png`; `pieces/tokens/{slot,main_slot}_<cpt\|fo\|either>.png`, `heading.png`, `route_event_<event>.png`, `weather_<weather>.png`, `first_<cpt\|fo>.png`, `badge_<module>.png`; `pieces/dice/traffic.png`; `pieces/markers/{light,main_light,rung}_<on\|off>.png`, `speed_<zone>.png`, `fuel_cell.png`, `wind_cell.png`; `pieces/indicators/{tilt_dial,needle}.png` |

For these generated-widget names, `<station>`, `<module>`, `<event>`, `<weather>` and
`<zone>` are the lowercased Rust variant names (e.g. `IcyRung` becomes `icyrung` and
`LowVisibility` becomes `lowvisibility`). The exact mapping is
defined in `ui/asset_paths.rs`. Text-only elements and invisible route spaces have no images.

### 5.3 Loading

- The assets root is `--assets-dir`, else `assets` next to the
  executable. Relative paths use the working directory. An inaccessible explicitly configured
  root is reported in the menu and log; the game uses code-drawn graphics rather than another
  assets root. An absent implicit root quietly uses code-drawn graphics.
- Each immediate subdirectory with a compatible `skin.ron` is offered in **Options → Skin**,
  together with **None**. The first run selects `default` if available, otherwise None. The
  selection is stored in the user's local application configuration directory as
  `preferences.ron`, independently of saved games and network state. Changing the option
  applies it immediately; restart after editing skin files.
- Images are resolved individually from the selected skin, then `default`, then code-drawn
  graphics. None bypasses both skins. A board image and any plate metadata come from the same
  skin, not from different layers. Missing optional images are normal and are not logged.
- Unsupported or malformed manifests, invalid per-image metadata, read failures and image
  decode failures are reported in the menu and log. Invalid individual assets fall back
  without discarding unrelated assets. If the saved skin is unavailable, the application
  reports it and uses default or code-drawn graphics without overwriting the saved choice.
  Preference read and write errors are also reported. The font is always built in (Atkinson
  Hyperlegible Next, OFL).
- A board or track that cannot represent the current view reports its skin and image in
  the game and log, then tries the next layer. Repeated warnings are recorded once per game.

### 5.4 The default skin

The separately distributed default skin uses the prepared blue Captain and orange First
Officer dice, traffic planes, main board, 55 approach tracks and their scenario headers, axis
indicator, markers, switches and common tokens. The original boards retain their printed marker
dots; movable markers and lights come from game state. Die-space labels
are rendered from the current rules, including where artwork and rules differ. Printed initial
traffic symbols remain on the approach artwork and do not change; the larger traffic pieces
show live state. Penguin routes use penguin pieces, with a code-drawn fallback. Generated headers abbreviate
module names and have a hover hint with full names. Generated route segments use a plain
background; the generated runway has simple centre markings. The instruments plate and the
track frame are code-drawn when the main board is unavailable. Marker positions outside the printed gauge are
clamped to its ends; the readouts retain the actual values.

Altitude-track artwork is connected with live retry-token overlays.
The default skin's `asset-inventory.csv` records the source sheet, crop bounds, output path
(relative to the skin folder), and intended use of each image. Original sheets and uncropped
strips are not distributed with the skin; in the development workspace the strips' paths
start with `../../new-assets/`. Bounds
are source pixels `(x0, y0, x1, y1)`, with the right and bottom edges excluded; transparent
padding is retained. The approach strips retain their full sheet height.

---

## 6. Checks and tools

- `cargo test -p glide-path-app`:
  - **Skin validity:** synthetic fixtures exercise discovery, validation and fallbacks without
    requiring the separately distributed artwork.
  - **Anchor completeness:** layouts cover every scenario, for both seats, and
    names any missing anchor.
  - **Catalogue:** every art key a scene uses is in `ArtKey::all()`.
  - **Choice coverage:** every bundled scenario is played for 60 turns, and every choice must
    have a click on a board or a planned button (never only the list). Every reroll must be
    confirmable by marking its dice.
  - **Modules:** each scenario shows every module it uses and one card per ability.
  - **Layout, motion and debrief tests.**
- **Coverage report:** `cargo test -p glide-path-app coverage_report -- --nocapture` lists the
  hand-drawn keys and plates. Information only.
- **F3** in the game outlines every anchor, to line up hand-drawn plates.
- To check a separately distributed default skin on Windows PowerShell, run
  `$env:GLIDE_PATH_TEST_ASSETS = (Resolve-Path assets).Path` followed by
  `cargo test -p glide-path-app external_default_skin_images_decode -- --ignored`.
  Unset the variable afterward if it is no longer needed.

---

## 7. Motion

`ui/motion.rs` compares the new scene with the previous one of the same pilot. There is no
motion across a hot-seat hand-over or after the text view. `bevy_ui/animate.rs` plays the
motions with `UiTransform` (0.3–0.5 s, already in motion on the first frame):

- The route and descent strips slide to their new spaces, and the tilt needle turns.
- Dice tumble in when the hand holds a value it did not have before. Using dice up does not
  roll the rest.
- Placed dice, new traffic, lights coming on, revealed faults, completed rungs, blockers and
  weather pop in.
- Cleared traffic and cleared faults shrink away where they were.

The narration updates in the same rebuild, so the drawing never runs ahead of it. The computer
pilots' pace setting spaces their moves.

---

## 8. Adding a module or ability

1. Rules crate: the new variant and its logic.
2. The compile errors in `ui/art.rs` (`module_name`) and `ui/bevy_ui/draw.rs` (`module_color`,
   `ability_color`, `code_drawn`) point to what needs a name and a colour. Add the variant to
   `MODULES` or `ArtKey::all()` if needed (the catalogue test catches a missing one).
3. The game is playable at once through the choice list and the narration. The coverage test
   fails until each new choice has a click or a planned button.
4. Show its state on the modules board (`ui/scene/modules.rs`) or the panel
   (`ui/scene/boards.rs`), with hints, and give its choices a spot (an element's `pick`) or a
   button (`prompts` in `ui/scene/mod.rs`).
5. Optionally add hand-drawn art to the skin. If a hand-drawn plate is affected (a new slot
   on a plate-drawn panel), the anchor test names the missing anchor.

---

## 9. Open

- **Default skin distribution:** hosting and packaging have not yet been decided.
- **Skinning the menu's scenario card.** It is built from nodes, not from the scene.
- **Sound effects** (original or CC0).
- **A network game between two machines**, checked by hand in the window.

---

## 10. Skin layout editor

Launch with `glide-path --skin-editor PATH_TO_SKIN_RON`, or from the workspace:

```powershell
cargo run -p glide-path-app -- --skin-editor assets\default\skin.ron
```

This is a separate mode in the graphical executable, not a gameplay screen. It does not
load a catalogue, saves, network sessions or skin-selection preferences. The explicit file
must be named `skin.ron` and contain valid existing plate geometry. The editor loads that
skin's assets using the same PNG decoding as the game, without merging default layers into
the authored document. Missing board artwork is visibly identified.

- Choose a board with Previous/Next board, and a named element from the paged list or canvas.
- Open Tokens in the toolbar to adjust global token sizes against a 55 x 55 reference space.
  Choose a token type, edit Token scale, and Apply token scale (or press Enter).
  Reset token scale to 1 removes the size adjustment. Back to boards returns to the
  previously selected board and space. Missing token artwork is identified explicitly.
  Token scale also appears in the inspector when selecting a token preview on a board;
  it edits the same global setting, not a local override.
  Factors always allow fractions regardless of Fine tuning. Apply and Reset preserve
  zoom and pan. Save and undo/redo work as for geometry edits.
- On Main, choose a module's origin from the last list page(s), including Icy.
  Unconfigured origins are labelled "(not set)"; selecting one alone does not modify the skin.
  The selected module's plain artwork appears alongside Main, without its individual
  elements. Drag the board or origin point, use arrows, or apply X/Y to save its position.
  Choosing an origin in the list fits Main and the module together; Fit board can be used again.
  Resize by changing Game scale on the module's own screen, then return to its origin.
  Preview dimensions use `module size * module scale / Main scale`, so they match gameplay.
  Missing module artwork/geometry is identified instead of guessing its dimensions.
- Drag a rectangle to move it; drag the selected bottom-right handle to resize it.
  Smaller overlapping rectangles take selection priority; the list can select any element.
- Drag the upper-left R handle to rotate a marker or preview an indicator.
- Coordinates, sizes and marker angles snap to integers by default. Enable Fine tuning
  for fractional edits (including mouse drags). Existing fractions remain unchanged until
  edited. Game scale and Axis Step deg always allow fractions.
- Edit X/Y, Width/Height and supported angles/pivots in the inspector, then Apply properties.
  Invalid numbers have red borders and an error message. Apply restores accepted values
  when validation fails, without changing the document.
- Negative coordinates and elements extending beyond the board are allowed; the game
  reserves their drawing space rather than clipping them to the board.
- Marker positions expose clockwise angles. Axis and WindPlane rotate around their own
  centre by default. Enable Custom pivot to enter or drag the red pivot point. Its X/Y
  are **local to the element's top-left**, not board coordinates; centre is
  `(width / 2, height / 2)`. Pivots may also be outside the element.
- Axis Step deg is an editable, saved property, defaulting to 25 degrees. WindPlane uses
  the fixed rules-derived 18-degree step and has no editable step property.
  Preview deg is read-only, with Rotate -, Rotate + and Reset buttons. Preview rotation
  is not saved: gameplay controls it. Axis step and marker rotation are saved.
- Editor rotation angles wrap into [0, 360) degrees: 360 becomes 0, and -25 becomes 335.
  This applies to buttons, keyboard shortcuts, mouse rotation and authored marker angles.
  Step deg is an increment, not a rotation angle, and is not wrapped.
- The selected die, switch, marker, token or indicator has a sample-image preview when its
  asset exists, including face-down alarm tokens in module cells. Show/Hide sample piece toggles it.
- On Faults, Flip alarms switches all alarm-token previews between backs and fronts.
  Each reveal shuffles all six distinct fronts into a new order; that order stays fixed
  while selecting spaces or redrawing. It works with selected previews and Show all elements.
  Fault die spaces preview a die rather than a blocker. Flipping is preview-only and
  does not alter saved geometry, zoom or pan.
- Enable Show all elements to preview every available sample together on any board.
  On Main this includes all plain module boards at their own Game scales, including
  provisional positions for origins not yet set. Toggling preserves zoom and pan;
  use Fit board to fit the combined preview. Visible module boards can also be selected
  by clicking their artwork.
  This checkbox follows you between board screens and overrides Hide sample piece while
  enabled. It is preview-only: it neither changes the skin nor represents a legal game state.
- Mouse wheel zooms around the cursor; middle-drag pans; Fit board resets the canvas.
  Scroll over the inspector to reveal its lower controls. Canvas zoom is independent of
  the plate's saved game scale.
- Arrow keys move by one step; Shift+arrows move by ten steps.
  Ctrl+arrows resize width/height; Ctrl+Shift+arrows resize by ten steps.
  Right/Down increase width/height; Left/Up decrease them.
  Q/E rotate supported markers by one degree (Shift: ten).
  In Fine tuning these units are 0.1 and 1. For indicators, Q/E use the preview step.
  Hold movement, rotation or resize keys to repeat at the operating system's keyboard rate.
  Keyboard geometry shortcuts do not run while a property input is focused.
- Enter (including numpad Enter) in a property field applies the inspector properties;
  in a game-scale field it applies game scale instead.
  It uses the same validation and error reporting as the Apply buttons.
- Undo/Redo or Ctrl+Z/Ctrl+Y restore edits; a whole drag is one undo step.
- Save or Ctrl+S validates and round-trips the authored geometry, creates a timestamped
  `skin.ron.<timestamp>.bak`, and replaces the source through a temporary file. It refuses
  to overwrite a file edited externally since opening or the last save.
  Save normalizes formatting and does not preserve RON comments. Images are never written.
- Closing a dirty document requires Save followed by Close, or explicit Discard & close.

The first version edits existing anchors, gauge positions/rotations, explicit token positions,
fallback supply rectangles, fault die rectangles, indicator pivots, module origins and plate scale. It preserves
sliding-track metadata unchanged; it does not yet edit track geometry, add/remove anchors,
configure fallback-grid parameters, import/split images, or preview
complete gameplay states. To create a separate skin, copy its folder before opening it.
Restart the game to load saved geometry.

Gauge positions are labelled with actual thresholds/ratings. The generalized engine
threshold and brake ranges remain supported: custom data can use lower thresholds,
and Ice Brakes uses intermediate brake ratings. Ordinary brakes still use 0, 2, 4 and 6.
- **Whether to move the generic Bevy menu code into `rust_tabletop`** (a `tabletop-bevy`
  crate, or an optional feature of `tabletop-menu`).
- **Portrait layouts:** landscape only for now.
