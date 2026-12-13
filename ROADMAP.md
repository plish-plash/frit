# Silica Roadmap

Silica is a small, retained-mode GUI library for native desktop apps that can also be embedded in a game engine. It deliberately covers less than Qt or GTK, and in exchange it enforces good UI practice. See [DESIGN.md](DESIGN.md) for the principles and the visual design language, and [ARCHITECTURE.md](ARCHITECTURE.md) for how the parts work.

This file has a short history of the work done so far, and the open items, by category. The git history has the details of each change.

---

## History

**Phase 0: Housekeeping.** The game engine moved to its own repository, so this one holds only the GUI library and its API can change freely. CI checks formatting, clippy and tests on Linux, Windows and macOS, and that the core crates build for the web.

**Phase 1: Writing down the design.** DESIGN.md and ARCHITECTURE.md, crate-level docs, a doc comment on every public item (enforced with `missing_docs` and `cargo doc -D warnings`), the theme format's documentation, and documented examples.

**Phase 2: Testability.** Theme data moved into `silica-theme`, with no GPU types, so a `Gui` can be built in tests without a device, and `silica-asset` became a general loader. Unit tests cover layout, input dispatch, deferred events and tree operations. Visual behavior is checked by running the examples, not with snapshot tests.

**Phase 3: Correctness fixes.** Scrolling and clipping in hit-testing, nested scroll areas, dangling ids after deleting nodes, popups, lost redraw requests, grid row heights, remainder pixels from `grow`, and other known bugs, each with a regression test.

**Phase 3.5: Layout consistency.** One set of rules for both layout passes: a size limit type in which each axis is a number or unbounded, children that grow measured after the others, one visibility field, alignment from the parent with a per-child override, and a defined policy for content that doesn't fit.

**Phase 4: Foundations.** The models every widget depends on, settled while there were few widgets: typed events and handles with one app state value, the invalidation model, pointer capture and activation on release, the wheel and double clicks, HiDPI in integer physical pixels, focus and keyboard operation of every widget, AccessKit with required accessible names, single- and multi-line text fields with IME and undo, and the embedding API (a borrowed device, prepare and render steps, built-in themes, and the `embed` example).

**Phase 5: Theme redesign.** Themes became data: typed color, surface, visual, metric and font roles that fall back along their names, template images painted in each look's colors, an atlas tool that generates the built-in themes from SVG sources, surfaces instead of colors and borders on nodes, metrics instead of constants in widgets, light and dark variants switched at runtime, theme extensions and role sets for apps' own roles, and system fonts behind a cargo feature. The built-in themes were redrawn in the visual design language, meet WCAG contrast ratios, and use Inter. The `custom_widget` example became the custom widget guide.

**Phase 6: Widget set.** Builders shared through traits, segmented controls (replacing radio and toggle buttons), a tab view that switches pages itself, spin boxes, progress bars, group boxes, list views (rows or a grid, single or multiple selection), splitters, icons and pictures, and password fields.

**Phase 6.5: API consistency.** Spacing roles and style lengths in grid units, so app layouts have no pixel lengths; check boxes that own their label; forms that label each control with its name; an enabled state for every node, inherited and applied by `Gui`; button kinds in the handle's type; setters for everything apps can read; choices that return the app's own values; one way to give a number; and consistent names for selection by index.

**Phase 7: Desktop application features.** Popups on surfaces of their own, placed against anchors; `silica-app`, the API apps are written against, with two backends: `silica-winit`, cross-platform, and `silica-wayland`, native on Linux, with windows, `xdg_popup`s, the clipboard and primary selection, input methods, fractional scaling, desktop protocols, layer-shell and session-lock surfaces, and client-side decorations drawn by silica. Then commands, action bars instead of a menu bar, split buttons, context menus, command roles, modal dialogs, native file dialogs, widget timers, and drag and drop, inside a window and, on Wayland, with other apps.

**Phase 7.5: API cleanup.** Builders that only place a node, with containers built by their layout; one host protocol (`HostCapabilities` and `HostRequest`); the per-node tables in one place; input dispatch split into stages; and `DragData` names.

**Phase 8: Linux desktop integration** (in progress). Icons moved out of the atlas into SVGs, with an `IconProvider` that hosts put in front of the theme, and `silica-wayland` gives every window the user's freedesktop icon theme, followed when it changes.

