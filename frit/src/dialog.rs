//! Modal dialogs: a message box or a confirmation, shown inside the window as a modal popup, or in a window of its own
//! that the host gives it.

use std::{convert::Infallible, marker::PhantomData};

use crate::*;

new_key_type! {
    /// Identifies a [`Dialog`] shown by a [`Gui`], until it is answered.
    pub struct DialogId;
}

/// How the user answered a [`Dialog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialogResponse {
    /// The user pressed the confirming button: OK in a message box, or the action a confirmation asks about.
    Confirmed,
    /// The user chose to go on without the action a confirmation offers, losing what it would have kept
    /// ([`DialogBuilder::discard`]).
    Discarded,
    /// The user pressed Cancel, pressed Escape or closed the dialog's window.
    Cancelled,
}

/// A modal dialog: a message box, which tells the user something, or a confirmation, which asks before an action.
///
/// It has a title, a message, optional details the user can show, and its buttons: OK for a message box, and for a
/// confirmation, the action (such as Save or Delete) and Cancel. The confirming button comes first. Enter presses
/// it, unless the action is [destructive](DialogBuilder::destructive), which is never the default: Cancel then has the
/// focus. Escape cancels.
///
/// Before something that would lose the user's changes, such as closing a document, a confirmation offers to save them,
/// and has a third button to go on [without them](DialogBuilder::discard).
///
/// Show one with [`Dialog::message_builder`] or [`Dialog::confirmation_builder`], from an event handler or from app
/// code. While it is shown, the rest of its window ignores input. The handler given to
/// [`show`](DialogBuilder::show) runs once, with the answer, like any event handler.
///
/// The dialog is a modal popup centered in the window, unless the host gives dialogs windows of their own
/// ([`HostCapabilities::dialog_windows`]), as `frit-wayland` does: the host then builds the dialog in a new window
/// with [`build`](Self::build).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    title: String,
    message: String,
    details: Option<String>,
    /// The confirming button's label: OK for a message box.
    confirm: String,
    /// Whether there is a Cancel button.
    cancel: bool,
    destructive: bool,
    /// The label of the button that goes on without the action, if there is one.
    discard: Option<String>,
}

/// A [`DialogBuilder`] for a message box, with only an OK button.
pub struct MessageBox;
/// A [`DialogBuilder`] for a confirmation, with the action's button and Cancel.
pub struct Confirmation;

/// Builds a [`Dialog`] and shows it. Create one with [`Dialog::message_builder`] or [`Dialog::confirmation_builder`].
#[must_use]
pub struct DialogBuilder<K> {
    dialog: Dialog,
    kind: PhantomData<K>,
}

impl Dialog {
    /// The longest a line of the dialog's text is, in grid units: 100 units are 400 pixels in the built-in themes.
    pub(crate) const MAX_WIDTH: i32 = 100;

    /// The most height the details take with their heading, in grid units, before they scroll: 240 pixels in the
    /// built-in themes. They can be of any length, and the buttons are below them.
    const MAX_DETAILS_HEIGHT: i32 = 60;

