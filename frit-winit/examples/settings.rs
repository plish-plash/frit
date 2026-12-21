//! A realistic app: a preferences window with two pages of settings.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p frit-winit --example settings
//! ```
//!
//! The `gallery` shows each control by itself. This shows how an app puts them together:
//! - keep the app's state outside the GUI, passed to `run`. Event handlers change it, with `context.app()`, and nothing
//!   else: what shows a part of it follows it, with a function that says what to show;
//! - lay out labels and controls with a form, which takes each label from its control's name, so the name is written
//!   once, and group related settings under a title with group boxes;
//! - space the layout with the theme's spacing roles, named by what each space separates, rather than numbers, and push
//!   buttons to the end of a row with a node that grows;
//! - make the main action a command with the platform's usual shortcut (Ctrl+S, or Command+S on macOS), whose button is
//!   the default button, which Enter triggers;
//! - ask before a destructive action in a modal dialog;
//! - add a role of the app's own (`status.ok`, the color of the saved message) with a theme extension, and check that
//!   the themes define every role the app uses before it starts.
//!
//! Everything works from the keyboard too: Tab moves between the controls, the arrow keys switch tabs, select a segment
//! and move the slider, and Space or Enter opens the dropdown and presses buttons.

use frit::*;
use frit_app::WindowOptions;
use frit_winit::run;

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

/// The settings, which the controls show and change.
#[derive(Debug, Clone, PartialEq)]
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

/// The application's state, passed to `run`.
#[derive(Default)]
struct App {
    settings: Settings,
    /// The settings as they were last saved.
    saved: Settings,
    /// What was done last, said while no setting has changed.
    message: Option<&'static str>,
}

impl App {
    fn has_changes(&self) -> bool {
        self.settings != self.saved
    }
    /// What the line at the bottom says, and its color.
    fn status(&self) -> (&'static str, Option<ColorRole>) {
        match self.message {
            _ if self.has_changes() => ("You have unsaved changes.", None),
            Some(message) => (message, Some(STATUS_OK)),
            None => ("", None),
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
    // General page.
    // Controls without text of their own take a name, which is what assistive technology reads for them, and which the
    // form shows as their label. A check box's label is its name.
    //
    // Each control does two things: its handler puts what the user chose in the state, and it follows the state, so it
    // starts with the value there and shows any change, whatever made it.
    let language = DropdownButton::builder(
        "Language",
        [
            (Language::English, "English"),
            (Language::German, "Deutsch"),
            (Language::French, "Français"),
        ],
    )
    .build(gui, |mut context, language| {
        context.app::<App>().settings.language = language
    });
    language.follow(gui, |app: &App| app.settings.language);
    let check_for_updates = Button::checkbox_builder("Check for updates").build(gui, |mut context, on| {
        context.app::<App>().settings.check_for_updates = on
    });
    check_for_updates.follow(gui, |app: &App| app.settings.check_for_updates);
    // The slider snaps to whole minutes, so its value converts to a whole number.
    let autosave_slider = Slider::builder("Autosave every", 1.0..=60.0)
        .step(1.0)
        // In the theme's grid units: 50 units are 200 pixels in the built-in themes.
        .min_width(50)
        .build(gui, |mut context, value| {
            context.app::<App>().settings.autosave_minutes = value as u32
        });
    autosave_slider.follow(gui, |app: &App| app.settings.autosave_minutes);
    let autosave_value = Label::builder("").build(gui);
    autosave_value.follow(gui, |app: &App| minutes_text(app.settings.autosave_minutes));
    // Clearing the history is destructive, so its command has the delete role, and its button is red. It asks first,
    // in a modal dialog whose destructive button isn't the default, so Enter doesn't confirm it.
    let clear_history = Command::builder("Clear Recent Files")
        .role(CommandRole::DELETE)
        .build(gui, |mut context| {
            Dialog::confirmation_builder(
                "Clear Recent Files?",
                "The list of recent files will be emptied.",
                "Clear",
            )
            .destructive()
            .show(context.gui(), |mut context, response| {
                if response == DialogResponse::Confirmed {
                    context.app::<App>().message = Some("Recent files cleared.");
                }
            });
        });
    let clear_history = Button::command_builder(clear_history).build(gui);
    let display_name = TextField::builder("Display name").build(gui, |mut context, name| {
        context.app::<App>().settings.display_name = name
    });
    display_name.follow(gui, |app: &App| app.settings.display_name.clone());
    // Clicking a label focuses its control. A check box has its own label, after the box, which toggles it when
    // clicked, so it has a row without one, under the controls, as a button does.
    //
    // A setting with a sensible default can go back to it with a button at the end of its row. The buttons are in a
    // column of their own, so they line up.
    let general_form = Form::builder()
        .row(display_name)
        .row(FormRow::new(language).reset(
            |app: &App| app.settings.language != Settings::default().language,
            |mut context| context.app::<App>().settings.language = Settings::default().language,
        ))
        .row(FormRow::new(autosave_slider).after(autosave_value).reset(
            |app: &App| app.settings.autosave_minutes != Settings::default().autosave_minutes,
            |mut context| context.app::<App>().settings.autosave_minutes = Settings::default().autosave_minutes,
        ))
        .row(FormRow::unlabeled(check_for_updates).reset(
            |app: &App| app.settings.check_for_updates != Settings::default().check_for_updates,
            |mut context| context.app::<App>().settings.check_for_updates = Settings::default().check_for_updates,
        ))
        .unlabeled(clear_history)
        .build(gui);
    let general = page([general_form.into()]).build(gui);

    // Appearance page.
    let show_toolbar = Button::checkbox_builder("Show toolbar")
        .build(gui, |mut context, on| context.app::<App>().settings.show_toolbar = on);
    show_toolbar.follow(gui, |app: &App| app.settings.show_toolbar);
    let compact_layout = Button::checkbox_builder("Compact layout")
        .build(gui, |mut context, on| context.app::<App>().settings.compact_layout = on);
    compact_layout.follow(gui, |app: &App| app.settings.compact_layout);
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
    .build(gui, |mut context, size| context.app::<App>().settings.text_size = size);
    text_size.follow(gui, |app: &App| app.settings.text_size);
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

    // The line at the bottom depends on every setting, and none of their handlers has to know about it.
    let status = Label::builder("").build(gui);
    gui.follow_state(status, move |gui, app: &App| {
        let (text, color) = app.status();
        status.set_text(gui, text);
        status.set_color(gui, color);
    });

    // Dialog buttons, at the end of the row. Saving is a command, so its shortcut, the platform's usual one, works
    // anywhere in the window, and the button that shows it is the default button, which Enter triggers too. Both are
    // enabled only while there is something to save.
    let spacer = Gui::row().grow().build(gui);
    let close = Button::builder("Close").build(gui, |mut context| context.gui().request_exit());
    let save_command = Command::builder("Save")
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::S))
        .enabled_if(|_, app: &App| app.has_changes())
        .build(gui, |mut context| {
            let app = context.app::<App>();
            // A real app would write the settings to disk here.
            println!("Saved {:?}", app.settings);
            app.saved = app.settings.clone();
            app.message = Some("Settings saved.");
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
    run(options, themes, App::default(), build_gui);
}
