# Frit

Frit is a retained-mode GUI library in Rust for native desktop apps, built on wgpu and parley. It runs on Windows, macOS and Linux, has a native Wayland backend for apps that belong on the Linux desktop, and can be embedded in a host that owns the window and the render loop, such as a game engine.

<img src="https://raw.githubusercontent.com/plish-plash/frit/main/docs/screenshots/gallery-light.png" width="711" alt="The gallery example in the light theme: buttons, some colored by what they do, choices and values in labeled forms, and a line of text that says what the last control did.">

Frit is developed on Linux, and all the `frit-winit` examples work on Windows. On macOS, CI builds it and runs its unit tests, but the examples haven't been tried there yet: [reports are welcome](https://github.com/plish-plash/frit/issues/13).

## Good practice, enforced

Most toolkits make every kind of interface possible and leave good design to the app. Frit covers less than Qt or GTK, and in exchange it **enforces good UI practice at the cost of generality**: where there is a well-established right way to build an interface, the right way is the easy one, and the alternatives are hard or impossible. Mistakes are caught by the compiler where possible, and otherwise when a theme loads. The few that only show in a running app, such as using a theme role it didn't declare, panic the first time, in every theme, so they are found in development.

- **Meaning, not appearance.** UI code names what things are (`button.delete`, `panel`, `font.heading`, `spacing.related`), and the theme decides how they look. There are no colors, borders or pixel lengths in layouts, so every app follows the theme, light or dark, and stays on its grid. Apps that need roles of their own add them with a theme extension, checked when the app starts.
- **Accessible and keyboard-operable by construction.** Every control's accessible name is a required parameter of its builder, and a form shows that name as the control's label, so it is written once. Every widget can be focused and used from the keyboard, and exposed to screen readers through AccessKit. A drag is never the only way to do something: drag sources and drop targets name the command that does the same.
- **Desktop conventions built in.** Buttons activate on release, Escape closes popups and dialogs, Enter triggers the default button, and a destructive action can't be the default. A check box's label is part of it, a choice of a few options is a segmented control, and toggled is never shown by looking pressed.
- **No menu bar.** Actions are commands, defined once with a name, icon, shortcut and enabled state, and offered where their objects are: in a list's action bar, in a short app action bar in the title bar, in split buttons for variations of one action, and in context menus that repeat what is offered elsewhere.
- **Layout by constraints.** Rows, columns, stacks and grids, with no absolute positioning. Layout runs in whole physical pixels, so edges stay sharp at every display scale, and rows that don't fit shrink in ways the app chooses (squeezing tabs, dropping breadcrumbs into a menu).
- **State flows one way.** Handlers change the app's state, and widgets follow it with functions that say what to show, so nothing on screen is forgotten when a value changes. The state is the app's own plain types: there are no observable values to wrap it in, and no view to rebuild.
- **Deferred, typed events.** Widgets never call app code while input is dispatched: typed handlers are queued and run afterwards, with access to the whole GUI and the app's state. The app holds typed handles to widgets, never references.

<img src="https://raw.githubusercontent.com/plish-plash/frit/main/docs/screenshots/gallery-dark.png" width="711" alt="The gallery's Lists page in the dark theme: a tree of the planets, breadcrumbs, and a table of Jupiter's moons with one selected, which enables the Copy button above it.">