**Since then:** tooltips; parley for text layout and editing, with silica's own glyph rasterizer and atlas; scrollbars shown only while content doesn't fit; a better slider; the input method told about password fields, and password text cleared from memory; color SVG pictures, and pictures named from the icon theme; a context menu for text fields; the app action bar at the start of the title bar; rows whose children shrink to fit, with ellipsized labels, squeezed tabs and dropdowns, and breadcrumbs that drop the items that don't fit into a menu.

---

## Open items

### Borders and padding (in progress)

DESIGN.md (Surfaces and borders) and ARCHITECTURE.md (Style and layout, Borders and padding, and the decision log) already describe both items.

- [ ] Splitters: a divider as thin as a separator, without the handle, grabbed in a zone over the panes that takes the pointer before them (a node over the panes, after them in tree order), which shows its hover look; and a panel frame around the splitter. The `splitter.width` metric and the `splitter.handle` visuals give way to a metric for the width of the zone on each side of the line and a visual for the zone.
- [ ] Merging borders: the node kinds and the structural pass in `Gui` that sets borders and padding before measuring; each side of a node's border set on its own, and nine-slices drawn without some sides; spacing beside lines and regions in `silica-layout`; frames for scroll areas, list views and multi-line text fields, padding for a scroll area's content, and tabs and group box titles inset along merged sides. Then remove `LayoutBuilder::padding` and the padding apps write, and `app_actions.padding` if the window's own padding covers it, and update the examples, the README, CLAUDE.md, the widgets' docs and the theme format.

### Linux desktop integration

Behind the `system` feature of `silica-theme`, or in `silica-wayland`, so embedded apps never touch the system.

- [ ] System themes: find installed themes in the standard data directories (system-wide and per-user), so users can install custom themes. Decide the directory layout and how themes are named.
- [ ] A per-user setting, shared by all silica apps, for the chosen theme, and a way to change it (a small settings app or a command-line tool). Apps switch at runtime when it changes.
- [ ] Desktop preferences from the XDG desktop portal (accent color, contrast), applied on top of the system theme and followed at runtime, as the light or dark preference already is.
- [ ] Use the desktop's configured UI font (through fontconfig) when the system theme asks for the system font.
- [ ] A theme authoring guide, and a tool that checks a theme defines every built-in role, so theme authors find mistakes before users do.

### Theming

- [ ] Review the visual design language, and the built-in themes against it, once borders merge. For example, a list row's horizontal padding (`list.row_padding`, 8) could equal `panel.padding` (16), so that the rows' content lines up with the content around the list, such as a breadcrumbs bar above it.
- [ ] High contrast themes, as a variant beside light and dark.
- [ ] An app that declares no role set draws nothing, with a warning, for a role the theme lacks, so a missing role can still reach the running UI. Consider requiring a role set, for example from the backends' `run`.
- [ ] COLRv1 color glyphs with gradients are drawn in the average color of their stops.

### Widgets

- [ ] Tree view. Complex, and not needed for typical small tools.
- [ ] Table. Complex, and not needed for typical small tools.
- [ ] A progress bar for a task of unknown length, which moves to show that work is going on. Widget timers now exist.
- [ ] A "…" menu for action bars: the commands that don't fit in a toolbar or a list's selection action bar go into a menu at its end, rather than overflowing. Each command button would be `Shrink::Drop`, the last first (or by a priority the app gives a command), with a `Shrink::DropIndicator` button at the end that opens a `PopupMenu` of the dropped commands, as breadcrumbs do. Before dropping, a labeled command button could first become icon-only, if its command has an icon. Command buttons are never squeezed: a command's name is shown whole or not at all.
- [ ] The whole text of an ellipsized label as its tooltip while it is shortened, which needs a tooltip that comes from a widget's state rather than `Gui::set_tooltip`.
- [ ] A way to show a password field's text, such as a button beside it that reveals it. While it is revealed, assistive technology should see a `TextInput` rather than a `PasswordInput`.
- [ ] Rich text: underline and strikethrough spans, and inline boxes (icons in text).

### Interaction

