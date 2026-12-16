//! Converting winit's events into silica's input events. Public, so that other hosts built on winit can use it.

use silica_gui::{CursorIcon, Key as SilicaKey, Modifiers, PhysicalPoint, PointerButton, WheelDelta, typed_text};
use winit::{
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey},
};

/// A winit key event, as silica sees it. Synthetic key events (sent when the window gains focus with keys held) aren't
/// converted.
pub struct KeyboardEvent {
    state: ElementState,
    repeat: bool,
    physical_key: KeyCode,
    logical_key: Key,
    modifiers: ModifiersState,
}

impl KeyboardEvent {
    /// The physical key, independent of the keyboard layout.
    pub fn physical_key(&self) -> KeyCode {
        self.physical_key
    }
    /// The key as the keyboard layout names it.
    pub fn logical_key(&self) -> &Key {
        &self.logical_key
    }
}
impl silica_gui::KeyboardEvent for KeyboardEvent {
    fn key(&self) -> Option<SilicaKey> {
        shortcut_key(&self.logical_key, self.physical_key)
    }
    fn modifiers(&self) -> Modifiers {
        silica_modifiers(self.modifiers)
    }
    fn is_pressed(&self) -> bool {
        self.state == ElementState::Pressed
    }
    fn is_repeat(&self) -> bool {
        self.repeat
    }
}

/// The silica key for a key event, by [`SilicaKey::for_shortcut`]: the logical key is used for letters and digits,
/// since unlike the text it produces, it is still the character when Ctrl is held.
fn shortcut_key(logical_key: &Key, physical_key: KeyCode) -> Option<SilicaKey> {
    let (named, character) = match logical_key {
        Key::Character(text) => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => (None, Some(c)),
                _ => (None, None),
            }
        }
        Key::Named(named) => (named_key(*named), None),
        _ => (None, None),
    };
    SilicaKey::for_shortcut(named, character, physical_shortcut_key(physical_key))
}

fn named_key(key: NamedKey) -> Option<SilicaKey> {
    use SilicaKey as K;
    Some(match key {
        NamedKey::Enter => K::Enter,
        NamedKey::Escape => K::Escape,
        NamedKey::Tab => K::Tab,
        NamedKey::Space => K::Space,
        NamedKey::Backspace => K::Backspace,
        NamedKey::Delete => K::Delete,
        NamedKey::Insert => K::Insert,
        NamedKey::ContextMenu => K::ContextMenu,
        NamedKey::Home => K::Home,
        NamedKey::End => K::End,
        NamedKey::PageUp => K::PageUp,
        NamedKey::PageDown => K::PageDown,
        NamedKey::ArrowUp => K::ArrowUp,
        NamedKey::ArrowDown => K::ArrowDown,
        NamedKey::ArrowLeft => K::ArrowLeft,
        NamedKey::ArrowRight => K::ArrowRight,
        NamedKey::F1 => K::F1,
        NamedKey::F2 => K::F2,
        NamedKey::F3 => K::F3,
        NamedKey::F4 => K::F4,
        NamedKey::F5 => K::F5,
        NamedKey::F6 => K::F6,
        NamedKey::F7 => K::F7,
        NamedKey::F8 => K::F8,
        NamedKey::F9 => K::F9,
        NamedKey::F10 => K::F10,
        NamedKey::F11 => K::F11,
        NamedKey::F12 => K::F12,
        _ => return None,
    })
}

fn physical_shortcut_key(key: KeyCode) -> Option<SilicaKey> {
    use SilicaKey as K;
    Some(match key {
        KeyCode::KeyA => K::A,
        KeyCode::KeyB => K::B,
        KeyCode::KeyC => K::C,
        KeyCode::KeyD => K::D,
        KeyCode::KeyE => K::E,
        KeyCode::KeyF => K::F,
        KeyCode::KeyG => K::G,
        KeyCode::KeyH => K::H,
        KeyCode::KeyI => K::I,
        KeyCode::KeyJ => K::J,
        KeyCode::KeyK => K::K,
        KeyCode::KeyL => K::L,
        KeyCode::KeyM => K::M,
        KeyCode::KeyN => K::N,
        KeyCode::KeyO => K::O,
        KeyCode::KeyP => K::P,
        KeyCode::KeyQ => K::Q,
        KeyCode::KeyR => K::R,
        KeyCode::KeyS => K::S,
        KeyCode::KeyT => K::T,
        KeyCode::KeyU => K::U,
        KeyCode::KeyV => K::V,
        KeyCode::KeyW => K::W,
        KeyCode::KeyX => K::X,
        KeyCode::KeyY => K::Y,
        KeyCode::KeyZ => K::Z,
        KeyCode::Digit0 => K::Digit0,
        KeyCode::Digit1 => K::Digit1,
        KeyCode::Digit2 => K::Digit2,
        KeyCode::Digit3 => K::Digit3,
        KeyCode::Digit4 => K::Digit4,
        KeyCode::Digit5 => K::Digit5,
        KeyCode::Digit6 => K::Digit6,
        KeyCode::Digit7 => K::Digit7,
        KeyCode::Digit8 => K::Digit8,
        KeyCode::Digit9 => K::Digit9,
        KeyCode::Minus => K::Minus,
        KeyCode::Equal => K::Equal,
        KeyCode::Comma => K::Comma,
        KeyCode::Period => K::Period,
        KeyCode::Slash => K::Slash,
        KeyCode::Backslash => K::Backslash,
        KeyCode::Semicolon => K::Semicolon,
        KeyCode::Quote => K::Quote,
        KeyCode::Backquote => K::Backquote,
        KeyCode::BracketLeft => K::BracketLeft,
        KeyCode::BracketRight => K::BracketRight,
        _ => return None,
    })
}

