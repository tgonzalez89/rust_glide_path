# Glide Path

A cooperative dice-placement game for two pilots: land the plane together. Each round you roll
dice in secret and take turns placing them on the cockpit panel: keep the plane level, manage
speed, clear traffic and get the gear, flaps and brakes ready before you reach the runway.

Built on the [rust_tabletop](https://github.com/tgonzalez89/rust_tabletop) engine.

## Play

```sh
cargo run --release -p glide-path-app -- --data-dir data           # window
cargo run --release -p glide-path-app -- --data-dir data --ui cli  # terminal
```

In the window, click a die and then a lit slot; the right panel lists the current choices.
When Focus can be used, click a held token or **Use Focus**, then choose an adjustment.
Hover over anything for what it does. Over the board, the mouse wheel zooms and middle-drag
pans; **Reset board view** restores the fit. Scroll over the choices or side panel to see more.
Keys: 1–9 pick from the visible list, Backspace goes back a step, Enter makes the only choice,
Esc opens the game menu, F2 switches to the text view, F3 outlines the anchors of the boards.

Artwork is not included in the repository: a clean checkout builds and runs using
code-drawn graphics. The default skin can be distributed alongside the executable. To use a
copy in the workspace root, place it under
`assets/default` and run:

```sh
cargo run --release -p glide-path-app -- --data-dir data --assets-dir assets
```

Without that argument, the program looks in `assets` next to the executable. Relative
`--assets-dir` paths are relative to the working directory. An inaccessible explicitly
configured directory produces a warning and code-drawn graphics; it does not fall through to
the default directory. It also draws in
code if there is no skin. Choose a discovered skin or None in the graphical Options menu;
the choice is saved locally. Missing images fall back to the default skin and then to
code-drawn graphics; None uses only code-drawn graphics. Run `glide-path --skin-version` to
print the supported skin compatibility version. Version 7 uses conventional image paths,
shared physical component sizes and point-based board placements in `skin.ron`. See
[docs/gui.md](docs/gui.md) for the format. The
Atkinson Hyperlegible Next font is embedded in the binary; its
[license](crates/glide-path-app/assets/fonts/OFL.txt) is included in the repository.

### Skin layout editor

Open or create a skin without starting a game:

```sh
cargo run --release -p glide-path-app -- --skin-editor assets/default/skin.ron
```

If the file exists, the editor validates it and opens it for editing. Invalid RON,
invalid skin metadata and unsupported skin versions are rejected without changing the file.
If it is missing, the editor creates a fresh version-10 document from the PNG tree beside
it, then opens it. The main board image is required to establish the reference size.
The same command accepts alternate names such as `assets/default/skin2.ron`.
Older versions are rejected; changing only the version number does not convert calibration.
See the conversion notes in [docs/gui.md](docs/gui.md).
Gameplay continues to load the conventional `skin.ron`.

**Component Sizes** is a comparison workbench: add image variants, drag them together,
change a shared width/height, and bring comparisons forward or backward. Sizes are in
main-board units, independent of source PNG resolution. Dice, token faces and other
variants of a physical type share one size everywhere. Track families share only width;
PNG aspect ratios are preserved, so longer tracks stay longer. The main board is a locked reference ruler.
Blue, orange and red plane markers share one size. Use **Remove comparison** to remove
the selected workbench example without deleting its asset; Undo restores it.
Comparison positions and stacking are saved but never affect gameplay placement.

On each board screen, place piece centres and edit rotations, not individual sizes.
Main includes three individual Focus-token positions and three Retry-token positions.
Both supplies require exactly three explicit positions; there is no fallback area or grid.
The rules cap each physical supply at three, including Reroll tokens on altitude tracks.
Resizing a module board moves its points with the artwork without resizing its pieces.
Only genuine regions have editable area dimensions. Pieces may overlap or extend outside
boards without warnings or automatic shrinking. Window resizing scales the whole view.
Gameplay, board previews and sizing comparisons share the artwork renderer. PNGs have
no fallback padding or rounded clipping; gameplay selection outlines do not resize them.
Select ApproachWindow or DescentWindow to preview calibrated tracks behind the board.
Previous/Next track cycles artwork; Track up/down moves one space and stops at either
end. Each opening is a centre point, with no width, height or rotation.
Track spaces align to these points using the same geometry as gameplay.
These previews are not saved and do not reset zoom; Show all elements shows both tracks.
**Track Calibration** measures the first playable row with a movable vertical line and
two endpoint handles. Its length is the row interval in source-image pixels, not a size
control. Traffic regions and altitude Reroll points are relative to its upper endpoint.
Calibration is shared per family; there are no per-image geometric overrides.
Traffic fills aspect-aware, row-major grids with capacity rounded up to a multiple of
four. Positions stay fixed within each bucket. Shared token sizes are never reduced to
fit; the calibration view warns when the region is too small.
The Axis step remains skin-authored (25 degrees by default); Wind uses the rules-derived
18-degree step. Edits snap to integers unless Fine tuning is enabled.
All pieces rotate around their centres, including previews and animations.
Mouse wheel zooms; middle-drag pans. Held keyboard shortcuts, Undo/Redo, alarm
flipping and show-all previews remain available.
Save writes artwork settings to `skin.ron` and editor-only comparison placements to
`.workspace.ron` in the same folder. Changed files get timestamped backups; external
edits are never overwritten. Copy the skin folder first if you want to preserve it as a separate skin.
The editor requires the graphical build; it does not need a data catalogue.
See [editor controls and limitations](docs/gui.md#10-skin-layout-editor).

### Scenarios and custom data

The tracked [data](data/) directory contains the official scenarios, routes and altitude
profiles. The executable loads these RON files at startup instead of embedding them. When
distributing the game, place `data` beside the executable; use `--data-dir PATH` to select
another directory (relative paths are relative to the working directory).

Add your own `.ron` files under `data/custom/routes`, `data/custom/profiles` and
`data/custom/scenarios`. A custom definition with an existing ID replaces that definition;
new IDs add entries. Duplicates within a layer, invalid references, malformed files, missing
official directories and incompatible data versions are reported as errors. Intentional
overrides are reported at startup. Restart the game to reload changes.

`data/catalogue.ron` declares data format version 1 and the preferred scenario order.
Unlisted scenarios follow in deterministic layer and filename order. Custom files use the same format
version. See the existing files for examples. Scenarios refer to routes and profiles by ID.
Saved and hosted games retain their resolved scenario data, so editing the files does not
change an ongoing game; starting the application still requires a valid catalogue. Artwork is
selected by ID; creators are responsible for keeping printed artwork consistent with the data.

- 70 scenarios, from a tutorial to legendary approaches, with modules such as Fuel, Trainee,
  Crosswind, Icy Runway, System Faults, Engine Out and a Timer.
- Fly at one computer (hot-seat or with a computer pilot), or host and join games over the
  network.
- Save and continue games; computer pilots can take over a seat.

The rules are in [docs/rules.md](docs/rules.md), tips in [docs/strategy.md](docs/strategy.md), and the design in
[docs/architecture.md](docs/architecture.md).

## Development

[.cargo/config.toml](.cargo/config.toml) points the `tabletop-*` dependencies at a
`rust_tabletop` checkout next to this one (`../rust_tabletop`). To build against the git
repository instead, remove its `[patch]` section and run
`cargo update -p tabletop-core -p tabletop-menu -p tabletop-net -p tabletop-save -p tabletop-session -p tabletop-table -p tabletop-testkit`
(the lockfile is resolved against the local checkout).

```sh
cargo test-all
cargo lint
cargo fmt --all
```

Tools for the computer pilot:

```sh
# How often the computer crew lands, per scenario
cargo run --release -p glide-path-ai --example survey -- [games] [scenario...]
# Tune the computer pilot's weights for a group of scenarios
cargo run --release -p glide-path-ai --example tune -- <icy|fuel|default> [games] [passes]
```

## License

MIT, see [LICENSE](LICENSE).
