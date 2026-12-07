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

In the window, click a die and then a lit slot; buttons on the right cover the steps that have
no spot on the boards, and "All choices" lists every option. Hover over anything for what it
does. Keys: 1–9 pick from the list, Backspace goes back a step, Enter makes the only choice,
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
print the supported skin compatibility version. Version 5 uses conventional paths rather than
an image list and configures board and sliding-track geometry in `skin.ron`. See
[docs/gui.md](docs/gui.md) for the format. The
Atkinson Hyperlegible Next font is embedded in the binary; its
[license](crates/glide-path-app/assets/fonts/OFL.txt) is included in the repository.

### Skin layout editor

Open an existing skin with board geometry without starting a game:

```powershell
cargo run -p glide-path-app -- --skin-editor assets/default/skin.ron
```

Select a board and a space, then drag to move or use the bottom-right handle to resize.
The upper-left R handle rotates; Q/E provide rotation shortcuts. Edits snap to integers
unless Fine tuning is enabled. The inspector edits coordinates, marker angles, optional
local pivots, the saved Axis rotation step (25 degrees by default), indicator previews and
game scale, with visible input validation. Wind uses the rules-derived 18-degree step.
Elements can extend beyond the board.
Select a module origin on Main to position its plain board preview; it uses the module's
Game scale, edited on that module's own screen. Saved origins also control gameplay layout.
The Tokens screen edits global token-size multipliers against a 55 x 55 reference space.
These also appear in token inspectors and apply consistently in previews and gameplay.
Mouse wheel zooms; middle-drag pans. Undo/redo and sample-piece previews are available.
Save writes readable `skin.ron` with a timestamped backup and refuses to overwrite external
edits. Copy the skin folder first if you want to preserve it as a separate skin.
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