    /// A builder for a message box titled `title`, which tells the user `message` and has an OK button.
    pub fn message_builder(title: &str, message: &str) -> DialogBuilder<MessageBox> {
        DialogBuilder::new(title, message, "OK", false)
    }
    /// A builder for a confirmation titled `title`, which asks `message` before an action, with a button for the
    /// action labeled `confirm` (such as "Save" or "Delete", rather than "Yes") and a Cancel button.
    pub fn confirmation_builder(title: &str, message: &str, confirm: &str) -> DialogBuilder<Confirmation> {
        DialogBuilder::new(title, message, confirm, true)
    }
    /// The dialog's title, for its window's title.
    pub fn title(&self) -> &str {
        &self.title
    }
    /// Builds the dialog's content in `gui`, for a host that gives the dialog a window of its own: returns the root
    /// for the window, whose title is the dialog's [`title`](Self::title), so the content has no heading of its own.
    /// When the user answers, the answer goes to the host as a [`HostRequest::DialogResponse`]. The host then closes
    /// the window and gives the answer to the GUI that showed the dialog ([`Gui::respond_to_dialog`]).
    pub fn build(&self, gui: &mut Gui) -> NodeId {
        let (root, confirm, cancel) = self.build_content(gui, Answer::Window);
        self.focus_buttons(gui, confirm, cancel);
        root
    }
    /// Builds the content, whose buttons and Escape answer with `answer`. Returns its root, the confirming button and
    /// the Cancel button.
    fn build_content(&self, gui: &mut Gui, answer: Answer) -> (NodeId, WidgetId<Button>, Option<WidgetId<Button>>) {
        // A window's title bar shows the title, so only a popup shows it as a heading.
        let heading = matches!(answer, Answer::Inline(_))
            .then(|| NodeId::from(Label::builder(&self.title).font(FontRole::HEADING).build(gui)));
        // In documents, so that the user can copy an error, for example. The title names the message.
        let message = document(gui, &self.title, &self.message).build(gui);
        let text = NodeBuilder::new()
            .modify_style(|style| {
                style.direction = Direction::Column;
                style.max_size.width = Limit::Max(Self::MAX_WIDTH);
            })
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
            .children(heading)
            .child(message)
            .build(gui);
        let mut children = vec![text];
        if let Some(details) = &self.details {
            let details = document(gui, "Details", details).build(gui);
            // They scroll within the expander, which is squeezed in a small window.
            let details = ScrollArea::builder()
                .vertical_scroll()
                .fit_height(true)
                .grow()
                .child(details)
                .build(gui);
            let details = Expander::builder("Details")
                .max_width(Self::MAX_WIDTH)
                .max_height(Self::MAX_DETAILS_HEIGHT)
                .shrink(Shrink::Squeeze)
                .child(details)
                .build(gui, |_, _| {});
            children.push(details.into());
        }
        let mut confirm = Button::builder(&self.confirm);
        if self.destructive {
            confirm = confirm.role(CommandRole::DELETE);
        }
        let confirm = confirm.build(gui, move |mut context| {
            answer.send(context.gui(), DialogResponse::Confirmed)
        });
        // Drawn as destructive, since it loses something, so it is never the default.
        let discard = self.discard.as_ref().map(|discard| {
            Button::builder(discard)
                .role(CommandRole::DELETE)
                .build(gui, move |mut context| {
                    answer.send(context.gui(), DialogResponse::Discarded)
                })
        });
        let cancel = self.cancel.then(|| {
            Button::builder("Cancel").build(gui, move |mut context| {
                answer.send(context.gui(), DialogResponse::Cancelled)
            })
        });
        // The confirming button first, at the end of the row.
        let buttons = NodeBuilder::new()
            .modify_style(|style| style.main_align = Align::End)
            .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED))
            .child(confirm)
            .children(discard.map(NodeId::from))
            .children(cancel.map(NodeId::from))
            .build(gui);
        children.push(buttons);
        let escape = EventFn::new(move |mut context: EventContext<DialogContent>, ()| {
            answer.send(context.gui(), DialogResponse::Cancelled);
        });
        // In a window of its own, the window pads the dialog; inline, it is a popup, which pads itself as a window
        // would.
        let inline = matches!(answer, Answer::Inline(_));
        let mut metric_style = MetricStyle::new().gap(MetricRole::SPACING_UNRELATED);
        if inline {
            metric_style = metric_style.padding(MetricRole::WINDOW_PADDING);
        }
        let mut root = NodeBuilder::new()
            .modify_style(|style| style.direction = Direction::Column)
            .metric_style(metric_style)
            .name(&self.title)
            .children(children);
        if inline {
            root = root.surface(SurfaceRole::POPUP);
        }
        let root = root.build_widget(gui, DialogContent { escape });
        (root.into(), confirm, cancel)
    }
    /// Makes the confirming button the default and gives it the focus, or gives Cancel the focus if the action is
    /// destructive.
    fn focus_buttons(&self, gui: &mut Gui, confirm: WidgetId<Button>, cancel: Option<WidgetId<Button>>) {
        match cancel {
            Some(cancel) if self.destructive => {
                gui.set_default_button(None);
                gui.set_focus(cancel);
            }
            _ => {
                gui.set_default_button(Some(confirm));
                gui.set_focus(confirm);
            }
        }
    }
}

/// A document named `name` of the text `text`.
fn document(gui: &mut Gui, name: &str, text: &str) -> DocumentBuilder {
    let text = Paragraph::builder([Span::from(text)]).build(gui, |_, link: Infallible| match link {});
    Document::builder(name).child(text)
}

impl<K> DialogBuilder<K> {
    fn new(title: &str, message: &str, confirm: &str, cancel: bool) -> Self {
        DialogBuilder {
            dialog: Dialog {
                title: title.to_string(),
                message: message.to_string(),
                details: None,
                confirm: confirm.to_string(),
                cancel,
                destructive: false,
                discard: None,
            },
            kind: PhantomData,
        }
    }
    /// Adds `details` in a collapsed [`Expander`] below the message, such as the files an action affects or the text of
    /// an error. They can be of any length: long ones scroll.
    pub fn details(mut self, details: &str) -> Self {
        self.dialog.details = Some(details.to_string());
        self
    }
    /// The dialog, to show later or to compare.
    pub fn dialog(self) -> Dialog {
        self.dialog
    }
    /// Shows the dialog over `gui`'s window, and calls `on_response` with the answer, once, after the user answers.
    /// Like any event handler, it gets the GUI and the app's state.
    pub fn show<F>(self, gui: &mut Gui, on_response: F) -> DialogId
    where
        F: Fn(EventContext, DialogResponse) + 'static,
    {
        gui.show_dialog(self.dialog, EventFn::new(on_response))
    }
}

