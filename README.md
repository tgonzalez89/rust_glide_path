# Glide Path

A cooperative dice-placement game for two pilots: land the plane together. Each round you roll
dice in secret and take turns placing them on the cockpit panel: keep the plane level, manage
speed, clear traffic and get the gear, flaps and brakes ready before you reach the runway.

Built on the [rust_tabletop](https://github.com/tgonzalez89/rust_tabletop) engine.

## Play

```sh
cargo run --release -p glide-path-app              # terminal
cargo run --release -p glide-path-app -- --ui bevy  # window (work in progress)
```

- 15 scenarios, from a tutorial to legendary approaches, with modules such as Fuel, Trainee,
  Crosswind, Icy Runway, System Faults, Engine Out and a Timer.
- Fly at one computer (hot-seat or with a computer pilot), or host and join games over the
  network.
- Save and continue games; computer pilots can take over a seat.

The rules are in [docs/rules.md](docs/rules.md) and the design in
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
