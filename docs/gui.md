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
2. **Every action is always reachable.** Choices are listed beside the board and most can also
   be made by clicking the boards. Focus adjustments are grouped behind a click on a held token
   or the Use Focus button; the next list shows only legal adjustments. The list comes from the
   `ActionTree`, so a new module or ability is playable before it has a drawing.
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
| `ui/bevy_ui/` | `state.rs` (phases, overlays, `UiAction`), `screens.rs` (rebuilds the screen, the menus, the scenario card), `play.rs` (game screen, side column, debrief), `draw.rs` (code-drawn looks, skin images, F3 overlay), `animate.rs` (motions, UI scaling), `board_view.rs` (gameplay zoom, pan and scrolling), `systems.rs` (input, hover, hints, keys), `widgets.rs`. |
| `ui/bevy_ui/editor.rs`, `ui/skin/editor.rs` | Isolated skin-editor window, authored-document edits, undo/redo, validation and conflict-checked saving. |

How a frame is made: when the game or the menu changes, `rebuild_screen` builds the scene and
diffs it with the last one the same pilot saw (`motion::changes`). It then respawns the screen.
Each element becomes an absolutely placed node at its anchor, with an image if the skin has
one. The status line, the hint line and the hover colours update every frame without a
rebuild.

---

## 3. Screen and controls

- `UiScale` fits the 1800×1140 UI design to the window; the cockpit is fitted independently
  inside its viewport. The minimum window is 640×400.
- **Menus:** the setup screens show a card for the selected scenario: a stripe and badge in
  the tier's colour, the route and descent with their lengths, a chip per module, and the
  number of abilities.
- **Game screen:** the approach and descent tracks slide behind the left and right
  openings in the main-board header. Approach and altitude artwork, generated tracks and
  scenario headers resolve independently. The header
  is attached above the runway and slides with the approach track. The openings show the
  current spaces; the exposed lengths above and below the board fit both tracks throughout
  their movement. The default skin combines the common controls and instruments on the main
  board; module-specific slots remain beside it. Without that artwork, the panel and
  instruments use the separate code-drawn layout.
  Printed die spaces retain full shared-die-sized click targets and legal-move outlines.
  Generated dice rows reserve their shared physical sizes. Ability cards preserve their
  configured aspect ratio but display at least 464×306 logical units, with larger centred captions
  that wrap within each paragraph. Used cards are lightly dimmed;
  an ability remains undimmed while its response window is open.
  The cockpit is fitted independently of the fixed UI scale and starts centred in the window,
  with room reserved for the side panel. Mouse wheel
  zooms the cockpit around the pointer; middle-drag pans it, and Reset board view restores the
  fitted view.
  Ability cards appear in a transparent, independently scrollable left overlay. The overlay and
  right side panel stay fixed relative to cockpit zoom and pan. On the right:
  - the acting seat's status and dice
  - the guide line, which shows the hint of whatever is under the pointer
  - all current choices, and "Back a step"; long lists scroll independently
  - the modules board
  - the instrument readouts
  - the latest narration
- **After the game:** a win or loss card (outcome, reasons, round, altitude, distance from
  the runway, tilt, speed against brakes, fuel) and the after-game menu.
