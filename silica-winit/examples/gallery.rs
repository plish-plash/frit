//! A showcase of every built-in widget: push buttons, buttons of commands with roles, a split button, text fields, a
//! spin box, a dropdown, segmented controls, breadcrumbs, a progress bar, tabs, a check box and a slider. Each one
//! reports what happened in the label at the top. The split button's Save As asks where to save in the platform's file
//! dialog.
//!
//! Run it with:
//!
//! ```sh
//! cargo run -p silica-winit --example gallery
//! ```
//!
//! For a more realistic app, see the `settings` example.

use silica_app::WindowOptions;
use silica_gui::*;
use silica_winit::run;

/// The dropdown's options. A dropdown can hold any `Clone` type, and its handler receives the selected value.
#[derive(Clone)]
enum DropdownOptions {
    One,
    Two,
    Three,
    Four,
}

/// Builds the tree bottom-up: each builder returns the id of its node, which is passed to its parent's `child`.
fn build_gui(gui: &mut Gui) -> NodeId {
    // Handlers capture this `WidgetId` (it is `Copy`) and change the label through the `Gui` they are given.
    let label = Label::builder("Hello, World!").font(FontRole::TITLE).build(gui);
    // A progress bar, which the slider in the tabs below moves. In the column, it stretches to the full width.
    let progress = ProgressBar::builder("Progress").value(0.3).build(gui);
    // The default button, which Enter triggers, is a property of the window rather than a role, so there is one. It is
    // drawn in green. Try Enter in the password field, which doesn't use the key itself, unlike the text
    // field above it, whose `on_submit` does.
    let default_button = Button::builder("Default Button").grow().build(gui, move |mut context| {
        label.set_text(context.gui(), "Pressed Default Button");
    });
    gui.set_default_button(Some(default_button));
    // A split button runs its command, and its arrow lists variations of it, each a command too.
    let command = |gui: &mut Gui, name: &'static str, shortcut: Option<Shortcut>| {
        let mut builder = Command::builder(name).icon(IconRole::DOCUMENT_SAVE);
        if let Some(shortcut) = shortcut {
            builder = builder.shortcut(shortcut);
        }
        builder.build(gui, move |mut context| {
            label.set_text(context.gui(), &format!("Ran {name}"));
        })
    };
    let save = command(gui, "Save", Some(Shortcut::new(Modifiers::COMMAND, Key::S)));
    // Save As asks where to save in the platform's file dialog. Its icon isn't built in, so without an icon theme that
    // has it, it falls back to Save's.
    let save_as = Command::builder("Save As")
        .icon(IconRole::DOCUMENT_SAVE_AS)
        .shortcut(Shortcut::new(Modifiers::COMMAND.with(Modifiers::SHIFT), Key::S))
        .build(gui, move |mut context| {
            FileDialog::save_builder("Save As")
                .file_name("Untitled.txt")
                .filter("Text", &["*.txt"])
                .show(context.gui(), move |mut context, path| {
                    let text = match path {
                        Some(path) => format!("Saved as {}", path.display()),
                        None => "Didn't save".to_string(),
                    };
                    label.set_text(context.gui(), &text);
                });
        });
    let export = command(gui, "Export", None);
    let split = SplitButton::builder(save).variations([save_as, export]).build(gui);
    // Buttons are gray, but those of a command with a role, for the few actions worth telling apart at a glance, take
    // its color: making something new, sending something out of the app, a risky action and a destructive one.
    let role_buttons: Vec<NodeId> = [
        ("New", CommandRole::CREATE),
        ("Send", CommandRole::SEND),
        ("Overwrite", CommandRole::WARNING),
        ("Delete", CommandRole::DELETE),
    ]
    .into_iter()
    .map(|(name, role)| {
        let command = Command::builder(name).role(role).build(gui, move |mut context| {
            label.set_text(context.gui(), &format!("Ran {name}"));
        });
        Button::command_builder(command).grow().build(gui).into()
    })
    .collect();
    // The theme spaces the layout, by what each space separates.
    Gui::column()
        .gap(MetricRole::SPACING_SECTION)
        .child(label)
        // A row of buttons that share its width equally, because each one grows.
        .child(
            Gui::row()
                .gap(MetricRole::SPACING_RELATED)
                .child(Button::builder("Normal Button").grow().build(gui, move |mut context| {
                    label.set_text(context.gui(), "Pressed Normal Button");
                }))
                .children(role_buttons)
                .build(gui),
        )
        // The default button, a disabled button, whose label is dimmed, and the split button.
        .child(
            Gui::row()
                .gap(MetricRole::SPACING_RELATED)
                .child(default_button)
                .child(
                    Button::builder("Disabled Button")
                        .grow()
                        .enabled(false)
                        .build(gui, |_| {}),
                )
                .child(split)
                .build(gui),
        )
        // Single-line text fields, a spin box and a multi-line text field. A text field's handler gets the new text on
        // every change; a spin box's gets each value the user commits.
        .child(
            Gui::row()
                .cross_align(Align::Start)
                .gap(MetricRole::SPACING_UNRELATED)
                // A single-line text field above a password field, which shows a mask for each character and whose
                // text can't be copied.
                .child(
                    Gui::column()
                        .gap(MetricRole::SPACING_RELATED)
                        .child(
                            TextField::builder("Text field")
                                .text("Edit me")
                                .on_submit(move |mut context, text| {
                                    label.set_text(context.gui(), &format!("Submitted {text:?}"));
                                })
                                .build(gui, move |mut context, text| {
                                    label.set_text(context.gui(), &format!("Text field: {text}"));
                                }),
                        )
                        .child(
                            TextField::password_builder("Password").build(gui, move |mut context, text| {
                                let count = text.chars().count();
                                label.set_text(context.gui(), &format!("Password: {count} characters"));
                            }),
                        )
                        .build(gui),
                )
                .child(
                    SpinBox::builder("Spin box", 0.0..=100.0)
                        .value(42.0)
                        .build(gui, move |mut context, value| {
                            label.set_text(context.gui(), &format!("Spin box: {value}"));
                        }),
                )
                .child(
                    TextField::builder("Multi-line text field")
                        .multi_line(3)
                        .grow()
                        .text("Several lines\nof text")
                        .build(gui, |_, _| {}),
                )
                .build(gui),
        )
        // Each option comes with its label, so the app's own type doesn't need to be displayable.
        .child(
            Gui::row()
                .cross_align(Align::Center)
                .gap(MetricRole::SPACING_UNRELATED)
                .child(
                    DropdownButton::builder(
                        "Number",
                        [
                            (DropdownOptions::One, "One"),
                            (DropdownOptions::Two, "Two"),
                            (DropdownOptions::Three, "Three"),
                            (DropdownOptions::Four, "Four"),
                        ],
                    )
                    .build(gui, |_, _| {}),
                )
                // A popover: settings that don't need to be in view all the time. They apply as they change.
                .child(PopoverButton::builder("View").build(gui, move |mut context| {
                    let gui = context.gui();
                    let zoom = Slider::builder("Zoom", 50.0..=200.0).value(100.0).min_width(30).build(
                        gui,
                        move |mut context, zoom| {
                            label.set_text(context.gui(), &format!("Zoomed to {zoom:.0}%"));
                        },
                    );
                    let columns = SpinBox::builder("Columns", 1.0..=8.0).build(gui, move |mut context, columns| {
                        label.set_text(context.gui(), &format!("{columns} Columns"));
                    });
                    Form::builder().row(zoom).row(columns).build(gui)
                }))
                // Any node can be disabled, with everything inside it: here, a text field and a slider together.
                .child(
                    Gui::row()
                        .cross_align(Align::Center)
                        .gap(MetricRole::SPACING_RELATED)
                        .enabled(false)
                        .child(
                            TextField::builder("Disabled field")
                                .text("Disabled")
                                .build(gui, |_, _| {}),
                        )
                        .child(
                            Slider::builder("Disabled slider", 0.0..=1.0)
                                .value(0.5)
                                // In grid units: 30 units are 120 pixels in the built-in themes.
                                .min_width(30)
                                .build(gui, |_, _| {}),
                        )
                        .build(gui),
                )
                .build(gui),
        )
        // Segmented controls: joined buttons, in a row or a column. With single selection, one segment is selected,
        // like radio buttons; with multiple selection, each is on or off on its own.
        .child(
            Gui::row()
                .cross_align(Align::Start)
                .gap(MetricRole::SPACING_UNRELATED)
                .child(
                    SegmentedControl::builder("Alignment", [(1, "Left"), (2, "Center"), (3, "Right")]).build(
                        gui,
                        move |mut context, number| {
                            label.set_text(context.gui(), &format!("Selected Segment {number}"));
                        },
                    ),
                )
                .child(
                    SegmentedControl::multiple_builder(
                        "Style",
                        [("Bold", "Bold"), ("Italic", "Italic"), ("Underline", "Underline")],
                    )
                    .build(gui, move |mut context, style, selected| {
                        let state = if selected { "On" } else { "Off" };
                        label.set_text(context.gui(), &format!("{style} {state}"));
                    }),
                )
                .child(
                    SegmentedControl::builder("Size", [(12, "Small"), (16, "Medium"), (20, "Large")])
                        .vertical(true)
                        .build(gui, |_, _| {}),
                )
                // A vertical slider has 0 at the bottom.
                .child(
                    Slider::builder("Level", 0.0..=1.0)
                        .vertical(true)
                        .value(0.25)
                        // Style lengths are in the theme's grid units: 24 units are 96 pixels in the built-in themes.
                        .min_height(24)
                        .build(gui, move |mut context, value| {
                            label.set_text(context.gui(), &format!("Moved Level {value}"));
                        }),
                )
                .build(gui),
        )
        .child(
            Gui::row()
                .cross_align(Align::Start)
                .gap(MetricRole::SPACING_UNRELATED)
                // A narrow control's segments are as small as icon buttons, for short labels: a desktop's workspaces.
                .child(
                    SegmentedControl::builder("Workspace", [(1, "1"), (2, "2"), (3, "3"), (4, "4")])
                        .narrow(true)
                        .build(gui, move |mut context, number| {
                            label.set_text(context.gui(), &format!("Workspace {number}"));
                        }),
                )
                // Breadcrumbs: a path, whose items after the first are dropped into a menu when the window is too
                // narrow for them. Going back to an item removes the ones after it, and so does the Back command, which
                // runs on the mouse's back button too, wherever the pointer is.
                .child({
                    let location = Breadcrumbs::builder(
                        "Location",
                        [
                            "Computer",
                            "home",
                            "ada",
                            "projects",
                            "silica",
                            "silica-gui",
                            "src",
                            "widget",
                        ]
                        .map(|folder| (folder, folder)),
                    )
                    .grow()
                    .build(gui, move |mut context, folder| {
                        label.set_text(context.gui(), &format!("Went to {folder}"));
                    });
                    Command::builder("Back")
                        .shortcut(Shortcut::new(Modifiers::ALT, Key::ArrowLeft))
                        .pointer_button(PointerButton::Back)
                        .build(gui, move |mut context| {
                            let gui = context.gui();
                            let mut items = location.items(gui);
                            if items.len() > 1 {
                                items.pop();
                                let text = format!("Back to {}", items[items.len() - 1]);
                                location.set_items(gui, items.into_iter().map(|folder| (folder, folder)));
                                label.set_text(gui, &text);
                            }
                        });
                    location
                })
                .build(gui),
        )
        .child(progress)
        // A tab bar always comes with its panel, which holds the content. Here all four tabs share it, and the handler
        // is told which tab is selected; the `settings` example gives each tab its own page instead.
        .child({
            let slider =
                Slider::builder("Slider", 0.0..=1.0)
                    .value(0.3)
                    .grow()
                    .build(gui, move |mut context, value| {
                        let gui = context.gui();
                        label.set_text(gui, &format!("Moved Slider {}", value));
                        progress.set_value(gui, value);
                    });
            // The check box makes the progress bar one for a task of unknown length, which moves by itself.
            let unknown = Button::checkbox_builder("Unknown Progress").build(gui, move |mut context, toggled| {
                let gui = context.gui();
                label.set_text(gui, &format!("Checkbox {}", if toggled { "On" } else { "Off" }));
                if toggled {
                    progress.set_indeterminate(gui);
                } else {
                    progress.set_value(gui, slider.value(gui));
                }
            });
            let content = Gui::row()
                .gap(MetricRole::SPACING_RELATED)
                .child(unknown)
                .child(slider)
                .build(gui);
            TabView::event_builder(content)
                .tabs(["One", "Two", "Three", "Four"])
                .selected_index(1)
                .build(gui, move |mut context, index| {
                    label.set_text(context.gui(), &format!("Selected Tab {}", index + 1));
                })
        })
        .build(gui)
}

fn main() {
    let options = WindowOptions::new("Gallery Example");
    run(options, Themes::built_in(), (), build_gui);
}
