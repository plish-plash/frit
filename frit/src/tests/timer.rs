//! Widget timers: the host asks when the next one is due and runs them; a text field's caret blinks, and a spin box's
//! buttons repeat while held.

use std::time::Duration;

use web_time::Instant;

use super::*;

/// Runs the timers that are due by `after` from now, as a host does once that time has come.
fn run_timers(gui: &mut Gui, after: Duration) {
    gui.handle_timers(Instant::now() + after).execute(gui, &mut ());
}

#[test]
fn a_focused_text_fields_caret_blinks() {
    let mut gui = test_gui();
    let field = TextField::builder("Name").build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into()]);
    assert_eq!(gui.next_timer(), None);
    gui.set_focus(field);
    let shown = |gui: &Gui| gui.get_widget(field).unwrap().caret_shown;
    let due = gui.next_timer().expect("blinking once focused");
    assert!(due > Instant::now());
    // Not yet due: nothing changes.
    run_timers(&mut gui, Duration::ZERO);
    assert!(shown(&gui));
    run_timers(&mut gui, Duration::from_secs(1));
    assert!(!shown(&gui));
    assert!(gui.needs_redraw());
    run_timers(&mut gui, Duration::from_secs(1));
    assert!(shown(&gui));
    // Typing shows it at once.
    run_timers(&mut gui, Duration::from_secs(1));
    send(&mut gui, InputEvent::Text("a".to_string()));
    assert!(shown(&gui));

    // Without the focus, it stops.
    gui.clear_focus();
    run_timers(&mut gui, Duration::from_secs(1));
    assert_eq!(gui.next_timer(), None);
}

#[test]
fn a_caret_blinks_only_while_the_window_has_the_keyboard() {
    let mut gui = test_gui();
    let field = TextField::builder("Name").build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into()]);
    // Focused while the window doesn't have the keyboard, or losing it later: at most the timer already set is run.
    gui.set_window_active(false);
    gui.set_focus(field);
    run_timers(&mut gui, Duration::from_secs(1));
    assert_eq!(gui.next_timer(), None);
    gui.set_window_active(true);
    run_timers(&mut gui, Duration::from_secs(1));
    assert!(!gui.get_widget(field).unwrap().caret_shown);
    gui.set_window_active(false);
    run_timers(&mut gui, Duration::from_secs(1));
    assert_eq!(gui.next_timer(), None);
    // It is shown at once when the keyboard is back.
    gui.set_window_active(true);
    assert!(gui.get_widget(field).unwrap().caret_shown);
    assert!(gui.next_timer().is_some());
}

#[test]
fn a_held_spin_box_button_repeats_until_released() {
    let mut gui = test_gui();
    let spin = SpinBox::builder("Count", 0.0..=50.0)
        .value(10.0)
        .build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[spin.into()]);
    let up = gui.children(gui.children(spin)[1])[0];
    let center = gui.get_area(up).unwrap().content_rect.center();
    send(&mut gui, InputEvent::MouseMotion(center));
    // It steps when pressed, and again while held.
    send(&mut gui, press());
    assert_eq!(spin.value(&gui), 11.0);
    run_timers(&mut gui, Duration::from_secs(1));
    assert_eq!(spin.value(&gui), 12.0);
    run_timers(&mut gui, Duration::from_secs(1));
    assert_eq!(spin.value(&gui), 13.0);
    // Releasing doesn't step again, and stops it.
    send(&mut gui, release());
    run_timers(&mut gui, Duration::from_secs(1));
    assert_eq!(spin.value(&gui), 13.0);
    assert_eq!(gui.next_timer(), None);
}

#[test]
fn a_deleted_widgets_timer_is_forgotten() {
    let mut gui = test_gui();
    let field = TextField::builder("Name").build(&mut gui, |_, _| {});
    column_gui(&mut gui, &[field.into()]);
    gui.set_focus(field);
    assert!(gui.next_timer().is_some());
    gui.delete(field);
    assert_eq!(gui.next_timer(), None);
}