- **Keys:** 1–9 pick from the current list, Backspace goes back a step (including cancelling
  Focus selection), Enter makes the only choice,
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
| Panel | Stations in rows wrapping at 420 px before shared-size scaling; more than six slots take two rows | 46 px baseline slots, scaled with their spacing to the shared die size; lights under ordered stations, blockers, placed dice. |
| Instruments | 424×156 | Tilt dial with a turning horizon bar, speed scale 2–12 coloured by drag zone, focus and retry token spots; readouts appear in the side panel. |
| Hand | A row of dice in the side panel | Click to choose, or to mark for a reroll. |
| Modules | 464 px baseline width, rows stacked; expands for wider cards | Code-drawn fallback widgets, scenario and weather badges, then enlarged ability cards. Working Together shows the offered die on the offering pilot's printed space. Trainee pieces use numbered token art both in the row and when placed; revealed faults use their matching face art. |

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
Skin(version: 6)
```

Select `my-skin` in Options. Its Focus image overrides the default; other images fall back
independently to default and then code-drawn graphics. Without a default skin, they are drawn
in code. The PNG need not have an entry in `skin.ron`.

- Version 8 uses the paths below, with no manifest entry for each image. A skin containing
  an illustrated main or module board must also provide that board's geometry in `plates`.
  A token-only skin needs no plate entries. Unknown fields, missing versions and unsupported
  versions are reported.
- `glide-path --skin-version` prints the supported version. It is independent of the app,
  rules, save and network versions. Only the exact version is accepted; a breaking change to
  the tree, naming, geometry or rendering contract increments it. Skin authors will need to
  author compatible metadata when it changes. To start fresh, use `--skin-editor` with a
  missing metadata filename alongside existing artwork and manually calibrate.
  Changing an old file's version number is not a migration. Old calibration is not
  reinterpreted, and creation never overwrites an existing file. For older image packs,
  use exact current rules IDs rather than hex-encoded filenames. The
  [transcription reference](../crates/glide-path-rules/tests/fixtures/approach-tracks.txt)
  maps each old sheet-and-column identifier to its new airport ID.
  Existing saves retain their old IDs, so renamed artwork may fall back to generated graphics
  unless the skin also supplies images under those old IDs.
- **Converting version 9 to 10:** back up the original first. Remove track entries from
  `component_sizes` and put their widths in `track_widths: [(Approach, width), (Altitude, width)]`.
  Independent vertical scaling is no longer supported. Replace each family's geometry with
  `row: (x: ..., bottom: ..., height: ...)` in source PNG pixels. `x` is the ruler's horizontal
  position, `bottom` is the distance from the PNG bottom to its lower endpoint, and `height`
  measures a complete row interval. Translate traffic/reroll X offsets by subtracting the
  ruler X. Remove `id`, `width`, `top`, `pitch`, `space` and the old outer `bottom`.
  Collapse geometric overrides to one definition per family. Optional printed content goes in
  `Altitude(..., profiles: [(id: "profile-id", steps: [...])])`, not a geometric override.
  Preserve alignment by adjusting the main-board attachment point for the difference between
  the old space centre and the new ruler midpoint. Set version to 10.
- **Earlier version 8 conversion:** first remove any `pivots` lists from
  plates and set version to 9. Pieces, including the Wind board, now always rotate around
  their centres. All positions, sizes, rotation angles and track row pitches stay unchanged.
- **Separating editor data:** older editor exports stored `workspace: [...]` in the
  skin. Move that list to `Workspace(items: [...])` in the adjacent `.workspace.ron`
  and remove the `workspace` field from the skin. Keep list order and item values;
  no artwork calibration changes are needed.
- **Converting version 7:** back up the original first. In each track definition replace
  `kind: Approach, traffic: Some((x,y,w,h))` with
  `content: Approach(traffic: (x,y,w,h))`, or `kind: Altitude, retry: Some((x,y))`
  with `content: Altitude(retry: (x,y))`. Remove `token_size` and inapplicable `None`
  fields. Move any altitude `printed_steps` list inside `Altitude(...)`, without its
  `Some` wrapper or the unused `retry` flag in each printed step. Keep only the six physical
  board kinds in `plates` and board-size overrides; remove metadata unrelated to its board.
  Use one `PlaneMarker` size, not old colour aliases. Remove any `pivots` lists and set version
  to 9, then follow the version-10 conversion above. Other calibration,
  sizes and rotations remain unchanged; move workspace placements to the sidecar as above.
  Traffic spacing intentionally
  changes to the shared-size-aware grid described below.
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
- **Plates:** only Main, Fuel, Trainee, Icy, Faults and Wind have authored reference geometry.
  Generated UI plates cannot be overridden; illustrated track geometry belongs in
  `track_layouts`.
- A valid main image and geometry opt into the combined board. Without them the separate
  panel and instruments remain available. Missing or unsupported module boards retain their
  code-drawn slots and widgets.
- **Fallback is per element.** A hand-drawn plate with code-drawn dice works, and so do
  code-drawn tracks with hand-drawn traffic. Art can arrive one piece at a time.
- Images are PNG. Draw at twice the board size for sharpness. Keep SVG or other sources next
  to them if you like; only PNGs are loaded.
- Working Together artwork should place the Captain and First Officer die spaces at
  approximately (88.5, 265) and (433.5, 265) respectively on a 522×344 card, each 92×92.
  These positions scale with the card and can be adjusted in the Ability Cards editor.

#### Ability card layout

`ability_cards` optionally supplies per-card text boxes, font sizes and die centres in a
464×306 reference canvas. Higher skin layers override individual cards; missing entries use
the inherited or built-in layout. For example:

```ron
ability_title: Some((text: (83.52, 12.24, 296.96, 55.08), font: 28)),
ability_cards: [
    (WorkingTogether, (text: (14, 64, 436, 130), font: 18,
        captain: (78.7, 235.7), first_officer: (385.3, 235.7))),
],
```

Text rectangles must lie within the reference canvas and font sizes must be positive.
`ability_title` is shared by every card and inherits independently of per-card entries.
Die positions are centres; the die size follows the card artwork. Use the editor preview to
check wrapping and avoid artwork overlaps.
Entries are optional: omitted settings use inherited or built-in defaults and are not written
until edited. The separately distributed default skin may therefore omit unchanged settings.

#### Shared component sizes

The main board is a fixed logical ruler. Its reference dimensions are seeded from its
PNG when creating a fresh document and then saved, independently of future image exports.
There is no extra Main Game scale. Window fitting, board zoom and editor zoom scale the view.
A 1000 x 1000 main board and a 30 x 30 component become 500 x 500 and 15 x 15 at 50% zoom.

`component_sizes` defines target dimensions in these units, for example:

```ron
component_sizes: [(Trainee, (85, 85)), (FuelLeak, (70, 70))],
```

These are absolute sizes, not multipliers on destination spaces. All player-die colours
and faces share one size; trainee faces share one; alarm fronts and backs share one.
Boards, switches, indicators, cards and distinct marker types have their own groups.
A 20 x 20 and a 40 x 40 source PNG assigned the same 30 x 30 size are drawn equally large.
Size refers to the PNG canvas; transparent padding is not trimmed automatically.
The decoded PNG remains at its original resolution: the renderer samples that image
directly into the final display rectangle instead of saving an intermediate resized image.
Enlarging beyond the PNG's resolution can still look soft.

Gameplay board zoom and editor previews use the same node, border and font scaling.
Bevy lays out and rasterizes text at the scaled size; it does not zoom a screenshot of
the board. The editor and gameplay can still choose different fit and zoom factors.
Short piece animations can temporarily scale an already-laid-out element.

Size overrides inherit per component type across skin layers, independently of which
layer supplies the decoded image. Dimensions must be finite and positive. Old
`token_scales` and per-board `scale` fields are not part of this contract.

#### Point-based board geometry

The synthetic [test fixture](../crates/glide-path-app/tests/fixtures/board-geometry.ron)
and fresh documents generated by the editor show the complete schema. Each board retains
a stable local reference canvas. Ordinary piece placements are centre points with
rotation, not rectangles that control piece size.

Resizing a module board transforms its points along with the printed artwork. The pieces
placed at those points retain their shared dimensions in main-board units. A die and an
oversized trainee or blocking token can therefore occupy the same centre without adopting
each other's size. Explicit reserve positions work exactly like occupied die spaces.

Marker tracks hold points in state order; placement rotations may differ at each stop.
Focus and Retry supplies each require exactly three explicit centre points. Counts above
three are rejected by the rules; incomplete or oversized position lists are rejected by
skin validation. A genuine area still has bounds, but
its bounds may affect placement or spacing only, never the size of the pieces within it.
Module origins remain top-left placements on Main; the module's size comes from its
component definition, not an origin placeholder or inherited scale.

ApproachWindow and DescentWindow are centre points with no size or rotation. The current
track space's centre aligns with that point. The board PNG's transparent opening determines
visibility; these points do not clip or resize tracks.

Status-light rectangles are not authored. Illustrated boards use their printed indicators
and the two switch positions; code-drawn boards retain procedurally positioned lights.
The three `BrakeCover` areas are a separate exception: opaque masks over the printed
ordinary-brake indicators, drawn only when Ice Brakes replaces ordinary brakes. They are
not status lights and do not determine switch or piece size.

Negative coordinates, overlap and out-of-bounds drawing are allowed. There are no boundary
clamps or automatic fit-to-space reductions. Track Calibration warns about overcrowded
traffic regions but does not reject them.
The game's fit bounds include visible overflow. Numeric validation still rejects
non-finite coordinates and non-positive component dimensions.

All pieces and boards rotate around their centres; custom rotation pivots are not supported.
Axis `axis_step` remains skin-authored (25 degrees by default);
Wind uses 360 divided by the rules' 20-space ring, hence 18 degrees.

#### Sliding tracks

Each approach/altitude family has one displayed width in `track_widths`.
Height is always `PNG height * displayed width / PNG width`; resizing never distorts
the image. Different-length tracks retain their different heights.

The current row is aligned with the main-board opening, but the opening does not resize
the track artwork or its pieces. Traffic and retry tokens use their own shared component
sizes. Space dimensions, family dimensions and row counts must be authored consistently.
Existing rules-ID discovery, profile compatibility and per-image fallback remain in use;
the image's printed contents are the skin author's responsibility.

Calibration uses source PNG pixels, shared by every image in a family. Artwork in a
family must use a consistent resolution and uniformly spaced rows. The first playable
row is the bottommost one. A vertical measuring line defines its upper endpoint and
length. The line's midpoint aligns with the corresponding main-board attachment point.
There is no independently authored row rectangle, top margin or per-image geometry.

```ron
track_widths: [(Approach, 173), (Altitude, 173)],
track_layouts: [
    (row: (x: 86.5, bottom: 10, height: 96),
     content: Approach(traffic: (-80.5, 23, 67, 56))),
    (row: (x: 86.5, bottom: 8, height: 96),
     content: Altitude(retry: (50.5, 38))),
],
```

`row.x` is measured from the PNG's left edge. `row.bottom` measures upwards from its bottom
edge to the line's lower endpoint; anchoring from the bottom supports different strip lengths.
`row.height` measures one full repeat interval, including any gap between rows. Traffic
rectangles and reroll centres use the line's upper endpoint as `(0,0)`, right/down positive.
Unused top padding is retained. The number of complete measured rows must match the rules.
Family calibration can also apply to inherited PNGs; copying artwork is unnecessary.
Invalid calibration is reported and lower-layer candidates remain available.
Altitude content may additionally contain `profiles: [(id: "profile-id", steps: [...])]`.
Each steps list contains `(altitude: 6000, first: Captain, weather: [Turbulence])` records
in rules order. This is printed-content validation only, not a geometric exception.

Traffic capacity is `ceil(count / 4) * 4`, not a fixed table. Among factor pairs of
that capacity, the grid maximizes the fit of each cell to the physical token's aspect.
Cells fill left-to-right, top-to-bottom at fixed centres; adding/removing tokens does not
reflow until crossing a bucket boundary. Empty cells remain empty, including an incomplete
last row. Airplanes and penguins share one token size. Oversized pieces can
overlap or extend past the region; they are never automatically shrunk. No `token_size`
or authored grid-column settings remain.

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
| Tokens | `pieces/tokens/{traffic,penguin,retry,focus,blocker,fuel_leak}.png`; `pieces/tokens/trainee_1.png` through `_6.png` |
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

Open or create a document with `glide-path --skin-editor PATH_TO_SKIN_RON`:

```powershell
cargo run -p glide-path-app -- --skin-editor assets\default\skin.ron
```

This is a separate mode in the graphical executable, not a gameplay screen. It does not
load a catalogue, saves, network sessions or skin-selection preferences. The editor loads that
skin's assets using the same PNG decoding and default-artwork inheritance as the game,
without copying inherited metadata into the authored document. Missing board artwork is
visibly identified. Uncalibrated track PNGs remain available for comparison even when they
cannot yet be used as live gameplay tracks.

If the file exists, it must contain valid skin RON for the supported version. Invalid
metadata and older or newer versions are rejected without replacing the file.
Existing calibration is kept, and edits use the normal save, backup and conflict checks.

If the file is missing, the same command creates and opens a fresh document beside the
existing PNG tree. The main board image is required. Image dimensions provide initial
sizes and semantic templates provide placements, which you then calibrate.
There is deliberately no automatic migration of incompatible documents: choose a missing
filename to start fresh rather than overwriting old metadata, or explicitly convert it.

Alternate filenames such as `assets\default\skin2.ron` are accepted; artwork is loaded
beside the selected file. Gameplay still reads `skin.ron`.

The blue/orange aerodynamic markers and red brake marker use one `PlaneMarker`
component size. Old `BlueDrag`, `OrangeDrag` and `Brake` size aliases are rejected.
Player and traffic dice share the `Die` family; airplane and penguin tokens share
`Traffic`. Older separate `PlayerDie`/`TrafficDie` sizes must be replaced with one
`Die` entry, and any separate `Penguin` size must be merged into `Traffic`.

The sizing workbench always draws its added comparisons. **Remove comparison** removes
the selected example (Undo restores it), not its source asset. Sample-piece visibility
applies to board and ability-card screens; **Show all elements** applies to board screens.
Both are hidden on the workbench. Gameplay and editor samples share the element renderer
and image fitting, including code-drawn fallbacks. Fallback
padding and rounded corners apply only to code-drawn pieces, not PNG artwork.
Gameplay playability/selection outlines do not change artwork size or placement.
Previews show representative samples rather than live game state; scenario-specific
artwork compatibility may cause gameplay to fall back to different artwork or geometry.

### Component Sizes

- The main board is a locked reference. Browse physical types with Previous/Next type.
  Each type lists its available image variants; click Add to place one on the comparison
  canvas. Types without loaded images remain editable. Add the same image more than once if useful.
- Width and Height edit the shared dimensions for that physical type. Track families
  expose only Width, with aspect ratio always preserved. Use Apply shared size or Enter in a size field.
  Lock aspect ratio preserves proportions while changing ordinary component dimensions.
- Use inherited / default size removes the authored override; Undo restores it.
- Drag comparisons together to judge relative sizes. Select the frontmost comparison by
  clicking it; Backward/Forward or Send to back/Bring to front change stacking.
  Remove comparison removes only that canvas instance, never its asset or size definition.
- The bottom-right handle or Ctrl+arrows changes the shared size. Other instances and
  gameplay uses update with it. Comparison X/Y are centres; comparison rotation and
  stacking do not change gameplay placement.
- Shared sizes are saved in `skin.ron`; editor-only comparison images, positions,
  rotations and stacking are saved in `.workspace.ron` beside it. The sidecar is shared
  by skin files in the same folder and is never read by gameplay. A missing sidecar
  starts an empty workspace; invalid sidecars are rejected.
- Both files participate in Save, Undo/Redo and external-change checks, with backups
  for replaced files. Comparison-only edits do not rewrite `skin.ron`.
  Size edits preserve canvas zoom and pan.

### Board placement

- Choose a board and a named element from the paged list or canvas. Drag pieces to move
  their centres; X/Y edits the centre in that board's reference coordinates.
  Genuine regions and module origins use top-left X/Y.
- Individual piece spaces and marker stops have no editable Width/Height. Their shared
  size is shown read-only; Edit shared size opens its Component Sizes entry.
  Region rectangles remain resizable because they control layout rather than piece size.
- On Main, module origins display plain module boards at their shared physical sizes.
  Drag a module to position it. Set its dimensions in Component Sizes, not through a
  board Game scale. Points on the module move with its artwork while pieces keep their
  own physical sizes.
- The upper-left R handle and Q/E rotate supported placements or indicator previews.
  Rotation always uses the centre of the piece, including while animating.
- Wind also exposes a 180-degree board-reversal preview around the board's centre.
- Axis Step deg is saved and defaults to 25 degrees. Wind's 18-degree step is derived
  from the rules and is not editable. Preview deg is read-only; Rotate -, Rotate + and
  Reset change the preview, not gameplay state. Rotation wraps into [0, 360).
- Show/Hide sample piece toggles the selected sample. Show all elements displays samples
  together, including Main's plain module boards. Toggling does not reset zoom or pan.
- ApproachWindow and DescentWindow appear as draggable crosshairs with only X/Y controls.
  Select either for Previous/Next track and Track up/down
  preview controls. Tracks are drawn behind the board, with their current space centred
  in the opening exactly as in gameplay. Up/down moves one row and stops at the first
  or last space; choosing another track starts at its first space. Each window keeps
  its own preview selection. These controls do not edit the skin or change zoom/pan.
  Show all elements shows both tracks; Fit board includes visible track overflow.
  Only calibrated artwork is offered, since row movement requires track geometry;
  uncalibrated images remain available in Component Sizes.
  Traffic and Reroll samples use the same grid/attachment geometry as gameplay.
- On Faults, Flip alarms switches all alarm samples together; each front reveal reshuffles
  the six fronts. Die spaces preview dice. These controls are preview-only.
- Negative positions, overlap and drawing outside a board/region are allowed without
  warnings or automatic shrinking. Fit board includes overflow.

### Track Calibration

- Switch between approach and altitude families, cycle images, and move through rows.
  Fit board fits the current row; Fit whole track fits the strip.
- Select First-row measuring line, Traffic region or Reroll point. Drag the line to place
  the first row; drag either endpoint to measure one row interval. Numeric fields expose
  ruler X, lower-end distance above the image bottom, and measured interval in PNG pixels.
- Traffic rectangles and reroll centres are offsets from the ruler's upper endpoint.
  Drag to move them; resize traffic regions with the bottom-right handle or Width/Height.
- Step buttons move the image by measured intervals past the fixed ruler. Calibration
  never stretches the image. All calibration is family-wide and supports Undo/Redo;
  no per-image geometric overrides exist.

### Ability Cards

- Choose a card in the left list. The centre preview uses the gameplay renderer, with the
  title and description boxes outlined and sample dice on Working Together.
- Show/Hide sample piece hides or restores those dice without changing their positions or
  the saved skin.
- Edit text-box X/Y, width, height and font size; for Working Together also edit both die
  centres. Title box and font apply to all cards. Apply or press Enter to preview changes.
  Restore inherited buttons remove the respective card or shared title override; Save
  persists edits to `skin.ron`. Undo/Redo work as in the other views.
- Click and drag a box or die marker to move it. Drag the selected box's bottom-right handle
  to resize; arrows and Ctrl+arrows move and resize the selection as on board screens.
- Coordinates and font sizes use the 464×306 reference canvas and scale with the card.
- The preview and gameplay board lay out text at the zoomed size instead of magnifying
  already-rasterized glyphs. Fixed gameplay side panels do not follow board zoom.

### Common controls and persistence

- Mouse wheel zooms around the cursor; middle-drag pans. Scroll over the inspector to see
  lower controls. Fit board fits the current composition.
- Arrows move; Shift+arrows use ten steps. Ctrl+arrows resize shared sizes in the workbench
  or genuine regions on board screens; they never resize individual placement points.
  Right/Down increase dimensions, Left/Up decrease them. Q/E rotate.
  Hold shortcuts to repeat. Geometry shortcuts are inactive while editing a text field.
- Edits snap to integers by default; Fine tuning enables fractional coordinates/sizes and
  0.1-step shortcuts (Shift: 1). Axis Step deg allows fractional values.
- Enter, including numpad Enter, applies the focused property group. Invalid numbers show
  red borders and an error; applying restores valid values without corrupting the document.
- Undo/Redo or Ctrl+Z/Y restores edits; a whole drag is one undo operation.
- Save or Ctrl+S round-trips metadata, creates `skin.ron.<timestamp>.bak` and replaces the
  source through a temporary file. External source changes prevent overwrite. Save
  normalizes formatting and does not retain RON comments. Images are never written.
- Closing with unsaved edits requires Save or explicit Discard & close.

This editor does not import/split/crop images or preview complete legal game states.
Restart the game to load saved metadata.

Gauge positions are labelled with actual thresholds/ratings. The generalized engine
threshold and brake ranges remain supported: custom data can use lower thresholds,
and Ice Brakes uses intermediate brake ratings. Ordinary brakes still use 0, 2, 4 and 6.
- **Whether to move the generic Bevy menu code into `rust_tabletop`** (a `tabletop-bevy`
  crate, or an optional feature of `tabletop-menu`).
- **Portrait layouts:** landscape only for now.
