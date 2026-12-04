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
| `ui/bevy_ui/` | `state.rs` (phases, overlays, `UiAction`), `screens.rs` (rebuilds the screen, the menus, the scenario card), `play.rs` (game screen, side column, debrief), `draw.rs` (code-drawn looks, skin images, F3 overlay), `animate.rs` (motions, UI scaling), `systems.rs` (input, hover, hints, keys), `widgets.rs`. |
| `build.rs` | With `embed-assets`, lists the skin files for `include_bytes!`. |

How a frame is made: when the game or the menu changes, `rebuild_screen` builds the scene and
diffs it with the last one the same pilot saw (`motion::changes`). It then respawns the screen.
Each element becomes an absolutely placed node at its anchor, with an image if the skin has
one. The status line, the hint line and the hover colours update every frame without a
rebuild.

---

## 3. Screen and controls

- Laid out for **1280×800**; `UiScale` scales everything to fit the window (0.5–3×, minimum
  window 640×400).
- **Menus:** the setup screens show a card for the selected scenario: a stripe and badge in
  the tier's colour, the route and descent with their lengths, a chip per module, and the
  number of abilities.
- **Game screen:** route and descent tracks; the panel, instruments and hand in a column.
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
| Route | A column of 130×54 tiles, the runway on top | Traffic, traffic dice, heading limits and the plane sit on each tile's anchors. Tower Liaison makes the reachable segments clickable. |
| Descent | A column of steps from the top | Who goes first, retry tokens still to collect, weather badges. The current step is selected. |
| Panel | Stations in rows wrapping at 420 px; more than six slots take two rows | 46 px slots, lights under ordered stations, blockers, placed dice. |
| Instruments | 424×156 | Tilt dial with a turning horizon bar, speed scale 2–12 coloured by drag zone, focus and retry token spots, readouts. |
| Hand | A row of dice | Click to choose, or to mark for a reroll. |
| Modules | 464 px wide, rows stacked | Widgets for fuel, trainee, crosswind or headwind, icy runway and faults. Then badges for the timer, engines out, stuck gear, late clearance and this round's weather, then ability cards. Absent when nothing is in play. |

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

### 5.1 Format

`crates/glide-path-app/assets/skin/skin.ron`:

```ron
Skin(
    art: [
        // An image for an art key, wherever it appears. `label: false` hides the element's
        // text on the image (a die face with pips); the default shows it (a slot's values).
        (key: Die(Captain, 4), file: "pieces/die_cpt_4.png", label: false),
        (key: RouteSegment, file: "route/segment.png"),
        (key: Plate(Instruments), file: "boards/instruments.png"),
    ],
    plates: [
        // A hand-drawn board: its size and anchors in board pixels. The image (the
        // Plate(board) art above, required) may be larger; it is scaled to the plate.
        (board: Instruments, width: 424, height: 156, anchors: [
            (TiltDial, (304, 8, 112, 112)),
            (SpeedCell(2), (8, 30, 24, 24)),
            // ...
        ]),
    ],
)
```

- Keys and anchors are the Rust enums (`ArtKey`, `Anchor`, `Board` in `ui/art.rs`), so a
  misspelling fails to load.
- **Tile sets** are art for `RouteSegment`, `Runway`, `DescentStep` and `Ground`. The code
  stacks them from the data, so a new route needs no new art.
- **Plates** replace a board's anchors only when they cover every anchor the code layout has
  for the scenario at hand. Otherwise that board uses the code layout (and the tests say which
  anchors are missing).
- **Fallback is per element.** A hand-drawn plate with code-drawn dice works, and so do
  code-drawn tracks with hand-drawn traffic. Art can arrive one piece at a time.
- Images are PNG. Draw at twice the board size for sharpness. Keep SVG or other sources next
  to them if you like; only PNGs are loaded.
- The folders (`pieces/`, `boards/`, `route/`, `descent/`, `modules/`, `cards/`) are a
  convention; `skin.ron` names each file by its path.

### 5.2 Loading

- The assets folder is `GLIDE_PATH_ASSETS`, else `assets` next to the program, else the crate's
  `assets` (when running from a build).
- With no `skin.ron` the game is fully code-drawn.
- A broken skin is logged and the game runs code-drawn. Broken means a repeated key or
  anchor, a non-PNG file, a missing file, a plate without its image, or an anchor outside its
  plate.
- `--features embed-assets` builds the skin into the binary (`build.rs`, `Skin::from_files`)
  for a single-file release. `GLIDE_PATH_ASSETS` still overrides it. The font is always built
  in (Atkinson Hyperlegible Next, OFL).

### 5.3 The sample skin

The bundled skin is placeholder art: dice, the plane, a route tile set, and an instruments
plate with the dial on the right. It proves the path end to end. Captain dice are square and
First Officer dice round.

### 5.4 Constraints

- **Original art only.** The published game's images are a reference for the level of finish
  and for splitting art into pieces. Nothing is traced or closely copied: no panel
  arrangement, no dial designs, no track look.
- **Seats differ by shape or marking**, not by colour alone.

---

## 6. Checks and tools

- `cargo test -p glide-path-app`:
  - **Skin validity:** the bundled skin loads and every file exists.
  - **Anchor completeness:** each bundled plate covers every scenario, for both seats, and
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

---

## 7. Motion

`ui/motion.rs` compares the new scene with the previous one of the same pilot. There is no
motion across a hot-seat hand-over or after the text view. `bevy_ui/animate.rs` plays the
motions with `UiTransform` (0.3–0.5 s, already in motion on the first frame):

- The plane slides to its new segment, and the tilt needle turns.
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

- **Hand-drawn art** to replace the placeholder skin.
- **Skinning the menu's scenario card.** It is built from nodes, not from the scene.
- **Sound effects** (original or CC0).
- **An Inkscape anchor export:** draw a plate with invisible rectangles named after anchors,
  and let a small script export the PNG and write the rectangles into `skin.ron`. It would
  only extract positions, not generate art.
- **A network game between two machines**, checked by hand in the window.
- **Whether to move the generic Bevy menu code into `rust_tabletop`** (a `tabletop-bevy`
  crate, or an optional feature of `tabletop-menu`).
- **Portrait layouts:** landscape only for now.
