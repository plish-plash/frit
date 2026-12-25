# Frit Design

This document describes what frit is for, the principles it enforces, and the visual guidelines every theme follows. How the parts work, and the decision log for both documents, are in [ARCHITECTURE.md](ARCHITECTURE.md), and the work that remains is in the [GitHub issues](https://github.com/plish-plash/frit/issues).

## Purpose

Frit is a retained-mode GUI library for building native desktop applications in Rust. Its scope is much smaller than Qt or GTK. It can also be embedded in a host application that owns the window and the render loop, such as a game engine. A longer-term aim is for frit to work as a toolkit for Linux desktop applications that follow the user's system theme.

Frit's distinguishing trait is that it **enforces good UI practice**. Where there is a well-established right way to build an interface, frit makes that way the easy one and makes the alternatives hard or impossible. It accepts not being fully general-purpose in exchange.

## Scope

**Targets:** Windows, macOS and Linux desktops, either as standalone applications (written against `frit-app`, on one of its desktop backends) or embedded in a host that already owns a window and a wgpu device.

**Non-goals:**

- CSS-like styling or arbitrary per-widget appearance. Appearance comes from themes (see [Visual guidelines](#visual-guidelines) and [ARCHITECTURE.md, Theming](ARCHITECTURE.md#theming)).
- Absolute positioning in layouts.
- An animation framework. Simple state transitions (hover, press) are in scope.
- Rich text editing beyond multi-line plain text with attributes.
- Mobile platforms.
- Imitating the native appearance of other toolkits (Windows, macOS, GTK). Frit themes can follow system preferences such as dark mode and the accent color, but frit draws its own widgets.
- **The web, as a supported target.** However, the core crates (`frit-color`, `frit-layout`, `frit-wgpu`, `frit-asset`, `frit-theme` without its `system` feature, and `frit`) are kept compatible with `wasm32-unknown-unknown`, and CI checks that they build for it. A web host is not provided. See the [decision log](ARCHITECTURE.md#decision-log) for what this costs.

---

## Design principles

Each principle says what is enforced and why. [ARCHITECTURE.md](ARCHITECTURE.md) describes how.

### 1. Meaning over appearance
Code that builds the UI says what things *are*, never what they look like. Colors, visuals, fonts and sizes are named by their role (`background`, `accent`, `button.delete`, `status.warning`), and the theme decides how each role looks.

**Chrome is semantic; content is data.** The interface itself (panels, buttons, text, borders) uses roles only. A literal color may appear in the API only where the color *is* the content: an image, a swatch showing a color the user picked, a series in a chart of user data.

*Why:* apps look consistent, every theme (light, dark, high contrast) works everywhere, and the interface communicates intent rather than decoration.

### 2. Themes own appearance; apps extend themes
No theme can predict every role an application needs. Instead of letting apps bypass the theme, frit lets apps **extend** it: an app ships a small theme extension that defines its own roles (`status.warning`, `chess.square.dark`), with values for each kind of base theme. UI code still uses roles only, and the app still controls its own appearance.

Theme metrics (minimum sizes, padding, font sizes) also live in the theme. Widgets contain no appearance constants, and app layouts are spaced with metric roles named by what each space separates (`spacing.related`, `spacing.section`), never in pixels, and size what they need to in the theme's grid units. The padding inside a window or a panel belongs to the container, not to the app (see [Surfaces and borders](#surfaces-and-borders)).

### 3. Catch mistakes early
A mistake should be caught at the earliest possible point, in this order of preference:

1. **At compile time.** This is the default. Typed handles, typed events, typed roles, and builders whose required inputs are parameters of `build`.
2. **At load time**, for things that are data and so can't be checked by the compiler, such as theme files. Loading fails with a clear error naming what is missing.
3. **Never during interaction or drawing.** No user mistake should cause a panic or silent misbehavior while the UI is running.

The limit is ergonomics: compile-time checking must not make the API cumbersome or prevent apps from using their own types. Where frit accepts a run-time check for this reason, it is listed in the [decision log](ARCHITECTURE.md#decision-log).

### 4. Layout by constraints, never by coordinates
Widgets are placed by containers using direction, alignment, gap, grow and minimum and maximum sizes. There is no absolute positioning.

*Why:* layouts adapt to window size, translated text, font size and display scale.

### 5. Retained tree, typed handles
The app builds a tree of nodes and changes it through typed handles (`WidgetId<T>`). It never holds references to widgets.

*Why:* this avoids conflicts with Rust's borrow rules, and slotmap keys are versioned, so a handle to a deleted widget is detected instead of pointing at a new one.

### 6. Deferred side effects
Widget callbacks never run while input is being dispatched. They are queued and run afterwards, with mutable access to the GUI and to application state.

*Why:* the tree is never changed while it is being traversed, and callbacks can freely change any part of the UI.

**State flows one way.** Callbacks change the app's state, and widgets follow it with functions that say what to show, given the state. A callback doesn't have to know everything that shows what it changed, so nothing can be forgotten. An app may still set widgets itself, where that is simpler.

### 7. Everything works from the keyboard
Every interactive widget can be focused and operated without a pointer. Tab order follows tree order, so it always matches the visual order of the layout.

**A drag is never the only way to do something.** Whatever can be dragged or dropped can also be done with a command or with copy and paste: dropping files on a list is also its Paste command, and dragging items into a text field is also copying and pasting them. The API enforces it: a drag source and a drop target each name the command that does the same, and work only while it is enabled.

### 8. Accessible by default
Every widget exposes its role, name, state and actions to assistive technology (through AccessKit). Where a widget would otherwise have no accessible name (an icon-only button, for example), the builder requires one. Buttons and check boxes are named by their labels, and a button without one (a button with an icon as its content) takes a name when its builder is created, as sliders and dropdowns do. The compiler checks it: the name is a required parameter. A control's name is written once: a form shows it as the control's label, rather than the app writing the label's text again beside it.

### 9. Platform conventions win
Frit follows established desktop behavior rather than inventing its own:

- Buttons activate on pointer **release** inside the widget, so dragging off cancels.
- Escape closes popups and dialogs. Enter triggers the default action.
- A button with a text label that opens a popup, a dropdown's list or a popover, has an arrow after it. A name that ends in "…" says that the action asks for something first.
- Destructive actions use a distinct role (`button.delete`) and are never the default action of a dialog.
- Interactive widgets have a theme-defined minimum size, so they are easy to hit.
- What is read rather than operated (a message, a page of help, a dialog's text) can be selected and copied, as one text however it is laid out. The names of controls can't, so that a drag over a window's controls selects nothing by accident.
- A check box's label is part of it: clicking the label toggles it, as clicking the box does.
- Forms line up their controls in a column, with the labels in the column before them. Clicking a form's label focuses its control. Buttons that reset a setting to its default are in a column of their own at the form's end, not after each control, where rows of different lengths would scatter them. What a row says about its setting, such as that it is the default, goes beside its button.

### 10. Resolution independence
All sizes that apps and themes write are in units independent of the display: styles in the theme's grid units, and metrics and font sizes in logical pixels. Frit applies the display scale factor, and lays out and draws in whole physical pixels, so edges stay sharp at every scale. See [ARCHITECTURE.md, Units and scaling](ARCHITECTURE.md#units-and-scaling).

### 11. Platform-agnostic core
`frit` doesn't depend on a windowing library. Input arrives through small traits, rendering uses wgpu, and the desktop backends are just hosts like any other.

*Why:* frit can be embedded in a host that owns the window, such as a game engine. This also keeps the core crates usable on the web.

### 12. Actions where their objects are
An action is offered next to what it acts on, not collected somewhere else. There is **no menu bar**.

- **Actions on items** go on the items (a row's own buttons) or, for whatever is selected, in the **list action bar** along the top of the view it belongs to, as a text editor's formatting tools sit above the text. These commands are enabled while something is selected, so the bar shows what can be done with a selection before there is one, and the view doesn't move when it changes.
- **Actions on a list**, such as pasting into it or adding an item, come after those in the same bar, with more space between the two groups than between the buttons in them. They don't need a selection. Commands are grouped by spacing only: joined segments are for choices, so a row of joined buttons always shows a state and never runs commands.
- **App-wide actions** (New, Open, Save) go in the **app action bar** in the title bar, which holds only a few: the most common actions, not every one. Space there is scarce, so its buttons may be icons alone; users can learn a few icons, though not a long toolbar of them. The command's name is still its accessible name (and its tooltip, with its shortcut).
- **Variations of one action** (Save, Save As, Export) share a **split button**: the button does the common one, and its arrow lists the rest. A split button isn't a container for a category of unrelated actions.
- **What doesn't fit** in an action bar goes into the menu of a "…" button at its end, the last items first, so the most important action comes first. That menu is for lack of space, not a place to put actions.
- **Context menus** are a shortcut for the pointer and the keyboard's Menu key, never the only way to an action: what they offer is also on the item or in an action bar. Menus are one level deep, without submenus.
- **An action may ask for what it needs.** Renaming needs a name, and going to a line needs its number. That is still one action, offered like any other, and its command opens a small form next to what it acts on, with one button that does it. Its name ends in "…" where it is offered, since choosing it does nothing yet. A form is a few controls; an action that needs more, or a decision the user must make before going on, is a dialog.
- **Settings aren't actions.** Something that is on or off, or a choice, is a control where it can easily be discovered, near what it affects: in a panel beside the content, behind a button on the view it changes (a view options button whose popover holds the controls), or in the preferences if it affects the whole app. It is never an item to toggle in a menu, and settings are never nested: a popover doesn't lead to another.
- **Every action is a command,** defined once with its name, icon, shortcut and whether it is enabled, and every control that offers it (a button, a split button's list, a context menu) shows that one definition.

*Why:* a menu bar costs nothing to add to, so it collects every action that wasn't given a place, in categories that mean little past File and Edit, where users rarely look. Without one, each action needs a deliberate place, and the place shows what it acts on. Long toolbars of unfamiliar icons are no answer either, which is why the app action bar is short.

### 13. Small scope, done properly
It's better to have fewer widgets that are complete (keyboard, accessibility, display scaling, theming, tests) than many that are partial.

---

## Visual guidelines

Frit doesn't prescribe how things look: themes do. It prescribes what the look must say. The guidelines below hold for every theme. Frit enforces them where that is cheap (the roles a theme must define, the shapes widgets draw, and where borders and padding go), and the rest are best practice for theme authors, not load errors. The built-in themes' own visual language, one way of following them, is in [frit-theme/themes/DESIGN.md](frit-theme/themes/DESIGN.md).

### Visuals imply function
**Anything that interacts like a button looks like a button.** A theme chooses the cues that mark something as interactive (raised edges, rounded corners, a fill of its own, or several of them), and every button-like widget has them: buttons, check boxes, dropdown buttons, segmented controls, inactive tabs, and slider and scrollbar handles.

**Anything that isn't interactive never looks like it is.** This is the stronger rule. Nothing that isn't interactive has all of a theme's cues for buttons: a badge or a status tag is drawn like a panel, not like a button, and a group box's title is a heading, not a box joined to its panel, which would look like a tab.

**One kind, one look.** Widgets that work alike look alike. The segments of a segmented control and the parts of a split button are buttons joined together, tabs are buttons, and a command's role draws the buttons' look in another color. A theme decides how a button looks, but not that a segment looks different from one.

**Fields look like fields.** What the user types into (text fields, spin boxes, multi-line text) has a look of its own, the same for all of them, and different from a button's.

Some interactive things may be plain (list rows, menu items), because their context makes clear that they can be clicked. They still show hover and press.

### Containers are flat
The window is calm, and its controls stand out from it. Containers (the window, panels, popups, menus and the frames of regions) are a fill and a border, with no relief and no shadow. A theme that gives things depth gives it only to controls, raised or inset, so depth always means interaction. A container is set apart from what is around it by its border, and a popup from what it covers in the same way.

**Containers have square corners.** Their borders merge with the borders they reach and they share lines with their neighbors (see [Surfaces and borders](#surfaces-and-borders)), which rounded corners couldn't do, and rounded corners are one of the cues a theme may keep for buttons.

### States
- **Every state shows.** Hover, press, focus, selection and the disabled state each look different from the normal state and from each other, on every interactive widget (but links; see [Color and contrast](#color-and-contrast)).
- **States don't move anything.** A control keeps its size, and its border stays where it is, in every state, so nothing shifts under the pointer.
- **Toggled on is never shown by staying pressed,** since a control that looks pressed looks like it is being pressed. A check box shows a check mark, a selected segment of a segmented control has the selection color, and the active tab joins its panel. There are no toggle buttons or radio buttons: a setting that is on or off is a check box, a choice of a few options is a segmented control, and a few related on/off settings shown together (bold, italic, underline) are a segmented control with multiple selection. A dropdown whose menu is open keeps its normal look; the menu shows that it is open. A button that stands for an object rather than an action, such as a desktop panel's button for a window, can be selected while its object is the current one (the active window), with the selection color like a selected segment; it isn't a toggle, since clicking it does what it does and the app selects it when the object becomes current, however that happened.
- **Disabled** controls lose the cues that make them look interactive, and their labels are dimmed. Any node can be disabled, with everything inside it, so a group of settings that only applies while a check box is on is disabled as one.
- **Focus** is drawn in the accent color, following the control's shape, without changing its layout. It is drawn after keyboard navigation.
- **Selection** (list rows, selected segments, selected text) is the selection color.

### Surfaces and borders
Borders carry meaning, so they come only from **surfaces** and **lines** (separators and splitters' dividers). Nodes have no free border setting.

- **Panels** frame part of a window, in the window's background color, so that they group what is in them without standing out.
- **Tabs are buttons.** An inactive tab looks like a button, and flat when disabled. The active tab can't be clicked, so it stops looking like a button: it takes its panel's look and joins the panel with no edge between them. Tabs always come with their panel: there is no tab bar on its own. The tabs sit directly on the panel, and the active tab is drawn down over the panel's top border, so its open bottom and its sides replace the border under it. A theme's active tab must therefore be open at the bottom, with the panel's fill.
- **Segmented controls** are buttons joined in a row or a column: one shape with a button's outer corners, divided into segments by single lines. Each segment is a button with square corners where it joins its neighbors, and each segment after the first is drawn over the edge it shares with the one before, so the line between them is drawn once.
- **Tables** are list views with columns, below a header of their headings. A heading that can be sorted by is a button, joined to the headings beside it like a segment, and has a small arrow while the table is sorted by it; one that can't be is plain text between lines. The columns always fill the table, so a table never scrolls sideways: it has as many columns as fit, and the rest of an item's details go in a pane beside it. The main column, such as a file's name, stays readable in a narrow table: the others get narrower, and then go, the last first, until there is room again. Rows are selected whole, with no lines between them.
- **Trees** are list views whose items are inside each other. An item is indented from the one it is inside, and a small arrow before it, with no button around it, says that it has others inside it: pointing right while it is collapsed, and down while it is expanded. An item with none keeps the arrow's space, so that siblings line up. There are no lines between levels.
- **Group boxes** are a heading above a panel: the heading names the group, and the panel frames its controls.
- **Expanders** are panels whose content is hidden until the user asks for it: details, output, settings few people need. The heading is a row across the top of the frame that looks and works like a tree's item, with the same small arrow, and a click anywhere in it shows or hides the content below. Unlike a group box's heading it is interactive, so it is inside the frame, where it reads as a row to click. A status, such as whether something succeeded, can be at its end, so that the user knows whether to look inside.
- **Regions are framed.** Whatever holds content that fills part of a window has a frame of its own: panels, scroll areas, list views, splitters, the panels of tab views and group boxes, expanders, interactive canvases, image views, and multi-line text fields. A text field's frame looks like a field; every other region's frame is a panel's. Controls aren't regions, even framed ones: a single-line text field or a spin box keeps its whole frame and its padding wherever it is.
- **Borders merge.** A frame is never drawn beside another border. Where a region reaches the edge of the container it is in, it extends over that container's padding to its border, and that side of its frame merges with the border, so the line is drawn once. A list view that fills a tab page shows only the page's border, and a splitter that fills a window, with a list view in each pane, shows only the window's edge and the divider. Two regions side by side share one line, as the segments of a segmented control do. The edges of a window count as a border whether or not frit draws them, and so do the edges of an embedded GUI.
- **Lines divide.** Separators and splitters' dividers are lines that divide the container they are in into sections, so each runs across it from border to border, and they look like the borders of panels, so that a divider and the frame it meets read as one structure. A separator isn't decoration between controls in a row: commands are grouped in action bars.
- **Padding belongs to the container.** Content is padded from each border, line and region's frame around it by the padding of the container it is in: `window.padding` in a window, `panel.padding` in a panel. A container's surface says how much, since the padding is named after it (a `bar` surface's is `bar.padding`), so an app's own kind of container, such as a desktop panel's thin bar, has its padding in the theme rather than in the app. Apps never pad anything: they only choose the gaps between things. So in a file manager's pane, a breadcrumbs bar above a list view is padded from the pane's edges and from the list's frame, while the list fills the rest of the pane.
- **Content lines up.** What is attached to a region (a tab view's tabs, a list view's action bar) stays the container's padding from its edges where the region merges, in line with the content around it. The content of a list's rows is padded as far from the list's frame as content is from a border, so it lines up with the content around the list.
- **What belongs to a region is attached to it.** A list view's action bar sits above the list's frame, closer to it than anything else is, so that it reads as the list's. A tab view's tabs and a group box's heading are attached in the same way.
- **A scroll area's content is padded inside its frame,** and the padding scrolls with it. Nothing inside a scroll area merges with its frame, since the content moves. The same holds for a feed's items, even panels. A list's rows, a menu's items and an expander's heading are the exception: they fill their frame, and their content is padded inside each row.
- **Splitters** are lines that can be dragged. The divider is as thin as a separator, with no handle, and can be grabbed a few pixels to either side of it, over the panes. While the pointer is over that zone, the zone shows its hover look, so that it is clear what can be grabbed. A pane of details or a preview can be beside the content in a wide window and below it in a tall one, and is hidden, with the divider, while it has nothing to show.
- **Tracks** of sliders and scrollbars are part of the slider, not a surface. A slider's track has the shape of its handle's ends, so the handle lines up with it at either end. A scrollbar's track is square, since it lines the edge of the scrolled content rather than standing on its own.
- A surface's border, for layout, is the border of its image: the part of its nine-slice outside the middle.

### Color and contrast
- **Buttons are gray; color shows what a few of them do.** Color belongs to commands, not buttons: a command's role (`button.delete`, `button.warning`, `button.create`, `button.send`, or an app's own) tints the buttons built from it, so the few actions worth telling apart at a glance stand out, and a plain push button can't be colored for decoration. Menu items look the same whatever their command's role. The **default button** (the one Enter triggers), a dialog's affirmative action, is drawn as `button.default` whatever its role, but it isn't a role: it is a property of the window, so there is one, and a dialog makes its confirming button the default while it is shown. A delete button is never the default (principle 9), and frit refuses to make one the default.
- **The accent color is for focus, and the selection color for selection.** Check marks use the text color, not the accent.
- **Links are the link color, underlined.** Nothing else in text is underlined, so an underline always means a link. A link is text, not a control with an edge, so while the pointer is over it, the pointer's shape says that it can be clicked, and the text stays as it is.
- **Contrast is measured with APCA** (the Accessible Perceptual Contrast Algorithm) as a lightness contrast, Lc. Unlike WCAG 2's ratio, it accounts for how light the colors are and for which one is darker, so a dark theme is held to the same readability as a light one.
- **Text is readable on everything it is drawn on:** Lc 90 on the background, APCA's preferred level for body text, and Lc 75, its minimum, on controls, fields and selections. Dim text and links meet Lc 60 on the background, and links also on the background of code.
- **The focus indicator stands out** at Lc 45 against everything it surrounds, selections included.
- **Controls stand out by their fill, their relief and their border together,** so a control's border can be decoration. A field, which has only its frame to show where it is, has a frame of at least Lc 15 against the background, APCA's least for anything that must be seen.

### Metrics
- Every metric (padding, gaps, control sizes, line heights) is a multiple of a theme's **base grid unit**, so spacing stays consistent. Sizes in layout styles are in grid units, so app layouts keep to the grid too.
- Apps space their layouts with **spacing roles**, named by what a space separates: `spacing.related` between controls that belong together, `spacing.unrelated` between separate controls such as the rows of a form, and `spacing.section` between sections of a window, each larger than the one before. The space around content is the container's: `window.padding` and `panel.padding` separate a window's or a panel's content from its border, from the lines in it and from the frames of the regions in it (see [Surfaces and borders](#surfaces-and-borders)).
- **A heading in a text starts a section,** so it has the space of one (`spacing.section`) above it, more than between the paragraphs around it, unless it comes first. The app doesn't ask for it: saying that a paragraph is a heading is enough. The titles of parts of the interface, such as a group box's, aren't headings in this sense: they are the first thing in what they name, so they are spaced like anything else.
- The items of a menu line up at the start, in a dropdown's list as in a menu of commands, so that they are easy to scan. They aren't centered as a button's label is.
- Controls that can sit in a row (buttons, text fields, dropdowns, spin boxes) share one **standard control height**, so they line up.

### Typography
A theme defines a short type scale, as font roles with a size, a line height and a weight:

| Role | Used for |
|---|---|
| `font.small` | Secondary text, captions, shortcut hints in menus. |
| `font.body` | Labels, button labels, text fields, list rows, menu items. |
| `font.heading` | Group box headings and section titles. |
| `font.heading.sub` | The titles of the parts of a section, in text to read. Optional: `font.heading` without it. |
| `font.title` | Dialog and page titles. |
| `font.code` | Code, commands, diffs and paths, in the theme's code font, which is usually monospace. |

Text sizes come only from these roles, so text that means the same is the same size everywhere. Code inside other text, such as a command in a sentence, is a span that says it is code: it has the size and weight of that text, on a background of its own (`code.background`) that shows where it starts and ends.