impl DialogBuilder<Confirmation> {
    /// Makes the action destructive, such as Delete: its button is drawn as [`VisualRole::BUTTON_DELETE`], and isn't
    /// the default button, so Enter doesn't press it; Cancel has the focus instead.
    pub fn destructive(mut self) -> Self {
        self.dialog.destructive = true;
        self
    }
    /// Adds a button labeled `discard` (such as "Discard") between the action's and Cancel, to go on without the
    /// action, which answers [`DialogResponse::Discarded`]. This is for changes that would be lost otherwise: the
    /// action saves them, and Cancel stays with them, unsaved.
    ///
    /// The button is drawn as [`VisualRole::BUTTON_DELETE`], and Enter doesn't press it unless it has the focus: the
    /// action is the default button.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Document;
    /// # impl Document { fn save(&mut self) {} fn close(&mut self) {} }
    /// # fn example(gui: &mut Gui) {
    /// Dialog::confirmation_builder(
    ///     "Save Changes?",
    ///     "Your changes will be lost if you don't save them.",
    ///     "Save",
    /// )
    /// .discard("Discard")
    /// .show(gui, |mut context, response| {
    ///     let document = context.app::<Document>();
    ///     match response {
    ///         DialogResponse::Confirmed => document.save(),
    ///         DialogResponse::Discarded => {}
    ///         DialogResponse::Cancelled => return,
    ///     }
    ///     document.close();
    /// });
    /// # }
    /// ```
    pub fn discard(mut self, discard: &str) -> Self {
        self.dialog.discard = Some(discard.to_string());
        self
    }
}

/// A dialog's window, which a host that gives dialogs windows of their own ([`HostCapabilities::dialog_windows`])
/// opens. The host takes these as [`HostRequest::OpenDialog`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DialogRequest {
    /// The dialog, to answer with [`Gui::respond_to_dialog`].
    pub id: DialogId,
    /// What to show: build it in the new window's GUI with [`Dialog::build`]. Its title is the window's title.
    pub dialog: Dialog,
}

/// A dialog that hasn't been answered yet.
pub(crate) struct ShownDialog {
    on_response: EventFn<DialogResponse>,
    /// The dialog's root, while it is a popup in this GUI.
    popup: Option<NodeId>,
    /// The default button before the dialog, given back when it closes.
    prev_default: Option<WidgetId<Button>>,
}

/// Where a dialog's answer goes.
#[derive(Clone, Copy)]
enum Answer {
    /// To the dialog's handler, in the GUI it is a popup of.
    Inline(DialogId),
    /// To the host, through the dialog window's GUI ([`HostRequest::DialogResponse`]).
    Window,
}

impl Answer {
    fn send(self, gui: &mut Gui, response: DialogResponse) {
        match self {
            Answer::Inline(id) => gui.answer_dialog(id, response),
            Answer::Window => gui.request_host(HostRequest::DialogResponse(response)),
        }
    }
}

impl Gui {
    /// Gives the answer to the dialog `id`, which this GUI showed in a window of its own: its handler is queued. Run
    /// the returned [`EventExecutor`], as after [`handle_input`](Self::handle_input). A host answers
    /// [`DialogResponse::Cancelled`] when the user closes the dialog's window. Does nothing if the dialog was answered
    /// already.
    pub fn respond_to_dialog(&mut self, id: DialogId, response: DialogResponse) -> EventExecutor {
        self.answer_dialog(id, response);
        let mut executor = EventExecutor::new();
        executor.take_events(&mut self.deferred);
        executor
    }
    /// Shows `dialog`, which answers `on_response`.
    fn show_dialog(&mut self, dialog: Dialog, on_response: EventFn<DialogResponse>) -> DialogId {
        self.close_popovers();
        let id = self.dialogs.insert(ShownDialog {
            on_response,
            popup: None,
            prev_default: self.default_button(),
        });
        if self.host.dialog_windows {
            self.request_host(HostRequest::OpenDialog(DialogRequest { id, dialog }));
            return id;
        }
        let (root, confirm, cancel) = dialog.build_content(self, Answer::Inline(id));
        self.dialogs[id].popup = Some(root);
        self.add_popup_centered(root);
        dialog.focus_buttons(self, confirm, cancel);
        id
    }
    /// Answers the dialog `id`: closes it if it is a popup, and queues its handler, which runs with the next events
    /// the host runs, or in the same run if a handler answered.
    fn answer_dialog(&mut self, id: DialogId, response: DialogResponse) {
        let Some(shown) = self.dialogs.remove(id) else {
            return;
        };
        if let Some(root) = shown.popup {
            self.remove_popup(root);
            self.delete(root);
            self.set_default_button(
                shown
                    .prev_default
                    .filter(|button| self.nodes.contains_key((*button).into())),
            );
        }
        self.deferred.queue(&shown.on_response, response);
    }
}

/// The root of a dialog's content: Escape cancels the dialog.
pub(crate) struct DialogContent {
    escape: EventFn<(), DialogContent>,
}

impl Widget for DialogContent {
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        match &input.event {
            InputKind::Key(key) if !input.blocked && key.is_first_press(Key::Escape) => {
                context.queue(&self.escape, ());
                InputAction::Block
            }
            _ => InputAction::Pass,
        }
    }
    fn draw(&mut self, _context: &mut DrawContext) {}
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::AlertDialog);
        node.set_modal();
    }
}
