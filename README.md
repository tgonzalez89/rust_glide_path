# rust_glide_path

Glide Path, a cooperative dice-placement landing game for two players, built on the
[rust_tabletop](https://github.com/tgonzalez89/rust_tabletop) engine.

Work in progress.

## Development

The engine is developed alongside the game: [.cargo/config.toml](.cargo/config.toml) points the
`tabletop-*` dependencies at a `rust_tabletop` checkout next to this one (`../rust_tabletop`).
Remove its `[patch]` section to build against the git repository instead.

```sh
cargo build
cargo test-all
cargo lint
cargo fmt --all
```
