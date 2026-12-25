use crate::*;

/// Follows the pointer over a widget whose content is dragged around, such as a [`Canvas`]: which button holds the
/// pointer, how far it moved, and whether a press was a click or a drag.
///
/// The primary and the middle button hold the pointer until they are released. The secondary button opens the context
/// menu, so it never does.
#[derive(Default)]
pub(crate) struct PointerHold {
    /// Whether the pointer was over the widget at the last event.
    hovered: bool,
    held: Option<PointerButton>,
    /// Whether the pointer moved far enough since the press for a drag.
    dragged: bool,
    /// Where the pointer was, from the top left corner of the widget's content box, up to which movement was reported.
    pointer: PhysicalPoint,
}

/// What a pointer event did, from [`PointerHold::update`].
pub(crate) enum PointerAction {
    /// The pointer isn't over the content. `left` if it was at the last event.
    Outside { left: bool },
    /// It moved, by this much since the last time. While a button is held that is zero until it is a drag, and then
    /// makes up for it, so that a click doesn't nudge what a drag moves.
    Moved(PhysicalVector),
    /// A button went down.
    Down { button: PointerButton, clicks: u32 },
    /// A button went up. `held` is the one that held the pointer until now, and `click` whether it was this one,
    /// without a drag.
    Up {
        button: PointerButton,
        held: Option<PointerButton>,
        click: bool,
    },
    /// Something else, such as the wheel, happened over the content.
    Other,
}

impl PointerHold {
    /// The button that holds the pointer.
    pub fn held(&self) -> Option<PointerButton> {
        self.held
    }
    /// Where the pointer was at the last event, from the top left corner of the widget's content box.
    pub fn pointer(&self) -> PhysicalPoint {
        self.pointer
    }
    /// Takes a pointer event of a widget that [blocks](Self::blocks) those over it. Captures the pointer when a button
    /// that holds it is pressed.
    pub fn update(&mut self, input: &GuiInput, context: &mut InputContext) -> PointerAction {
        let rect = context.area().content_rect;
        if !input.captured {
            // The capture can end without a release, such as when a dialog opens.
            self.held = None;
            if !input.pointer_over(rect) {
                return PointerAction::Outside {
                    left: std::mem::take(&mut self.hovered),
                };
            }
        }
        let pointer = input.pointer - rect.origin.to_vector();
        let first = !std::mem::replace(&mut self.hovered, true);
        let mut moved = PhysicalVector::zero();
        let far = (pointer - self.pointer).to_f32().length() >= context.drag_distance();
        if self.held.is_none() || self.dragged || far {
            self.dragged = self.held.is_some();
            // It didn't move here from where it left the widget.
            if !first {
                moved = pointer - self.pointer;
            }
            self.pointer = pointer;
        }
        match input.event {
            InputKind::PointerMove => PointerAction::Moved(moved),
            InputKind::PointerDown { button, clicks } => {
                if self.held.is_none() && matches!(button, PointerButton::Primary | PointerButton::Middle) {
                    self.held = Some(button);
                    self.dragged = false;
                    context.capture_pointer();
                }
                PointerAction::Down { button, clicks }
            }
            InputKind::PointerUp { button } => {
                let held = self.held;
                let ends = held == Some(button);
                if ends {
                    self.held = None;
                }
                PointerAction::Up {
                    button,
                    held,
                    click: ends && !self.dragged,
                }
            }
            _ => PointerAction::Other,
        }
    }
    /// What the widget returns for a pointer event: it takes those over it, its frame included, so that clicks don't
    /// fall through it, and those of a held button anywhere.
    pub fn blocks(input: &GuiInput, area: &Area) -> InputAction {
        if input.captured || input.pointer_over(area.border_rect()) {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    }
}
