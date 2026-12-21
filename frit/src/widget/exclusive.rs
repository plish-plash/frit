use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use crate::*;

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
    /// What a button that was activated queues, once it is on: turns the others off and calls the handler. The
    /// button's index is looked up when it runs, since buttons can be added and removed. Nothing happens if it was
    /// removed.
    pub(super) activated: EventFn<Rc<ExclusiveGroup<K>>, Button<K>>,
    /// What a button queues to select its neighbor, with how far to step.
    pub(super) select_neighbor: EventFn<(Rc<ExclusiveGroup<K>>, isize), Button<K>>,
    pub(super) buttons: RefCell<Vec<WidgetId<Button<K>>>>,
    /// How many buttons are on, so that buttons know whether they are focusable. A button deleted while on is counted
    /// off only if it was [removed](Self::remove) first.
    pub(super) on_count: Cell<usize>,
}

impl<K: 'static> ExclusiveGroup<K> {
    /// Creates an empty group, which calls `on_selected` with the index of the button that was selected.
    pub(crate) fn new<F>(on_selected: F) -> Rc<Self>
    where
        F: Fn(EventContext<Button<K>>, usize) + 'static,
    {
        let activated = EventFn::new(move |mut context: EventContext<Button<K>>, group: Rc<Self>| {
            let Some(index) = group.index_of(context.widget()) else {
                return;
            };
            group.select(context.gui(), index);
            on_selected(context, index);
        });
        // Selects the nearest enabled button `step` away from the one that queued this, wrapping around, and focuses
        // it.
        let select_neighbor = EventFn::new(
            |mut context: EventContext<Button<K>>, (group, step): (Rc<Self>, isize)| {
                let Some(index) = group.index_of(context.widget()) else {
                    return;
                };
                let buttons = group.buttons();
                let count = buttons.len() as isize;
                let gui = context.gui();
                let target = (1..count)
                    .map(|offset| (index as isize + step * offset).rem_euclid(count) as usize)
                    .find(|other| gui.is_enabled(buttons[*other]));
                let Some(target) = target else {
                    return;
                };
                group.select(gui, target);
                gui.set_focus_from_keyboard(buttons[target]);
                context
                    .executor()
                    .queue_from(buttons[target], &group.activated, group.clone());
            },
        );
        Rc::new(ExclusiveGroup {
            activated,
            select_neighbor,
            buttons: RefCell::new(Vec::new()),
            on_count: Cell::new(0),
        })
    }
    /// The buttons, in order.
    pub(crate) fn buttons(&self) -> Vec<WidgetId<Button<K>>> {
        self.buttons.borrow().clone()
    }
    /// The index of `button`, or `None` if it isn't in the group (any more).
    pub(crate) fn index_of(&self, button: WidgetId<Button<K>>) -> Option<usize> {
        self.buttons.borrow().iter().position(|other| *other == button)
    }
    /// The index of the button that is on, if one is.
    pub(crate) fn selected(&self, gui: &Gui) -> Option<usize> {
        self.buttons.borrow().iter().position(|button| button.is_on(gui))
    }
    /// Turns the button at `index` on and the others off, without calling the handler.
    pub(crate) fn select(&self, gui: &mut Gui, index: usize) {
        for (other, button) in self.buttons.borrow().iter().enumerate() {
            button.set_on(gui, other == index);
        }
    }
    /// Takes the button at `index` out of the group, turning it off, and returns it, to be deleted. If it was on, none
    /// is until another is [selected](Self::select).
    pub(crate) fn remove(&self, gui: &mut Gui, index: usize) -> WidgetId<Button<K>> {
        let button = self.buttons.borrow_mut().remove(index);
        button.set_on(gui, false);
        button
    }
}