/// A winit mouse button event, as silica sees it.
pub struct MouseButtonEvent(MouseButton, ElementState);

impl MouseButtonEvent {
    /// The silica event for a winit mouse button changing state.
    pub fn new(button: MouseButton, state: ElementState) -> Self {
        MouseButtonEvent(button, state)
    }
}

impl MouseButtonEvent {
    /// Which button changed.
    pub fn button(&self) -> MouseButton {
        self.0
    }
}
impl silica_gui::MouseButtonEvent for MouseButtonEvent {
    fn button(&self) -> PointerButton {
        // The platform has already swapped the buttons for left-handed users.
        match self.0 {
            MouseButton::Left => PointerButton::Primary,
            MouseButton::Right => PointerButton::Secondary,
            MouseButton::Middle => PointerButton::Middle,
            MouseButton::Back => PointerButton::Back,
            MouseButton::Forward => PointerButton::Forward,
            _ => PointerButton::Other,
        }
    }
    fn is_pressed(&self) -> bool {
        self.1.is_pressed()
    }
}

/// Silica input events with winit's keyboard and mouse button events.
pub type InputEvent = silica_gui::InputEvent<KeyboardEvent, MouseButtonEvent>;

impl KeyboardEvent {
    /// The silica event for a winit key event, given the modifiers held (from winit's `ModifiersChanged`). `None` for
    /// keys winit can't identify.
    pub fn new(event: &KeyEvent, modifiers: ModifiersState) -> Option<Self> {
        let PhysicalKey::Code(physical_key) = event.physical_key else {
            return None;
        };
        Some(KeyboardEvent {
            state: event.state,
            repeat: event.repeat,
            physical_key,
            logical_key: event.logical_key.clone(),
            modifiers,
        })
    }
}

/// The silica modifiers for winit's.
fn silica_modifiers(modifiers: ModifiersState) -> Modifiers {
    Modifiers {
        shift: modifiers.shift_key(),
        ctrl: modifiers.control_key(),
        alt: modifiers.alt_key(),
        logo: modifiers.super_key(),
    }
}

