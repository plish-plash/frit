//! An app written against `frit-app`'s [`App`] trait: a stopwatch whose worker thread ticks it with messages.
//!
//! - [`App::start`] opens the window and starts the worker thread, which sends the app a message every tenth of a
//!   second through a [`MessageSender`](frit_app::MessageSender).
//! - The buttons' handlers and [`App::message`] only change the app, which handlers reach as their state, with
//!   [`EventContext::app`]. The time and the first button's label follow it.
//! - [`App::unhandled_key`] quits on Escape, which no widget uses.
//!
//! Run it with `cargo run -p frit-winit --example messages`.

use std::{thread, time::Duration};

use frit::*;
use frit_app::{App, AppContext, WindowId, WindowOptions};

/// A tenth of a second passed.
struct Tick;

#[derive(Default)]
struct Stopwatch {
    /// Tenths of a second counted.
    tenths: u32,
    running: bool,
}

impl Stopwatch {
    fn build(gui: &mut Gui) -> NodeId {
        let time = Label::builder("").font(FontRole::TITLE).build(gui);
        time.follow(gui, |stopwatch: &Stopwatch| {
            format!("{}.{} s", stopwatch.tenths / 10, stopwatch.tenths % 10)
        });
        let start = Button::builder("Start").build(gui, |mut context| {
            let stopwatch = context.app::<Stopwatch>();
            stopwatch.running = !stopwatch.running;
        });
        gui.follow_state(start, move |gui, stopwatch: &Stopwatch| {
            start.set_label(gui, if stopwatch.running { "Stop" } else { "Start" });
        });
        let reset = Button::builder("Reset").build(gui, |mut context| context.app::<Stopwatch>().tenths = 0);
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
        context.open_window(&options, Stopwatch::build);
        let sender = context.sender();
        thread::spawn(move || {
            // Sending fails once the app has exited.
            while sender.send(Tick).is_ok() {
                thread::sleep(Duration::from_millis(100));
            }
        });
    }
    fn message(&mut self, _context: &mut AppContext<Self>, Tick: Tick) {
        if self.running {
            self.tenths += 1;
        }
    }
    fn unhandled_key(&mut self, context: &mut AppContext<Self>, _window: WindowId, key: KeyInput) {
        if key.is_first_press(Key::Escape) {
            context.exit();
        }
    }
}

fn main() {
    frit_winit::run_app(Themes::built_in(), Stopwatch::default());
}
