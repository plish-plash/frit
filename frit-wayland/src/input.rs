//! Converting Wayland input (xkbcommon keysyms, evdev buttons and key codes) into frit's.

use frit::{CursorIcon, Key, Modifiers, PointerButton};
use smithay_client_toolkit::seat::{
    keyboard::{self, Keysym},
    pointer,
};
use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;

/// A Wayland key event, as frit sees it.
pub(crate) struct KeyboardEvent {
    pub key: Option<Key>,
    pub modifiers: Modifiers,
    pub pressed: bool,
    pub repeat: bool,
}

impl frit::KeyboardEvent for KeyboardEvent {
    fn key(&self) -> Option<Key> {
        self.key
    }
    fn modifiers(&self) -> Modifiers {
        self.modifiers
    }
    fn is_pressed(&self) -> bool {
        self.pressed
    }
    fn is_repeat(&self) -> bool {
        self.repeat
    }
}

/// A Wayland pointer button event, as frit sees it.
pub(crate) struct MouseButtonEvent {
    pub button: u32,
    pub pressed: bool,
}

// From linux/input-event-codes.h.
pub(crate) const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
// Most mice send these two for their side buttons, and some the two after them.
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;
const BTN_FORWARD: u32 = 0x115;
const BTN_BACK: u32 = 0x116;

impl frit::MouseButtonEvent for MouseButtonEvent {
    fn button(&self) -> PointerButton {
        // The compositor has already swapped the buttons for left-handed users.
        match self.button {
            BTN_LEFT => PointerButton::Primary,
            BTN_RIGHT => PointerButton::Secondary,
            BTN_MIDDLE => PointerButton::Middle,
            BTN_SIDE | BTN_BACK => PointerButton::Back,
            BTN_EXTRA | BTN_FORWARD => PointerButton::Forward,
            _ => PointerButton::Other,
        }
    }
    fn is_pressed(&self) -> bool {
        self.pressed
    }
}

pub(crate) type InputEvent = frit::InputEvent<KeyboardEvent, MouseButtonEvent>;

pub(crate) fn modifiers(modifiers: &keyboard::Modifiers) -> Modifiers {
    Modifiers {
        shift: modifiers.shift,
        ctrl: modifiers.ctrl,
        alt: modifiers.alt,
        logo: modifiers.logo,
    }
}

/// The frit key for a key event, by [`Key::for_shortcut`]: the keysym the layout gives, then the key's position.
pub(crate) fn key(keysym: Keysym, raw_code: u32) -> Option<Key> {
    Key::for_shortcut(named_key(keysym), keysym.key_char(), physical_key(raw_code))
}

fn named_key(keysym: Keysym) -> Option<Key> {
    Some(match keysym {
        Keysym::Return | Keysym::KP_Enter => Key::Enter,
        Keysym::Escape => Key::Escape,
        Keysym::Tab | Keysym::ISO_Left_Tab => Key::Tab,
        Keysym::space => Key::Space,
        Keysym::BackSpace => Key::Backspace,
        Keysym::Delete | Keysym::KP_Delete => Key::Delete,
        Keysym::Insert | Keysym::KP_Insert => Key::Insert,
        Keysym::Menu => Key::ContextMenu,
        Keysym::Home | Keysym::KP_Home => Key::Home,
        Keysym::End | Keysym::KP_End => Key::End,
        Keysym::Page_Up | Keysym::KP_Page_Up => Key::PageUp,
        Keysym::Page_Down | Keysym::KP_Page_Down => Key::PageDown,
        Keysym::Up | Keysym::KP_Up => Key::ArrowUp,
        Keysym::Down | Keysym::KP_Down => Key::ArrowDown,
        Keysym::Left | Keysym::KP_Left => Key::ArrowLeft,
        Keysym::Right | Keysym::KP_Right => Key::ArrowRight,
        Keysym::F1 => Key::F1,
        Keysym::F2 => Key::F2,
        Keysym::F3 => Key::F3,
        Keysym::F4 => Key::F4,
        Keysym::F5 => Key::F5,
        Keysym::F6 => Key::F6,
        Keysym::F7 => Key::F7,
        Keysym::F8 => Key::F8,
        Keysym::F9 => Key::F9,
        Keysym::F10 => Key::F10,
        Keysym::F11 => Key::F11,
        Keysym::F12 => Key::F12,
        _ => return None,
    })
}

/// The key in the same position on a US keyboard, by evdev key code.
fn physical_key(code: u32) -> Option<Key> {
    const ROWS: [(u32, &str); 4] = [
        (2, "1234567890"),
        (16, "qwertyuiop"),
        (30, "asdfghjkl"),
        (44, "zxcvbnm"),
    ];
    let alphanumeric = ROWS.iter().find_map(|&(start, keys)| {
        let index = code.checked_sub(start)? as usize;
        keys.chars().nth(index).and_then(Key::from_alphanumeric)
    });
    if alphanumeric.is_some() {
        return alphanumeric;
    }
    Some(match code {
        12 => Key::Minus,
        13 => Key::Equal,
        26 => Key::BracketLeft,
        27 => Key::BracketRight,
        39 => Key::Semicolon,
        40 => Key::Quote,
        41 => Key::Backquote,
        43 => Key::Backslash,
        51 => Key::Comma,
        52 => Key::Period,
        53 => Key::Slash,
        _ => return None,
    })
}

/// The cursor for resizing a window from `edge`.
pub(crate) fn resize_cursor(edge: ResizeEdge) -> pointer::CursorIcon {
    use pointer::CursorIcon as C;
    match edge {
        ResizeEdge::Top => C::NResize,
        ResizeEdge::Bottom => C::SResize,
        ResizeEdge::Left => C::WResize,
        ResizeEdge::Right => C::EResize,
        ResizeEdge::TopLeft => C::NwResize,
        ResizeEdge::TopRight => C::NeResize,
        ResizeEdge::BottomLeft => C::SwResize,
        ResizeEdge::BottomRight => C::SeResize,
        _ => C::Default,
    }
}

/// The cursor-shape name for a frit cursor.
pub(crate) fn cursor_icon(cursor: CursorIcon) -> pointer::CursorIcon {
    use pointer::CursorIcon as C;
    match cursor {
        CursorIcon::Pointer => C::Pointer,
        CursorIcon::Text => C::Text,
        CursorIcon::NotAllowed => C::NotAllowed,
        CursorIcon::Move => C::Move,
        CursorIcon::Grab => C::Grab,
        CursorIcon::Grabbing => C::Grabbing,
        CursorIcon::Copy => C::Copy,
        CursorIcon::NoDrop => C::NoDrop,
        CursorIcon::ResizeHorizontal => C::EwResize,
        CursorIcon::ResizeVertical => C::NsResize,
        CursorIcon::ResizeDiagonal => C::NwseResize,
        CursorIcon::ResizeAntiDiagonal => C::NeswResize,
        _ => C::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_follow_the_layout_then_the_position() {
        assert_eq!(key(Keysym::c, 46), Some(Key::C));
        // Cyrillic "es" is on the C key.
        assert_eq!(key(Keysym::Cyrillic_es, 46), Some(Key::C));
        // Z is where Y is on a German keyboard.
        assert_eq!(key(Keysym::z, 21), Some(Key::Z));
        assert_eq!(key(Keysym::Return, 28), Some(Key::Enter));
        assert_eq!(key(Keysym::exclam, 2), Some(Key::Digit1));
        assert_eq!(key(Keysym::minus, 12), Some(Key::Minus));
    }
}
