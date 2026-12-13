//! An app written against `silica-app`'s [`App`] trait: a stopwatch whose worker thread ticks it with messages.
//!
//! - [`App::start`] opens the window and starts the worker thread, which sends the app a message every tenth of a
//!   second through a [`MessageSender`](silica_app::MessageSender).
//! - [`App::message`] updates the window's GUI through the [`AppContext`].
//! - The buttons' handlers reach the app as their state, with [`EventContext::app`].
//! - [`App::unhandled_key`] quits on Escape, which no widget uses.
//!
//! Run it with `cargo run -p silica-winit --example messages`.

use std::{thread, time::Duration};

use silica_app::{App, AppContext, WindowId, WindowOptions};
use silica_gui::*;

/// A tenth of a second passed.
struct Tick;

#[derive(Default)]
struct Stopwatch {
    window: Option<WindowId>,
    time: Option<WidgetId<Label>>,
    /// Tenths of a second counted.
    tenths: u32,
    running: bool,
}

impl Stopwatch {
    fn text(&self) -> String {
        format!("{}.{} s", self.tenths / 10, self.tenths % 10)
    }
    fn build(&mut self, gui: &mut Gui) -> NodeId {
        let time = Label::builder(&self.text()).font(FontRole::TITLE).build(gui);
        self.time = Some(time);
        let start = Button::checkbox_builder("Running").build(gui, |mut context, running| {
            context.app::<Stopwatch>().running = running;
        });
        let reset = Button::builder("Reset").build(gui, move |mut context| {
            let stopwatch = context.app::<Stopwatch>();
            stopwatch.tenths = 0;
            let text = stopwatch.text();
            time.set_text(context.gui(), &text);
        });
        let buttons = Gui::row()
            .gap(MetricRole::SPACING_RELATED)
            .child(start)
            .child(reset)
            .build(gui);
        Gui::column()
            .gap(MetricRole::SPACING_UNRELATED)
            .child(time)
            .child(buttons)
            .build(gui)
    }
}

impl App for Stopwatch {
    type Message = Tick;

    fn start(&mut self, context: &mut AppContext<Self>) {
        let options = WindowOptions::new("Stopwatch").size(LogicalSize::new(300, 140));
        self.window = context.open_window(&options, |gui| self.build(gui));
        let sender = context.sender();
        thread::spawn(move || {
            // Sending fails once the app has exited.
            while sender.send(Tick).is_ok() {
                thread::sleep(Duration::from_millis(100));
            }
        });
    }
    fn message(&mut self, context: &mut AppContext<Self>, Tick: Tick) {
        if !self.running {
            return;
        }
        self.tenths += 1;
        if let (Some(window), Some(time)) = (self.window, self.time)
            && let Some(gui) = context.gui(window)
        {
            time.set_text(gui, &self.text());
        }
    }
    fn unhandled_key(&mut self, context: &mut AppContext<Self>, _window: WindowId, key: KeyInput) {
        if key.is_first_press(Key::Escape) {
            context.exit();
        }
    }
}

fn main() {
    silica_winit::run_app(Themes::built_in(), Stopwatch::default());
}
