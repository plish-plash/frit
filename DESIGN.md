# Silica Design

This document describes what silica is for, the principles it enforces, and the visual design language its themes follow. How the parts work, and the decision log for both documents, are in [ARCHITECTURE.md](ARCHITECTURE.md), and the work that remains is in [ROADMAP.md](ROADMAP.md).

## Purpose

Silica is a retained-mode GUI library for building native desktop applications in Rust. Its scope is much smaller than Qt or GTK. It can also be embedded in a host application that owns the window and the render loop, such as a game engine. A longer-term aim is for silica to work as a toolkit for Linux desktop applications that follow the user's system theme.

Silica's distinguishing trait is that it **enforces good UI practice**. Where there is a well-established right way to build an interface, silica makes that way the easy one and makes the alternatives hard or impossible. It accepts not being fully general-purpose in exchange.

## Scope

**Targets:** Windows, macOS and Linux desktops, either as standalone applications (written against `silica-app`, on one of its desktop backends) or embedded in a host that already owns a window and a wgpu device.

**Non-goals:**

- CSS-like styling or arbitrary per-widget appearance. Appearance comes from themes (see [Visual design language](#visual-design-language) and [ARCHITECTURE.md, Theming](ARCHITECTURE.md#theming)).
- Absolute positioning in layouts.
- An animation framework. Simple state transitions (hover, press) are in scope.
- Rich text editing beyond multi-line plain text with attributes.
- Mobile platforms.
- Imitating the native appearance of other toolkits (Windows, macOS, GTK). Silica themes can follow system preferences such as dark mode and the accent color, but silica draws its own widgets.
- **The web, as a supported target.** However, the core crates (`silica-color`, `silica-layout`, `silica-wgpu`, `silica-asset`, `silica-theme` without its `system` feature, and `silica-gui`) are kept compatible with `wasm32-unknown-unknown`, and CI checks that they build for it. A web host is not provided. See the [decision log](ARCHITECTURE.md#decision-log) for what this costs.

---

## Design principles

Each principle says what is enforced and why. [ARCHITECTURE.md](ARCHITECTURE.md) describes how.

### 1. Meaning over appearance
Code that builds the UI says what things *are*, never what they look like. Colors, visuals, fonts and sizes are named by their role (`background`, `accent`, `button.delete`, `status.warning`), and the theme decides how each role looks.

**Chrome is semantic; content is data.** The interface itself (panels, buttons, text, borders) uses roles only. A literal color may appear in the API only where the color *is* the content: an image, a swatch showing a color the user picked, a series in a chart of user data.

*Why:* apps look consistent, every theme (light, dark, high contrast) works everywhere, and the interface communicates intent rather than decoration.

### 2. Themes own appearance; apps extend themes
No theme can predict every role an application needs. Instead of letting apps bypass the theme, silica lets apps **extend** it: an app ships a small theme extension that defines its own roles (`status.warning`, `chess.square.dark`), with values for each kind of base theme. UI code still uses roles only, and the app still controls its own appearance.

Theme metrics (minimum sizes, padding, font sizes) also live in the theme. Widgets contain no appearance constants, and app layouts are spaced with metric roles named by what each space separates (`spacing.related`, `spacing.section`), never in pixels, and size what they need to in the theme's grid units. The padding inside a window or a panel belongs to the container, not to the app (see [Surfaces and borders](#surfaces-and-borders)).

### 3. Catch mistakes early
A mistake should be caught at the earliest possible point, in this order of preference:

1. **At compile time.** This is the default. Typed handles, typed events, typed roles, and builders whose required inputs are parameters of `build`.
2. **At load time**, for things that are data and so can't be checked by the compiler, such as theme files. Loading fails with a clear error naming what is missing.
3. **Never during interaction or drawing.** No user mistake should cause a panic or silent misbehavior while the UI is running.

The limit is ergonomics: compile-time checking must not make the API cumbersome or prevent apps from using their own types. Where silica accepts a run-time check for this reason, it is listed in the [decision log](ARCHITECTURE.md#decision-log).

### 4. Layout by constraints, never by coordinates
Widgets are placed by containers using direction, alignment, gap, grow and minimum and maximum sizes. There is no absolute positioning.

*Why:* layouts adapt to window size, translated text, font size and display scale.

### 5. Retained tree, typed handles
The app builds a tree of nodes and changes it through typed handles (`WidgetId<T>`). It never holds references to widgets.

*Why:* this avoids conflicts with Rust's borrow rules, and slotmap keys are versioned, so a handle to a deleted widget is detected instead of pointing at a new one.

### 6. Deferred side effects
Widget callbacks never run while input is being dispatched. They are queued and run afterwards, with mutable access to the GUI and to application state.

*Why:* the tree is never changed while it is being traversed, and callbacks can freely change any part of the UI.

### 7. Everything works from the keyboard
Every interactive widget can be focused and operated without a pointer. Tab order follows tree order, so it always matches the visual order of the layout.

**A drag is never the only way to do something.** Whatever can be dragged or dropped can also be done with a command or with copy and paste: dropping files on a list is also its Add Files command, and dragging items into a text field is also copying and pasting them. The API enforces it: a drag source and a drop target each name the command that does the same, and work only while it is enabled.

### 8. Accessible by default
Every widget exposes its role, name, state and actions to assistive technology (through AccessKit). Where a widget would otherwise have no accessible name (an icon-only button, for example), the builder requires one. Buttons and check boxes are named by their labels, and a button without one (a button with an icon as its content) takes a name when its builder is created, as sliders and dropdowns do. The compiler checks it: the name is a required parameter. A control's name is written once: a form shows it as the control's label, rather than the app writing the label's text again beside it.

### 9. Platform conventions win
Silica follows established desktop behavior rather than inventing its own:

- Buttons activate on pointer **release** inside the widget, so dragging off cancels.
- Escape closes popups and dialogs. Enter triggers the default action.
- Destructive actions use a distinct role (`button.delete`) and are never the default action of a dialog.
- Interactive widgets have a theme-defined minimum size, so they are easy to hit.
- A check box's label is part of it: clicking the label toggles it, as clicking the box does.
- Forms line up their controls in a column, with the labels in the column before them. Clicking a form's label focuses its control.

### 10. Resolution independence
All sizes that apps and themes write are in units independent of the display: styles in the theme's grid units, and metrics and font sizes in logical pixels. Silica applies the display scale factor, and lays out and draws in whole physical pixels, so edges stay sharp at every scale. See [ARCHITECTURE.md, Units and scaling](ARCHITECTURE.md#units-and-scaling).

### 11. Platform-agnostic core
`silica-gui` doesn't depend on a windowing library. Input arrives through small traits, rendering uses wgpu, and the desktop backends are just hosts like any other.

*Why:* silica can be embedded in a host that owns the window, such as a game engine. This also keeps the core crates usable on the web.

### 12. Actions where their objects are
An action is offered next to what it acts on, not collected somewhere else. There is **no menu bar**.

- **Actions on items** go on the items (a row's own buttons) or, for whatever is selected, in a **selection action bar** along the top of the view it belongs to, as a text editor's formatting tools sit above the text. Its commands are enabled while something is selected, so the bar shows what can be done with a selection before there is one, and the view doesn't move when it changes.
- **App-wide actions** (New, Open, Save) go in the **app action bar** in the title bar, which holds only a few: the most common actions, not every one. Space there is scarce, so its buttons may be icons alone; users can learn a few icons, though not a long toolbar of them. The command's name is still its accessible name (and its tooltip, with its shortcut).
- **Variations of one action** (Save, Save As, Export) share a **split button**: the button does the common one, and its arrow lists the rest. A split button isn't a container for a category of unrelated actions.
- **Context menus** are a shortcut for the pointer and the keyboard's Menu key, never the only way to an action: what they offer is also on the item or in an action bar. Menus are one level deep, without submenus.
- **Settings aren't actions.** Something that is on or off, or a choice, is a control where it can be seen (a check box in the preferences, or in a panel beside the content), not an item to toggle in a menu.
- **Every action is a command,** defined once with its name, icon, shortcut and whether it is enabled, and every control that offers it (a button, a split button's list, a context menu) shows that one definition.

*Why:* a menu bar costs nothing to add to, so it collects every action that wasn't given a place, in categories that mean little past File and Edit, where users rarely look. Without one, each action needs a deliberate place, and the place shows what it acts on. Long toolbars of unfamiliar icons are no answer either, which is why the app action bar is short.

### 13. Small scope, done properly
It's better to have fewer widgets that are complete (keyboard, accessibility, display scaling, theming, tests) than many that are partial.

---

## Visual design language

Themes should prefer **consistent visuals over deep customization**. Silica's built-in themes follow the rules below, and theme authors should too. Silica enforces them where that is cheap (the roles a theme must define, and the shapes widgets draw), but doesn't check every theme against every rule: these are best practices for themes, not load errors.

### Looks follow interaction
**Anything that interacts like a button looks like a button.** A button's look comes from three cues together: its **depth** (raised), its **corners** (rounded) and its **background** (the control color, not the window's).

**Anything that isn't interactive never looks like it is.** This is the stronger rule. Something that isn't interactive never has all three cues: a badge or a status tag is styled like a panel, not like a button.

**Corners are square by default.** Only button-like widgets (buttons, check boxes, dropdown buttons, tabs, slider and scrollbar handles, and the outer corners of segmented controls) have rounded corners. Panels, popups, menus and text fields are square.

Some interactive things may be flat (list rows, menu items), because the context makes clear that they can be clicked. They still show hover and press.

### Depth
Depth is a convention for how the edges of things are drawn. It suggests a slight relief, like a stepped pyramid, but nothing actually stacks. There are three levels:

| Level | Edges | Used for |
|---|---|---|
| Raised | A light top edge and a dark bottom edge. | Buttons and other controls, slider and scrollbar handles, tabs, panels, popups and menus. |
| Flat | No relief. | The window background, labels, separators, disabled controls, flat interactive items such as list rows and menu items, and the bar of a progress bar. |
| Inset | A dark top edge and a light bottom edge. | Text fields, the tracks of sliders and scrollbars, and a pressed control. |

- **Light comes from straight above,** so only the top and bottom edges differ. The light and dark edges are a guideline, not a rule: on a dark background a shadow barely shows, so a dark theme may show depth mostly with highlights.
- **A raised shape casts its shadow; an inset one doesn't.** A raised shape catches the light on its top face, so its highlight is inside its border along the top, and it casts its shadow outside its border along the bottom. A recess casts nothing on the surface around it, so both its shadow and its highlight are inside its border: the shadow along the top, on the inner wall its rim shades, and the highlight along the bottom, on the inner wall that faces the light. A pressed control keeps its border where it was, so it doesn't move, and it has no shadow below it.
- **Depth is absolute.** A raised button looks the same on the window background, on a panel or anywhere else. Levels don't add up when things are nested.
- **No drop shadows.** Shadows are left to the system's compositor, which uses them to show which window is on top.

### States
- **Hover** lightens a control's fill.
- **Pressing** sinks a raised control to inset.
- **Disabled** controls are flat, and their labels are dimmed. Any node can be disabled, with everything inside it, so a group of settings that only applies while a check box is on is disabled as one.
- **Toggled on** is never shown by staying pressed, since a control that looks pressed looks like it is being pressed. A check box shows a check mark, a selected segment of a segmented control has the selection color, and the active tab joins its panel. There are no toggle buttons or radio buttons: a setting that is on or off is a check box, a choice of a few options is a segmented control, and a few related on/off settings shown together (bold, italic, underline) are a segmented control with multiple selection. A dropdown whose menu is open keeps its normal look; the menu shows that it is open.
- **Focus** is an inner border in the accent color, 2 pixels wide, inside the control's normal border if it has one, and following its shape: rounded inside button-like widgets, square inside fields. It is drawn after keyboard navigation.
- **Selection** (list rows, selected text) is a fill in the accent color.

### Surfaces and borders
Borders carry meaning, so they come only from **surfaces** and **lines** (separators and splitters' dividers). Nodes have no free border setting.

- **Panels** are raised, with square corners and the window's background color. The square corners and the background color set them apart from controls, which are raised too. Because panels are raised, a tab view's active tab joins its panel.
- **Tabs are buttons.** An inactive tab looks like a normal button: raised, with rounded corners, and flat when disabled. Its open bottom joins the panel, so when pressed it has only a shadow, where its highlight was. The active tab can't be clicked, so it stops looking like a button: it takes the panel's background color and joins the panel with no edge between them. Tabs always come with their panel: there is no tab bar on its own. The tabs sit directly on the panel, and the active tab's look extends down over the panel's top border, so its open bottom and straight sides replace the border under it. A theme's active tab must therefore be open at the bottom, with the panel's fill.
- **Segmented controls** are buttons joined in a row or a column: one raised shape with rounded outer corners, divided into segments by single lines. Each segment is a button with square corners where it joins its neighbors, and each segment after the first is drawn over the edge it shares with the one before, so the line between them is drawn once.
- **Popups and menus** are raised with square corners, like panels.
- **Group boxes** are a widget: like a tab view with one tab, except that the title is a small panel with square corners rather than a button. It joins the panel below it as the active tab does.
- **Regions are framed.** Whatever holds content that fills part of a window has a frame of its own: panels, scroll areas, list views, splitters, the panels of tab views and group boxes, and multi-line text fields. A text field's frame is inset, as a field; every other region's frame is a panel's. A list view's selection action bar is part of the list, so it is inside the list's frame, above its rows like a header, lined up with them and with no line between them. Controls aren't regions, even framed ones: a single-line text field or a spin box keeps its whole frame and its padding wherever it is.
- **Borders merge.** A frame is never drawn beside another border. Where a region reaches the edge of the container it is in, it extends over that container's padding to its border, and that side of its frame merges with the border, so the line is drawn once. A list view that fills a tab page shows only the page's border, and a splitter that fills a window, with a list view in each pane, shows only the window's edge and the divider. Two regions side by side share one line, as the segments of a segmented control do. The edges of a window count as a border whether or not silica draws them, and so do the edges of an embedded GUI.
- **Lines divide.** Separators and splitters' dividers are flat lines that divide the container they are in into sections, so each runs across it from border to border. A separator isn't decoration between controls in a row: commands are grouped in action bars.
- **Padding belongs to the container.** Content is padded from each border, line and region's frame around it by the padding of the container it is in: `window.padding` in a window, `panel.padding` in a panel. Apps never pad anything: they only choose the gaps between things. So in a file manager's pane, a breadcrumbs bar above a list view is padded from the pane's edges and from the list's frame, while the list fills the rest of the pane. Where a tab view's or a group box's panel merges, its tabs or title stay that padding away from the edge, in line with the content below them.
- **A scroll area's content is padded inside its frame,** and the padding scrolls with it. Nothing inside a scroll area merges with its frame, since the content moves. A list's rows and a menu's items are the exception: they fill their frame, and their content is padded inside each row.
- **Splitters** are lines that can be dragged. The divider is as thin as a separator, with no handle, and can be grabbed a few pixels to either side of it, over the panes. While the pointer is over that zone, the zone shows its hover look, so that it is clear what can be grabbed.
- **Tracks** of sliders and scrollbars are flat and part of the slider, not a surface. A slider's track has the rounded corners of its handle, so the handle lines up with it at either end. A scrollbar's track is square, since it lines the edge of the scrolled content rather than standing on its own.
- A surface's border, for layout, is the border of its image: the part of its nine-slice outside the middle.

### Color and contrast
- **Buttons are gray; color shows what a few of them do.** Color belongs to commands, not buttons: a command's role (`button.delete`, `button.warning`, `button.create`, `button.send`, or an app's own) tints the fill of the buttons built from it, and their border slightly, so the few actions worth telling apart at a glance stand out, and a plain push button can't be colored for decoration. Menu items look the same whatever their command's role. The **default button** (the one Enter triggers), a dialog's affirmative action, is drawn as `button.default`, green in the built-in themes, whatever its role, but it isn't a role: it is a property of the window, so there is one, and a dialog makes its confirming button the default while it is shown. A delete button is never the default (principle 9), and silica refuses to make one the default.
- **The accent color** is for focus and selection. Check marks use the text color, not the accent, and selected segments the selection color.
- Text meets WCAG's 4.5:1 contrast against its background, including on a selection.
- **Each control as a whole stands out:** its border or its background meets 3:1 against what is around it (WCAG 1.4.11), though not necessarily both. Depth alone, in particular, doesn't have to.

### Metrics
- Every metric (padding, gaps, control sizes, bevel widths, line heights) is a multiple of a theme's **base grid unit**, so spacing stays consistent. The built-in themes use **4** logical pixels. Sizes in layout styles are in grid units, so app layouts keep to the grid too.
- Apps space their layouts with **spacing roles**, named by what a space separates: `spacing.related` between controls that belong together (8 in the built-in themes), `spacing.unrelated` between separate controls such as the rows of a form (12), and `spacing.section` between sections of a window (16). The space around content is the container's: `window.padding` and `panel.padding` (16) separate a window's or a panel's content from its border, from the lines in it and from the frames of the regions in it (see [Surfaces and borders](#surfaces-and-borders)).
- Controls that can sit in a row (buttons, text fields, dropdowns, spin boxes) share one **standard control height**, so they line up. The built-in themes use **28** (a 20-pixel line of body text with 4 pixels above and below).

### Typography
The built-in themes use **Inter**, bundled as static Regular and Semibold fonts. It was designed for screen interfaces, is clear at small sizes, and covers Latin, Greek and Cyrillic.

A theme defines a short type scale, as font roles with a size, a line height and a weight. The built-in themes use this one (sizes and line heights in logical pixels):

| Role | Size / line height | Weight | Used for |
|---|---|---|---|
| `font.small` | 12 / 16 | Regular | Secondary text, captions, shortcut hints in menus. |
| `font.body` | 14 / 20 | Regular | Labels, button labels, text fields, list rows, menu items. |
| `font.heading` | 16 / 24 | Semibold | Group box and section titles. |
| `font.title` | 20 / 28 | Semibold | Dialog and page titles. |

### Theme images
- **Theme images are templates.** A template holds the shape of each part of an image (for example the highlight, fill, border and shadow of a button) without its colors. Silica paints each part when drawing, in the colors each look lists. So a theme or extension recolors a visual (an app's `button.publish`, say) without new images, and every visual built from the same template has the same shape. Visuals list their colors themselves rather than deriving them from color roles: deriving colors (with the Oklch math the atlas tool uses) stays out of silica, and a theme author who adds a visual role defines any matching color role alongside it.
- **Images are pre-baked, except icons and pictures.** Themes ship rasterized atlases, so silica draws their images without rendering vector images at run time. Icons are SVGs, rasterized at the size they are drawn the first time they are, since icons also come from the user's icon theme and from the app, at any size and scale, and so are the SVGs that apps show as pictures.
- **One atlas, made for high-resolution screens.** A theme's atlas says how many of its pixels make a logical pixel, and the built-in themes use 2. At 100% the images are drawn at half size, which looks the same as art made for 100%; at 150% and 200% they stay sharp.
- **Icons are templates too,** drawn in the text color, so they dim with the button they are on. The built-in icons are drawn on a 16-unit canvas with 1.5-unit strokes and round ends, filling a square `icon.size` wide (16), and named as in the freedesktop icon naming specification. On a Linux desktop, the user's icon theme comes first, and the theme's icons are the fallback; an app adds icons of its own with a theme extension. Images that are content, such as photos, aren't icons: they keep their own colors.
- **An atlas tool** (`tools/atlas`) builds template atlases from a few SVG sources, and recolors them for every visual and theme from a palette that is perceptually even (Oklch). Silica's built-in themes use it, and any theme may, but it isn't required: a theme can ship an atlas made any other way.
