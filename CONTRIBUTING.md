# Contributing to frit

Contributions are welcome: bug reports, fixes, documentation, widgets, and trying frit on a platform or desktop it hasn't been tried on ([issue #13](https://github.com/plish-plash/frit/issues/13) lists those).

## Design principles

Frit enforces good UI practice at the cost of generality, so it says no to some things that other toolkits allow. Before adding or changing a feature, read [DESIGN.md](DESIGN.md), which has the principles and the reason for each.

**The principles are open to discussion, and they can change.** If one of them seems wrong, or gets in the way of something an app needs, open an issue that says which one, and what it prevents. A real interface that frit makes hard to build is the best argument.

**A contribution that goes against the principles has to say so, and why.** One that does without an explanation won't be accepted, however well it is made. If we agree to change a principle, the same pull request changes DESIGN.md.

Two more rules follow from what frit is for:

- `frit` and the crates it depends on never read from the system (theme directories, desktop settings, system fonts) unless the host opts in with a cargo feature, so that an embedded app stays self-contained. The backends, `frit-winit` and `frit-wayland`, can.
- Nothing in the repository is for one particular app.

## Proposing a change

Work is tracked in the [GitHub issues](https://github.com/plish-plash/frit/issues). Small fixes can go straight to a pull request. For anything larger, such as a new widget or a change to a public API, open an issue first, so that the design is settled before you spend time on the code.

[ARCHITECTURE.md](ARCHITECTURE.md) describes how the parts work. Its [decision log](ARCHITECTURE.md#decision-log) says why they work that way, and what was tried or ruled out, so look there before changing how something is done.

## Building and checking

Frit needs Rust 1.96 or newer. On Linux, `frit-wayland` also needs the development files of libxkbcommon (`libxkbcommon-dev` on Debian and Ubuntu, `libxkbcommon-devel` on Fedora, `libxkbcommon` on Arch).

Formatting needs nightly rustfmt, because `rustfmt.toml` uses options that the stable one refuses:

```sh
rustup toolchain install nightly --component rustfmt
cargo +nightly fmt
```

CI runs these too, and allows no warnings:

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

It also checks each crate on its own, since building the whole workspace can hide a cargo feature that a crate uses but doesn't enable, and checks that the core crates still build for the web:

```sh
cargo check -p frit --all-targets    # for each crate you changed
cargo check --target wasm32-unknown-unknown -p frit-color -p frit-layout -p frit-wgpu -p frit-asset -p frit-theme -p frit -p frit-markdown
```

The unit tests need no GPU and no window. Add tests for what you change where they can cover it: most of `frit`'s are in `frit/src/tests`, and build a `Gui`, send it input and check what happened.

## Trying changes to input, layout and drawing

The tests don't see what is drawn, so after a change to input, layout or drawing, run the examples that use it, and say in the pull request what you tried. `gallery` shows most widgets. Try both themes (`FRIT_THEME=light` and `FRIT_THEME=dark`), the keyboard as well as the pointer, and a display scale such as 1.5.

On Linux, [tools/headless](tools/headless/README.md) runs the examples in a sway of their own, without touching your desktop. It can send clicks, drags and keys, change the scale, take screenshots, and print the accessibility tree that screen readers see. If a change alters the pictures in the README, take them again with `tools/headless/screenshots.sh`.

## Widgets and themes

- A new widget has a builder, an accessible name, and full keyboard support. The [custom_widget example](frit-winit/examples/custom_widget.rs) is the guide to writing one. Built-in widgets use only `Gui`'s public API, so that a custom widget can do whatever they do.
- Colors, sizes and spacing come from the theme's roles, never from literal values.
- The built-in themes' atlas and `config.yaml` files are generated. Edit the sources in `frit-theme/themes/source`, then run `cargo run -p frit-atlas -- frit-theme/themes/source/themes.yaml`.

## Documentation

- Every public item has a doc comment that says what it means and what its contract is: units, panics, what `None` means.
- DESIGN.md and ARCHITECTURE.md describe the design as it is, so a change to the design changes them too. Plans go in the issues, not in those files.
- The theme file format is documented in [frit-theme/src/format.md](frit-theme/src/format.md), which changes with the config structs in `frit-theme/src/lib.rs`.
