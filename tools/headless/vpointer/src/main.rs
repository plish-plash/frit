//! A virtual pointer for a wlroots compositor, such as the headless sway started by `tools/headless/start.sh`, which
//! has no input devices of its own.
//!
//! It reads one command per line from stdin:
//!
//! - `move X Y`: moves the pointer to X, Y, in logical pixels from the top left of the output.
//! - `press` and `release`: the left button, or with `middle` or `right` (`press middle`), that button.
//! - `scroll LINES`: turns the wheel, positive towards the user (scrolling down).
//! - `extent WIDTH HEIGHT`: the output's size in logical pixels, which `move` is relative to. The default is 800 × 600,
//!   the size of the output in `sway.conf` at 100%. Send it after changing the output's scale.

use std::{io::BufRead, time::Instant};

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_pointer, wl_registry},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
wayland_client::delegate_noop!(State: ignore ZwlrVirtualPointerManagerV1);
wayland_client::delegate_noop!(State: ignore ZwlrVirtualPointerV1);

/// The Linux input codes of the mouse buttons.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;

fn main() {
    let conn = Connection::connect_to_env().expect("no Wayland display: set WAYLAND_DISPLAY");
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let manager: ZwlrVirtualPointerManagerV1 = globals
        .bind(&qh, 1..=2, ())
        .expect("the compositor doesn't support zwlr_virtual_pointer_manager_v1");
    let pointer = manager.create_virtual_pointer(None, &qh, ());
    queue.roundtrip(&mut State).unwrap();
    let (mut width, mut height) = (800, 600);
    let start = Instant::now();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let words: Vec<&str> = line.split_whitespace().collect();
        let time = start.elapsed().as_millis() as u32;
        let number = |word: &str| word.parse::<i64>().unwrap_or_else(|_| panic!("not a number: {word}"));
        match words.as_slice() {
            ["move", x, y] => {
                let x = number(x).clamp(0, width - 1) as u32;
                let y = number(y).clamp(0, height - 1) as u32;
                pointer.motion_absolute(time, x, y, width as u32, height as u32);
            }
            [action @ ("press" | "release"), button @ ..] => {
                let button = match button {
                    [] => BTN_LEFT,
                    ["middle"] => BTN_MIDDLE,
                    ["right"] => BTN_RIGHT,
                    ["back"] => BTN_SIDE,
                    ["forward"] => BTN_EXTRA,
                    _ => {
                        eprintln!("vpointer: unknown button: {line}");
                        continue;
                    }
                };
                let state = if *action == "press" {
                    wl_pointer::ButtonState::Pressed
                } else {
                    wl_pointer::ButtonState::Released
                };
                pointer.button(time, button, state);
            }
            ["scroll", lines] => {
                let lines = number(lines) as i32;
                pointer.axis_source(wl_pointer::AxisSource::Wheel);
                pointer.axis_discrete(time, wl_pointer::Axis::VerticalScroll, 15.0 * lines as f64, lines);
            }
            ["extent", w, h] => {
                (width, height) = (number(w), number(h));
                continue;
            }
            [] => continue,
            _ => {
                eprintln!("vpointer: unknown command: {line}");
                continue;
            }
        }
        pointer.frame();
        queue.roundtrip(&mut State).unwrap();
    }
}
