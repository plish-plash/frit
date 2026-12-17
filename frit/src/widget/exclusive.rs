use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use crate::*;

/// What a group's button queues to select its neighbor: the group, the button's index and how far to step.
type SelectNeighbor<K> = EventFn<(Rc<ExclusiveGroup<K>>, usize, isize), Button<K>>;

/// A group of buttons where one is on at a time: the tabs of a [`TabView`], or the segments of a single-selection
/// [`SegmentedControl`].
///
/// Activating a button that is off turns it on and the others off, then calls the group's handler with the button's
/// index; activating the button that is on does nothing. The handler's [`widget`](EventContext::widget) is the button
/// that was activated.
///
/// From the keyboard, the group is a single stop for Tab, and the arrow keys select the previous or next button, which
/// calls the handler too.
pub(crate) struct ExclusiveGroup<K> {
    pub(super) deselect_others: EventFn<(Rc<ExclusiveGroup<K>>, usize), Button<K>>,
    pub(super) select_neighbor: SelectNeighbor<K>,
    pub(super) on_selected: EventFn<usize, Button<K>>,
    pub(super) buttons: RefCell<Vec<WidgetId<Button<K>>>>,
    /// How many buttons are on, so that buttons know whether they are focusable. A button deleted while on isn't
    /// counted off.
    pub(super) on_count: Cell<usize>,
}

impl<K: 'static> ExclusiveGroup<K> {
    /// Creates an empty group, which calls `on_selected` with the index of the button that was selected.
    pub(crate) fn new<F>(on_selected: F) -> Rc<Self>
    where
        F: Fn(EventContext<Button<K>>, usize) + 'static,
    {
        let deselect_others = EventFn::new(
            |mut context: EventContext<Button<K>>, (group, index): (Rc<Self>, usize)| {
                for (other_index, other_button) in group.buttons.borrow().iter().enumerate() {
                    if other_index != index {
                        other_button.set_on(context.gui(), false);
                    }
                }
            },
        );
        // Selects the nearest enabled button `step` away from the one at `index`, wrapping around, and focuses it.
        let select_neighbor = EventFn::new(
            |mut context: EventContext<Button<K>>, (group, index, step): (Rc<Self>, usize, isize)| {
                let buttons = group.buttons.borrow().clone();
                let count = buttons.len() as isize;
                let gui = context.gui();
                let target = (1..count)
                    .map(|offset| (index as isize + step * offset).rem_euclid(count) as usize)
                    .find(|other| gui.is_enabled(buttons[*other]));
                let Some(target) = target else {
                    return;
                };
                for (other_index, button) in buttons.iter().enumerate() {
                    button.set_on(gui, other_index == target);
                }
                gui.set_focus_from_keyboard(buttons[target]);
                context
                    .executor()
                    .queue_from(buttons[target], &group.on_selected, target);
            },
        );
        Rc::new(ExclusiveGroup {
            deselect_others,
            select_neighbor,
            on_selected: EventFn::new(on_selected),
            buttons: RefCell::new(Vec::new()),
            on_count: Cell::new(0),
        })
    }
}