/// The silica input events for a winit window event, given the modifiers held (from winit's `ModifiersChanged`), in
/// the order to pass them to [`Gui::handle_input`](silica_gui::Gui::handle_input). Most events give none or one; a
/// key press that types text gives the key event and then the text.
///
/// Pointer positions are in physical pixels from the window's top left. Input method (IME) compositions become
/// [`InputEvent::Preedit`] and commits [`InputEvent::Text`]. `ModifiersChanged` becomes
/// [`InputEvent::ModifiersChanged`]; keep its state for the key events that follow too, since winit sends a modifier
/// key's own key event before the `ModifiersChanged` it causes.
pub fn input_events(event: &WindowEvent, modifiers: ModifiersState) -> Vec<InputEvent> {
    match event {
        WindowEvent::CursorMoved { position, .. } => vec![InputEvent::MouseMotion(PhysicalPoint::new(
            position.x as i32,
            position.y as i32,
        ))],
        WindowEvent::CursorLeft { .. } => vec![InputEvent::MouseOut],
        WindowEvent::ModifiersChanged(modifiers) => {
            vec![InputEvent::ModifiersChanged(silica_modifiers(modifiers.state()))]
        }
        WindowEvent::MouseInput { state, button, .. } => {
            vec![InputEvent::MouseButton(MouseButtonEvent::new(*button, *state))]
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let delta = match delta {
                MouseScrollDelta::LineDelta(x, y) => WheelDelta::Lines(euclid::Vector2D::new(*x, *y)),
                MouseScrollDelta::PixelDelta(position) => {
                    WheelDelta::Pixels(euclid::Vector2D::new(position.x as f32, position.y as f32))
                }
            };
            vec![InputEvent::MouseWheel(delta)]
        }
        WindowEvent::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } => {
            let Some(keyboard) = KeyboardEvent::new(event, modifiers) else {
                return Vec::new();
            };
            let text = event
                .state
                .is_pressed()
                .then(|| typed_text(event.text.as_deref(), silica_modifiers(modifiers)))
                .flatten();
            let mut events = vec![InputEvent::Keyboard(keyboard)];
            events.extend(text.map(InputEvent::Text));
            events
        }
        WindowEvent::Ime(ime) => match ime {
            Ime::Preedit(text, cursor) => vec![InputEvent::Preedit {
                text: text.clone(),
                cursor: *cursor,
            }],
            Ime::Commit(text) => vec![InputEvent::Text(text.clone())],
            // A composition still showing when the input method goes away is dropped.
            Ime::Disabled => vec![InputEvent::Preedit {
                text: String::new(),
                cursor: None,
            }],
            Ime::Enabled => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The winit cursor for a silica [`CursorIcon`], for hosts that apply [`Gui::cursor`](silica_gui::Gui::cursor)
/// themselves. [`run`](crate::run) does this for you.
pub fn winit_cursor(cursor: CursorIcon) -> winit::window::CursorIcon {
    use winit::window::CursorIcon as W;
    match cursor {
        CursorIcon::Default => W::Default,
        CursorIcon::Pointer => W::Pointer,
        CursorIcon::Text => W::Text,
        CursorIcon::NotAllowed => W::NotAllowed,
        CursorIcon::Move => W::Move,
        CursorIcon::Copy => W::Copy,
        CursorIcon::NoDrop => W::NoDrop,
        CursorIcon::ResizeHorizontal => W::EwResize,
        CursorIcon::ResizeVertical => W::NsResize,
        CursorIcon::ResizeDiagonal => W::NwseResize,
        CursorIcon::ResizeAntiDiagonal => W::NeswResize,
    }
}

#[cfg(test)]
mod tests {
    use silica_gui::{KeyboardEvent as _, Shortcut};

    use super::*;

    fn press(logical_key: Key, physical_key: KeyCode, modifiers: ModifiersState) -> KeyboardEvent {
        KeyboardEvent {
            state: ElementState::Pressed,
            repeat: false,
            physical_key,
            logical_key,
            modifiers,
        }
    }
    /// The shortcut an event would trigger.
    fn shortcut(event: &KeyboardEvent) -> Option<Shortcut> {
        Some(Shortcut::new(event.modifiers(), event.key()?))
    }

    #[test]
    fn ctrl_shortcut() {
        let event = press(Key::Character("s".into()), KeyCode::KeyS, ModifiersState::CONTROL);
        assert_eq!(shortcut(&event), Some(Shortcut::new(Modifiers::CTRL, SilicaKey::S)));
        let event = press(Key::Character("S".into()), KeyCode::KeyS, ModifiersState::SHIFT);
        assert_eq!(shortcut(&event), Some(Shortcut::new(Modifiers::SHIFT, SilicaKey::S)));
    }

    #[test]
    fn letters_follow_the_layout() {
        // Z is where Y is on a German keyboard.
        let event = press(Key::Character("z".into()), KeyCode::KeyY, ModifiersState::CONTROL);
        assert_eq!(shortcut(&event), Some(Shortcut::new(Modifiers::CTRL, SilicaKey::Z)));
    }

    #[test]
    fn non_latin_keys_use_the_physical_key() {
        let event = press(Key::Character("я".into()), KeyCode::KeyZ, ModifiersState::CONTROL);
        assert_eq!(shortcut(&event), Some(Shortcut::new(Modifiers::CTRL, SilicaKey::Z)));
        let event = press(Key::Character("!".into()), KeyCode::Digit1, ModifiersState::SHIFT);
        assert_eq!(
            shortcut(&event),
            Some(Shortcut::new(Modifiers::SHIFT, SilicaKey::Digit1))
        );
    }

    #[test]
    fn named_keys() {
        let event = press(Key::Named(NamedKey::Escape), KeyCode::Escape, ModifiersState::empty());
        assert_eq!(shortcut(&event), Some(Shortcut::key(SilicaKey::Escape)));
    }

    #[test]
    fn ime_events() {
        let commit = WindowEvent::Ime(Ime::Commit("你".to_string()));
        let events = input_events(&commit, ModifiersState::empty());
        assert!(matches!(events.as_slice(), [InputEvent::Text(text)] if text == "你"));
        let preedit = WindowEvent::Ime(Ime::Preedit("ni".to_string(), Some((2, 2))));
        let events = input_events(&preedit, ModifiersState::empty());
        assert!(matches!(events.as_slice(), [InputEvent::Preedit { text, cursor: Some((2, 2)) }] if text == "ni"));
        assert!(input_events(&WindowEvent::Ime(Ime::Enabled), ModifiersState::empty()).is_empty());
    }

    #[test]
    fn modifier_changes_are_passed_on() {
        let event = WindowEvent::ModifiersChanged(ModifiersState::SHIFT.into());
        let events = input_events(&event, ModifiersState::SHIFT);
        assert!(matches!(events[..], [InputEvent::ModifiersChanged(modifiers)] if modifiers == Modifiers::SHIFT));
    }
}
