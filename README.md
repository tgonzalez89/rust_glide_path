# Glide Path

A cooperative dice-placement game for two pilots: land the plane together. Each round you roll
dice in secret and take turns placing them on the cockpit panel: keep the plane level, manage
speed, clear traffic and get the gear, flaps and brakes ready before you reach the runway.

Built on the [rust_tabletop](https://github.com/tgonzalez89/rust_tabletop) engine.

## Play

```sh
cargo run --release -p glide-path-app             # window
cargo run --release -p glide-path-app -- --ui cli  # terminal
```

In the window, click a die and then a lit slot; buttons on the right cover the steps that have
no spot on the boards, and "All choices" lists every option. Hover over anything for what it
does. Keys: 1–9 pick from the list, Backspace goes back a step, Enter makes the only choice,
Esc opens the game menu, F2 switches to the text view, F3 outlines the anchors of the boards.

The window draws everything in code, with hand-drawn art where the skin in
`crates/glide-path-app/assets/skin` has it (see [docs/gui.md](docs/gui.md)). For
a single file to hand out, build the skin into the binary:

```sh
cargo build --release -p glide-path-app --features embed-assets
```

Without it, the program looks for `assets` next to itself (or in `GLIDE_PATH_ASSETS`) and draws
in code if there is none.

- 15 scenarios, from a tutorial to legendary approaches, with modules such as Fuel, Trainee,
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