The reasoning behind each rule, and the visual guidelines every theme follows, are in [DESIGN.md](https://github.com/plish-plash/frit/blob/main/DESIGN.md), and the built-in themes' own visual language is in [frit-theme/themes/DESIGN.md](https://github.com/plish-plash/frit/blob/main/frit-theme/themes/DESIGN.md).

## Getting started

An app needs `frit`, the GUI itself, and the backend that opens its windows: `frit-winit`, or `frit-wayland` for apps that should feel native on Linux.

```sh
cargo add frit frit-winit
```

Building `frit-wayland` needs the development files of libxkbcommon: `libxkbcommon-dev` on Debian and Ubuntu, `libxkbcommon-devel` on Fedora, `libxkbcommon` on Arch. `frit-winit` needs nothing installed to build. Frit needs Rust 1.96 or newer.

## A small example

```rust
use frit::*;
use frit_winit::WindowOptions;

#[derive(Default)]
struct Profile {
    name: String,
    public: bool,
}

fn main() {
    frit_winit::run(WindowOptions::new("Profile"), Themes::built_in(), Profile::default(), |gui| {
        // Controls take their name as a parameter: the form shows it as the label, and screen readers read it.
        let name = TextField::builder("Display name")
            .build(gui, |mut context, text| context.app::<Profile>().name = text);
        // A check box's label is part of it: clicking the label toggles it.
        let public = Button::checkbox_builder("Show my profile to everyone")
            .build(gui, |mut context, on| context.app::<Profile>().public = on);
        // An action is a command, defined once; its buttons, menu items and shortcut follow it. This one follows the
        // app's state in turn: it is enabled while there is a name to save.
        let save = Command::builder("Save")
            .shortcut(Shortcut::new(Modifiers::COMMAND, Key::S))
            .enabled_if(|_, profile: &Profile| !profile.name.is_empty())
            .build(gui, |mut context| println!("Saved {}", context.app::<Profile>().name));
        let save = Button::command_builder(save).build(gui);
        gui.set_default_button(Some(save));
        // The theme spaces the form and pads the window: an app never writes a length in pixels.
        Form::builder().row(name).unlabeled(public).unlabeled(save).build(gui).into()
    });
}
```

The window is sized to fit its content, follows the system's light or dark preference, and the whole form works from the keyboard and with a screen reader.

## Crates

| Crate | What it is |
|---|---|
| `frit` | The widget tree, layout, input, focus, events, accessibility, rendering and the built-in widgets. Every app uses it, with a backend that gives it a window, and embedded hosts use it directly. |
| `frit-theme` | Themes as data: typed roles, the theme file format, extensions, and the built-in light and dark themes. |
| `frit-app` | The API desktop apps are written against, shared by both backends, which re-export what apps use of it. |
| `frit-winit` | The cross-platform backend, on winit: one window, with popups and dialogs inside it. |
| `frit-wayland` | The native Linux backend: several windows, menus and dropdowns that extend past the window, dialogs and file dialogs, drag and drop with other apps, client-side decorations, the user's icon theme, and layer-shell and session-lock surfaces for panels and lock screens. |
| `frit-markdown` | A widget that shows Markdown, for messages, help and files, and for answers that arrive piece by piece. |
| `frit-color` | Linear and gamma-encoded color types with flexible deserialization, usable on their own. |
| `frit-layout`, `frit-wgpu`, `frit-asset` | Internal: the layout engine, GPU helpers and asset loading underneath. `frit` re-exports what apps and hosts need from them. |

The crates `frit` depends on never read from the system (theme directories, desktop settings, system fonts) unless the host opts in with a cargo feature, so an embedded app stays self-contained. The core crates also build for the web, although no web host is provided.

On Wayland, `frit-wayland` can draw a window's title bar, which holds the app's main actions, and its menus can extend past the window:

<img src="https://raw.githubusercontent.com/plish-plash/frit/main/docs/screenshots/windows.png" width="540" alt="The windows example on Wayland: a window with a title bar that frit draws, holding the app's action buttons, and a list of files whose context menu extends past the window's edge.">

## Running the examples

```sh
cargo run -p frit-winit --example gallery         # a showcase of the built-in widgets
cargo run -p frit-winit --example settings        # a preferences window, as an app would build one
cargo run -p frit-winit --example table           # a table of files, sorted and resized by its headings, or shown as rows or a grid, with a details pane that follows the window's shape
cargo run -p frit-winit --example tree            # trees: folders read as they are expanded, and an outline to rearrange
cargo run -p frit-winit --example list            # a log of 100,000 messages, which can be dragged into notes below it
cargo run -p frit-winit --example feed            # a conversation of thousands of messages, with answers that arrive word by word
cargo run -p frit-winit --example text            # a scroll area with long text; open or drop a text file to show it
cargo run -p frit-winit --example icons           # the built-in icons on buttons, and pictures
cargo run -p frit-winit --example messages        # a stopwatch ticked by messages from another thread
cargo run -p frit-winit --example embed           # a host with its own loop and scene, embedding the GUI
cargo run -p frit-winit --example image           # an image viewer, to zoom and move in a PNG or SVG file
cargo run -p frit-winit --example canvas          # a 3D model drawn with wgpu, to turn, zoom and click
cargo run -p frit-winit --example custom_widget   # how to write a widget of your own, step by step
```

The widget for Markdown has an example of its own:

```sh
cargo run -p frit-markdown --example markdown   # an editor of Markdown, with what it shows beside it
```

On Linux, the Wayland backend has examples of its own:

```sh
cargo run -p frit-wayland --example windows   # several windows, menus past the window, dialogs, file dialogs, drag and drop, files on the clipboard
cargo run -p frit-wayland --example panel     # a layer-shell panel on each output, with a notification bubble
```

Set `FRIT_THEME=light` or `FRIT_THEME=dark` to run any example in one theme only.

## Documentation

- [DESIGN.md](https://github.com/plish-plash/frit/blob/main/DESIGN.md): what frit is for, the principles it enforces, and the visual guidelines.
- [frit-theme/themes/DESIGN.md](https://github.com/plish-plash/frit/blob/main/frit-theme/themes/DESIGN.md): the built-in themes' visual language.
- [ARCHITECTURE.md](https://github.com/plish-plash/frit/blob/main/ARCHITECTURE.md): how the parts work, the contracts for widgets and hosts, and the decision log.
- [GitHub issues](https://github.com/plish-plash/frit/issues): planned work, and what hasn't been tested yet.
- The API documentation: [docs.rs/frit](https://docs.rs/frit), or `cargo doc --workspace --no-deps --open` for every crate. The theme file format is in the docs of `frit_theme::Theme` ([source](https://github.com/plish-plash/frit/blob/main/frit-theme/src/format.md)).

## Contributing

Contributions are welcome, and so is discussion of frit's design principles. [CONTRIBUTING.md](https://github.com/plish-plash/frit/blob/main/CONTRIBUTING.md) says how to propose a change, which checks to run, and how to test input, layout and drawing.

## License

Frit is under the [MIT license](https://github.com/plish-plash/frit/blob/main/LICENSE). The built-in themes embed the [Inter](https://rsms.me/inter/) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) fonts, which are under the [SIL Open Font License](https://github.com/plish-plash/frit/blob/main/frit-theme/themes/Inter-OFL.txt): an app that uses them must come with that license's text and copyright notice, for example among its own third-party licenses.
