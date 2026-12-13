//! A realistic small app: a preferences window with two pages of settings.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p silica-winit --example settings
//! ```
//!
//! It shows how to:
//! - lay out rows of labels and controls with a form, which labels each control with its name, so the name is written
//!   once, and lines the controls up in a column;
//! - push buttons to the end of a row with a node that grows;
//! - space the layout with the theme's spacing roles, named by what each space separates, rather than numbers;
//! - keep application state outside the GUI, passed to `run`, and update it from event handlers with `context.app()`;
//! - give each tab of a tab view a page, which the tab view switches between itself;
//! - offer a choice of a few options with a segmented control;
//! - group related settings under a title with group boxes;
//! - change a label from a handler, and request layout when its size may change;
//! - make the main action the default button, which Enter triggers, and give a destructive command the delete role,
//!   which colors its button and makes it ask for confirmation in a modal dialog;
//! - give the main action a keyboard shortcut (Ctrl+S, or Command+S on macOS);
//! - give each check box its label, which is part of it, so clicking the label toggles it, and put it in a form row
//!   without a label of the form's;
//! - edit text with a text field, which takes typing (and IME input) instead of shortcuts while it has the focus;
//! - add a role of the app's own (`status.ok`, the color of the saved message) with a theme extension, and check that
//!   the themes define every role the app uses before it starts.
//!
//! Everything works from the keyboard too: Tab moves between the controls, the arrow keys switch tabs, select a segment
//! and move the slider, and Space or Enter opens the dropdown and presses buttons.

use silica_app::WindowOptions;
use silica_gui::*;
use silica_winit::run;

/// The color of a message that something succeeded. It isn't a built-in role, so the app's theme extension defines it.
const STATUS_OK: ColorRole = ColorRole::new("status.ok");
/// The roles the app uses beyond the built-in ones. The themes are checked against them before the app starts.
const ROLES: RoleSet = RoleSet {
    colors: &[STATUS_OK],
    ..RoleSet::EMPTY
};
/// The app's theme extension, embedded in the program. A value can also name another role, or be a single literal.
const EXTENSION: &[u8] = br##"
colors:
  status.ok: { light: "#1d6b26", dark: "#7fd187" }
"##;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Language {
    English,
    German,
    French,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TextSize {
    Small,
    Medium,
    Large,
}

/// The application's state, passed to `run`. The GUI only displays it; handlers keep it up to date.
#[derive(Debug)]
struct Settings {
    display_name: String,
    language: Language,
    check_for_updates: bool,
    autosave_minutes: u32,
    show_toolbar: bool,
    compact_layout: bool,
    text_size: TextSize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            display_name: "Ada".to_string(),
            language: Language::English,
            check_for_updates: true,
            autosave_minutes: 10,
            show_toolbar: true,
            compact_layout: false,
            text_size: TextSize::Medium,
        }
    }
}

fn minutes_text(minutes: u32) -> String {
    if minutes == 1 {
        "1 minute".to_string()
    } else {
        format!("{minutes} minutes")
    }
}

