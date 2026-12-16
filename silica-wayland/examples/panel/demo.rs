//! The example's app, on platforms with Wayland.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, SystemTime},
};

use silica_app::{App, AppContext, MessageSender, TimerId, WindowId};
use silica_gui::*;
use silica_wayland::{Anchor, ExclusiveZone, Layer, LayerOptions, ShellApp, WaylandExt, WlOutput};

/// What the surfaces' handlers ask the app to do.
enum Message {
    Notify,
    CloseBubble,
    Quit,
}

#[derive(Default)]
struct Panel {
    sender: Option<MessageSender<Message>>,
    /// Each output's panel, and its clock.
    panels: HashMap<WlOutput, (WindowId, WidgetId<Label>)>,
    bubble: Option<WindowId>,
    /// The timer that closes the bubble.
    bubble_timer: Option<TimerId>,
    notifications: u32,
}

/// The titles and app icon names of the windows the panel shows a button for: stand-ins for the windows a real panel
/// would list (with `wlr-foreign-toplevel-management`, for example), the first of them active.
const WINDOWS: [(&str, &[&str]); 3] = [
    ("Terminal", &["utilities-terminal"]),
    (
        "Quarterly report, final draft (2).odt — LibreOffice Writer",
        &["libreoffice-writer", "x-office-document"],
    ),
    (
        "silica/silica-layout/src/layout.rs — Text Editor",
        &["accessories-text-editor", "text-editor"],
    ),
];

/// The icon of a window whose app has none in the icon theme, or with no icon theme: a window, in its own colors.
const WINDOW_SVG: &[u8] = br##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">
  <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" fill="#f5f5f5" stroke="#757575"/>
  <rect x="2" y="3" width="12" height="3" fill="#4285f4"/>
</svg>"##;

/// A button for each window in `WINDOWS`: its app's icon and its title. The active window's button is selected, and
/// activating another's makes it the active one. Here that happens at once; a real panel would ask the compositor to
/// activate the window, and select its button when told that it is active, however that happened.
fn window_buttons(gui: &mut Gui) -> Vec<NodeId> {
    let fallback = Image::from_svg(WINDOW_SVG).unwrap();
    let buttons: Rc<RefCell<Vec<WidgetId<Button<ContentButton>>>>> = Rc::default();
    WINDOWS
        .iter()
        .enumerate()
        .map(|(index, (title, icons))| {
            // The title names the button, so the icon is decorative.
            let icon = Picture::decorative_builder(fallback.clone())
                .named(icons)
                .size(Size::new(4, 4))
                .build(gui);
            let label = Label::builder(title).ellipsize().shrink(Shrink::Squeeze).build(gui);
            let others = buttons.clone();
            let button = Button::content_builder(title)
                // Windows that don't fit go in the "…" button's menu, the active one at first last of all.
                .shrink(Shrink::SqueezeOrDrop(u8::from(index == 0)))
                .selected(index == 0)
                .children([icon.into(), label.into()])
                .build(gui, move |mut context| {
                    let activated = context.widget();
                    for button in others.borrow().iter() {
                        button.set_selected(context.gui(), *button == activated);
                    }
                });
            buttons.borrow_mut().push(button);
            button.into()
        })
        .collect()
}

/// A status indicator that opens a popover below the panel with its controls: a made-up volume. The panel takes no
/// keyboard focus, but `silica-wayland` gives it the keyboard while the popover is open.
fn volume_button(gui: &mut Gui) -> NodeId {
    let volume = Rc::new(Cell::new(40.0));
    let percent = |volume: f64| format!("{volume:.0}%");
    let label = Label::builder(&percent(volume.get())).build(gui);
    PopoverButton::content_builder("Volume")
        .tooltip("Volume")
        .child(label)
        .build(gui, move |mut context| {
            let gui = context.gui();
            let shown = volume.clone();
            let slider = Slider::builder("Output volume", 0.0..=100.0)
                .value(volume.get())
                .min_width(40)
                .build(gui, move |mut context, value| {
                    shown.set(value);
                    label.set_text(context.gui(), &percent(value));
                });
            let mute = Button::checkbox_builder("Mute").build(gui, |_, _| {});
            Gui::column()
                .gap(MetricRole::SPACING_UNRELATED)
                .children([slider.into(), mute.into()])
                .build(gui)
        })
        .into()
}

/// The surface of each panel: drawn like a title bar, and padded like one rather than like a window, since a panel is a
/// thin strip at the edge of the screen. A surface is padded by the metric named after it.
const BAR: SurfaceRole = SurfaceRole::new("bar");
const BAR_PADDING: MetricRole = MetricRole::new("bar.padding");
const ROLES: RoleSet = RoleSet {
    surfaces: &[BAR],
    metrics: &[BAR_PADDING],
    ..RoleSet::EMPTY
};
const EXTENSION: &[u8] = b"surfaces:\n  bar: titlebar\nmetrics:\n  bar.padding: titlebar.padding\n";