- [ ] Drag icons. Nothing follows the pointer during a drag but the cursor, so it doesn't show what is dragged, or how many items. A drag could carry a small picture of its source (a row's content, or a count for several items), drawn by the GUI itself inside its window and given to the compositor as the drag's icon surface in `silica-wayland`.
- [ ] Keyboard mnemonics: Alt and an underlined letter activates a button, a command in an action bar or the control a form label belongs to, as on Windows and Linux desktops, with the underline shown only while Alt is held.
- [ ] A command palette: a search field over every command in the window, with their shortcuts, for apps with more commands than their action bars and context menus show. The first apps built with silica likely won't need one.
- [ ] State synchronization. Each handler updates the app's state and then every widget that shows it, by hand: in the `settings` example, every control's handler also sets the status label. That is the model of GTK and Qt, and it works, but it is the largest ergonomic cost compared with reactive Rust toolkits (iced, Xilem, Slint, Floem). Consider something small that fits the retained tree, such as a value in the app's state that several widgets observe, or record in the decision log why silica doesn't.

### Applications and backends

- [ ] Timers in the shared app API (`AppContext`), for apps rather than widgets. Only `silica-wayland` has them (`Wayland::add_timer`); the `messages` example ticks its stopwatch from a thread.
- [ ] Remember window size and position between runs.
- [ ] `silica-wayland`: move to zbus 6 once `accesskit_unix` does, so that apps don't build two versions of zbus. zbus 6 has no blocking API, so the settings portal (`portal.rs`) and the file chooser (`file_chooser.rs`) move to its async API, run with `zbus::block_on` on the threads they already have; their signal streams need a small `poll_fn` helper for `next`, since zbus re-exports `futures_core` but not `StreamExt`. Its features are `default-rt` and `proxy`, and `zvariant`'s types are at the crate root (`OwnedVariant`, `Variant`, `OwnedObjectPath`).
- [ ] `silica-wayland`: input from more than one seat. Input from every seat reaches the GUIs, but grabs, selections and activation tokens use the latest seat's.
- [ ] `silica-wayland`: outputs connected while the session is locked get no lock surface.
- [ ] `silica-wayland`: the transparent parts of a transparent layer surface still take pointer input; give the surface an input region of its drawn parts.
- [ ] `silica-wayland`: text fields in popup surfaces report their area to the input method in the window's coordinates (harmless until a popup has a text field).
- [ ] Client-side decorations: an inactive-window look, and a decision on shadows. With client-side decorations the compositor draws no shadow, so framed windows have none; a shadow outside the window geometry would show which window is on top, as DESIGN.md leaves to the compositor.

### Untested

These work in principle, but haven't been tried where they matter.

- [ ] `silica-wayland`: input methods (headless sway has none), `xdg-foreign` parenting, toplevel icons, and maximizing and the window menu from the client-side title bar (sway offers neither).
- [ ] A popup opened from a popup that has a surface of its own. Menus have no submenus, and nothing else opens one yet.
- [ ] `silica-winit`: file dialogs on Windows and macOS, and files dropped on the window under X11.

### Performance

- [ ] Virtualize the list view, so that only the rows in view have nodes. Long lists are legitimate where the order means something (logs, message history, file manager folders), but the list view builds every row. Do it with the next item, once a benchmark of a long list shows where the simple version gets slow.
- [ ] Lay out only dirty subtrees instead of the whole tree, measured against a benchmark of a long list or a large table. A node's measured size can be reused while it and its descendants are unchanged and it is offered the same size limit. Until then, laying out the whole tree is cheap for the trees silica builds: a `TextLayout` keeps its shaped text, so laying out an unchanged label again only breaks its lines, and not even that if its width is the same. `Gui::request_layout` already takes the node, so callers won't change. A squeezed node is measured twice in every pass, at its natural size and then in less space, so a cache of one size per node would miss both times: keep both, and the outputs a measure leaves in the subtree (`Area::dropped`, the squeezed sizes).
- [ ] Send assistive technology only the parts of the accessibility tree that changed, rather than the whole tree after each frame.

---

## Non-goals

See DESIGN.md, Scope. In short: no imitation of native widget appearance, no CSS-like styling, no absolute positioning, no animation framework, no rich text editing beyond multi-line plain text with attributes, and no mobile platforms. The web isn't a supported target, but the core crates are kept buildable for it.