/// A page of sections, stacked vertically, which the tab view's panel pads.
fn page(sections: impl IntoIterator<Item = NodeId>) -> LayoutBuilder {
    Gui::column().gap(MetricRole::SPACING_UNRELATED).children(sections)
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let initial = Settings::default();

    let status = Label::builder("").build(gui);
    // Says there is something to save, in the foreground color (after "Settings saved.", which is in another).
    let unsaved = move |gui: &mut Gui| {
        status.set_text(gui, "You have unsaved changes.");
        status.set_color(gui, None);
    };

    // Every control does the same two things when it changes: update the state and say there is something to save.
    // `update` returns a handler that does both, given what to change.
    let update = move |change: fn(&mut Settings, bool)| {
        move |mut context: EventContext<Button<CheckBox>>, value: bool| {
            change(context.app(), value);
            unsaved(context.gui());
        }
    };

    // General page.
    // Controls without text of their own take a name, which is what assistive technology reads for them, and which the
    // form shows as their label. A check box's label is its name.
    let language = DropdownButton::builder(
        "Language",
        [
            (Language::English, "English"),
            (Language::German, "Deutsch"),
            (Language::French, "Français"),
        ],
    )
    .value(initial.language)
    .build(gui, move |mut context, language| {
        context.app::<Settings>().language = language;
        unsaved(context.gui());
    });
    let check_for_updates = Button::checkbox_builder("Check for updates")
        .toggled(initial.check_for_updates)
        .build(gui, update(|settings, value| settings.check_for_updates = value));
    let autosave_value = Label::builder(&minutes_text(initial.autosave_minutes)).build(gui);
    // The slider snaps to whole minutes, so its value converts to a whole number.
    let autosave_slider = Slider::builder("Autosave every", 1.0..=60.0)
        .step(1.0)
        .value(initial.autosave_minutes as f64)
        // In the theme's grid units: 50 units are 200 pixels in the built-in themes.
        .min_width(50)
        .build(gui, move |mut context, value| {
            let minutes = value as u32;
            context.app::<Settings>().autosave_minutes = minutes;
            let gui = context.gui();
            autosave_value.set_text(gui, &minutes_text(minutes));
            unsaved(gui);
        });
    // Clearing the history is destructive, so its command has the delete role, and its button is red. It asks first,
    // in a modal dialog whose destructive button isn't the default, so Enter doesn't confirm it.
    let clear_history =
        Command::builder("Clear Recent Files")
            .role(CommandRole::DELETE)
            .build(gui, move |mut context| {
                Dialog::confirmation_builder(
                    "Clear Recent Files?",
                    "The list of recent files will be emptied.",
                    "Clear",
                )
                .destructive()
                .show(context.gui(), move |mut context, response| {
                    if response == DialogResponse::Confirmed {
                        let gui = context.gui();
                        status.set_text(gui, "Recent files cleared.");
                        status.set_color(gui, None);
                    }
                });
            });
    let clear_history = Button::command_builder(clear_history).build(gui);
    let display_name =
        TextField::builder("Display name")
            .text(&initial.display_name)
            .build(gui, move |mut context, name| {
                context.app::<Settings>().display_name = name;
                unsaved(context.gui());
            });
    // Clicking a label focuses its control. A check box has its own label, after the box, which toggles it when
    // clicked, so it has a row without one, under the controls, as a button does.
    let general_form = Form::builder()
        .row(display_name)
        .row(language)
        .row_with(autosave_slider, autosave_value)
        .unlabeled(check_for_updates)
        .unlabeled(clear_history)
        .build(gui);
    let general = page([general_form.into()]).build(gui);

    // Appearance page.
    let show_toolbar = Button::checkbox_builder("Show toolbar")
        .toggled(initial.show_toolbar)
        .build(gui, update(|settings, value| settings.show_toolbar = value));
    let compact_layout = Button::checkbox_builder("Compact layout")
        .toggled(initial.compact_layout)
        .build(gui, update(|settings, value| settings.compact_layout = value));
    // A choice of a few options, all visible at once. The segments are named by their labels, and the control as a
    // whole by its name. It is built like a dropdown, so with more options, only `SegmentedControl` would change.
    let text_size = SegmentedControl::builder(
        "Text size",
        [
            (TextSize::Small, "Small"),
            (TextSize::Medium, "Medium"),
            (TextSize::Large, "Large"),
        ],
    )
    .value(initial.text_size)
    .build(gui, move |mut context, size| {
        context.app::<Settings>().text_size = size;
        unsaved(context.gui());
    });
    // Related settings are grouped under a title. A group box stacks its rows, spaced by the theme.
    let window = GroupBox::builder("Window")
        .child(show_toolbar)
        .child(compact_layout)
        .build(gui);
    let text_form = Form::builder().row(text_size).build(gui);
    let text = GroupBox::builder("Text").child(text_form).build(gui);
    let appearance = page([window.into(), text.into()]).build(gui);

    // Each tab has its own page, and the tab view shows the active tab's. Its panel is as large as the largest page,
    // so the window doesn't change size when the tab changes.
    let tabs = TabView::builder()
        .page("General", general)
        .page("Appearance", appearance)
        .grow()
        .build(gui);

    // Dialog buttons, at the end of the row. Saving is a command, so its shortcut, the platform's usual one, works
    // anywhere in the window, and the button that shows it is the default button, which Enter triggers too.
    let spacer = Gui::row().grow().build(gui);
    let close = Button::builder("Close").build(gui, |mut context| context.gui().request_exit());
    let save_command = Command::builder("Save")
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::S))
        .build(gui, move |mut context| {
            // A real app would write the settings to disk here.
            println!("Saved {:?}", context.app::<Settings>());
            let gui = context.gui();
            status.set_text(gui, "Settings saved.");
            status.set_color(gui, Some(STATUS_OK));
        });
    let save = Button::command_builder(save_command).build(gui);
    gui.set_default_button(Some(save));
    let buttons = Gui::row()
        .cross_align(Align::Center)
        .gap(MetricRole::SPACING_RELATED)
        .child(status)
        .child(spacer)
        .child(close)
        .child(save)
        .build(gui);

    let title = Label::builder("Preferences").font(FontRole::TITLE).build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_SECTION)
        .child(title)
        .child(tabs)
        .child(buttons)
        .build(gui)
}

fn main() {
    let options = WindowOptions::new("Preferences");
    // The built-in light and dark themes, following the system's preference, with the app's own roles added and
    // checked. A mistake in the extension or a missing role stops the app here, before any window opens.
    let extension = Extension::from_bytes("settings extension", EXTENSION).unwrap();
    let themes = Themes::built_in()
        .extend(&extension)
        .unwrap()
        .with_roles(ROLES)
        .unwrap();
    run(options, themes, Settings::default(), build_gui);
}