/// The time of day in UTC, as `HH:MM:SS`.
fn clock() -> String {
    let seconds = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    format!(
        "{:02}:{:02}:{:02} UTC",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

impl Panel {
    fn send(&self, message: Message) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(message);
        }
    }
    fn open_panel(&mut self, context: &mut AppContext<Self>, output: &WlOutput) {
        let options = LayerOptions {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: ExclusiveZone::OwnSize,
            ..LayerOptions::new(Layer::Top, "silica-panel")
        };
        let mut clock_label = None;
        let Some(wayland) = context.wayland() else {
            return;
        };
        let panel = wayland.create_layer_surface(&options, Some(output), |gui| {
            let workspace = DropdownButton::builder("Workspace", (1..=9).map(|n| (n, format!("Workspace {n}"))))
                .build(gui, |_, _| {});
            let notify =
                Button::builder("Notify").build(gui, |mut context| context.app::<Panel>().send(Message::Notify));
            let quit = Button::builder("Quit").build(gui, |mut context| context.app::<Panel>().send(Message::Quit));
            let volume = volume_button(gui);
            let label = Label::builder(&clock()).build(gui);
            clock_label = Some(label);
            // A button for each window, in the space the rest leaves. The buttons are squeezed to share it when there
            // isn't room for every title, the longest first, and those that still don't fit are dropped, beside a "…"
            // button that lists them.
            let mut buttons = window_buttons(gui);
            buttons.push(MoreButton::builder("More windows").build(gui).into());
            let windows = Gui::row()
                .grow()
                .gap(MetricRole::SPACING_RELATED)
                .children(buttons)
                .build(gui);
            // The bar fills the panel, merging with the output's edges, padded by `bar.padding`.
            Gui::row()
                .surface(BAR)
                .cross_align(Align::Center)
                .gap(MetricRole::SPACING_RELATED)
                .children([
                    workspace.into(),
                    windows,
                    volume,
                    label.into(),
                    notify.into(),
                    quit.into(),
                ])
                .build(gui)
        });
        if let (Some(panel), Some(label)) = (panel, clock_label) {
            self.panels.insert(output.clone(), (panel, label));
        }
    }
    /// Closes the notification bubble, if there is one, and cancels the timer that would close it.
    fn close_bubble(&mut self, context: &mut AppContext<Self>) {
        if let Some(timer) = self.bubble_timer.take() {
            context.cancel_timer(timer);
        }
        if let Some(bubble) = self.bubble.take() {
            context.close_window(bubble);
        }
    }
    fn open_bubble(&mut self, context: &mut AppContext<Self>) {
        self.close_bubble(context);
        self.notifications += 1;
        let text = format!("Notification {}: this bubble fits its text.", self.notifications);
        let options = LayerOptions {
            anchor: Anchor::TOP | Anchor::RIGHT,
            ..LayerOptions::new(Layer::Overlay, "silica-notification")
        };
        let Some(wayland) = context.wayland() else {
            return;
        };
        self.bubble = wayland.create_layer_surface(&options, None, |gui| {
            let label = Label::builder(&text).build(gui);
            let close = Button::builder("Close").build(gui, |mut context| {
                context.app::<Panel>().send(Message::CloseBubble);
            });
            Gui::row()
                .cross_align(Align::Center)
                .gap(MetricRole::SPACING_UNRELATED)
                .children([label.into(), close.into()])
                .build(gui)
        });
        // The bubble closes itself after a while. A new bubble replaces it, and cancels its timer.
        self.bubble_timer = Some(context.add_timer(Duration::from_secs(5), |app: &mut Panel, context| {
            app.bubble_timer = None;
            if let Some(bubble) = app.bubble.take() {
                context.close_window(bubble);
            }
            None
        }));
    }
}

impl App for Panel {
    type Message = Message;

    fn start(&mut self, context: &mut AppContext<Self>) {
        self.sender = Some(context.sender());
        // The clock ticks on the second.
        context.add_timer(Duration::from_secs(1), |app: &mut Panel, context| {
            for (window, label) in app.panels.values() {
                if let Some(gui) = context.gui(*window) {
                    label.set_text(gui, &clock());
                }
            }
            Some(Duration::from_secs(1))
        });
    }
    fn message(&mut self, context: &mut AppContext<Self>, message: Message) {
        match message {
            Message::Notify => self.open_bubble(context),
            Message::CloseBubble => self.close_bubble(context),
            Message::Quit => context.exit(),
        }
    }
}

impl ShellApp for Panel {
    fn output_added(&mut self, context: &mut AppContext<Self>, output: &WlOutput) {
        self.open_panel(context, output);
    }
    fn output_removed(&mut self, _: &mut AppContext<Self>, output: &WlOutput) {
        self.panels.remove(output);
    }
    fn surface_closed(&mut self, context: &mut AppContext<Self>, surface: WindowId) {
        self.panels.retain(|_, (panel, _)| *panel != surface);
        if self.bubble == Some(surface) {
            self.close_bubble(context);
        }
    }
}

pub fn main() {
    let extension = Extension::from_bytes("panel extension", EXTENSION).unwrap();
    let themes = Themes::built_in()
        .extend(&extension)
        .unwrap()
        .with_roles(ROLES)
        .unwrap();
    silica_wayland::run_shell(themes, Panel::default());
}
