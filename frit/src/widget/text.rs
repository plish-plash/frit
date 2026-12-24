use std::{cell::RefCell, marker::PhantomData, ops::Range, time::Duration};

use euclid::SideOffsets2D;
use frit_theme::TextBrush;
use parley::{
    Affinity, BoundingBox, Cursor, Layout, LineHeight, OverflowWrap, PlainEditor, PlainEditorDriver, Selection,
    StyleProperty,
};
use web_time::Instant;
use zeroize::Zeroizing;

use super::{document::HOLD_INTERVAL, scroll::ScrollState};
use crate::{
    text_runs::{TextRun, position_in_runs, text_runs},
    *,
};

/// How long a caret's blink takes: shown for half of it, then hidden for half. GTK's default.
const CARET_BLINK: Duration = Duration::from_millis(1200);
/// How long a caret blinks after it last moved, before it stays shown. GTK's default.
const CARET_BLINK_FOR: Duration = Duration::from_secs(10);

/// Builds a [`TextField`]. Create one with [`TextField::builder`].
///
/// A text field has no text of its own that could name it, so its accessible name is a parameter of
/// [`TextField::builder`], and the handler called when the text changes is a parameter of [`build`](Self::build). The
/// field's minimum width ([`MetricRole::FIELD_MIN_WIDTH`]) and padding ([`MetricRole::FIELD_PADDING`]) come from the
/// theme.
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui) -> WidgetId<TextField> {
/// TextField::builder("Name")
///     .text("Untitled")
///     .build(gui, |_context, text| println!("The name is now {text}"))
/// # }
/// ```
///
/// The type parameter is what kind of field it builds: [`PlainText`] from [`TextField::builder`], or [`Password`] from
/// [`TextField::password_builder`], which can't be multi-line.
#[must_use]
pub struct TextFieldBuilder<K: TextKind = PlainText> {
    node: NodeBuilder,
    name: String,
    text: Zeroizing<String>,
    /// The part of the text selected at first, if the app chose one.
    selection: Option<Range<usize>>,
    rows: Option<u32>,
    font: FontRole,
    on_submit: Option<EventFn<K::Text, TextField<K>>>,
    on_focus_lost: Option<EventFn<K::Text, TextField<K>>>,
    kind: PhantomData<K>,
}

/// A [`TextField`] that shows its text, single-line or multi-line.
pub struct PlainText;
/// A [`TextField`] for a password: single-line, showing a mask character for each character of its text, and not
/// letting its text be copied or cut.
///
/// Its text is cleared from memory when it is replaced, and when the field is deleted, as are the copies it keeps for
/// undo. The copies it gives the app, in its handlers and from [`text`](WidgetId::<TextField<Password>>::text), are
/// [`Zeroizing`], so they are cleared when the app drops them.
pub struct Password;

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::PlainText {}
    impl Sealed for super::Password {}
}

/// The kind of a [`TextField`]: [`PlainText`] or [`Password`].
pub trait TextKind: sealed::Sealed + 'static {
    /// How the field gives its text to the app: a `String`, or for a password, a [`Zeroizing<String>`], which clears
    /// its text from memory when it is dropped.
    type Text: 'static;
    /// Whether the field is a password field.
    #[doc(hidden)]
    const PASSWORD: bool;
    /// The field's text as the app gets it.
    #[doc(hidden)]
    fn app_text(text: Zeroizing<String>) -> Self::Text;
}
impl TextKind for PlainText {
    type Text = String;
    const PASSWORD: bool = false;
    fn app_text(mut text: Zeroizing<String>) -> String {
        // The text isn't secret: hand over the buffer itself.
        std::mem::take(&mut *text)
    }
}
impl TextKind for Password {
    type Text = Zeroizing<String>;
    const PASSWORD: bool = true;
    fn app_text(text: Zeroizing<String>) -> Zeroizing<String> {
        text
    }
}

impl<K: TextKind> TextFieldBuilder<K> {
    fn new(name: &str) -> Self {
        TextFieldBuilder {
            node: NodeBuilder::new()
                .surface(SurfaceRole::FIELD)
                .metric_style(MetricStyle {
                    min_width: Some(MetricRole::FIELD_MIN_WIDTH),
                    padding: Some(MetricRole::FIELD_PADDING),
                    ..Default::default()
                }),
            name: name.to_string(),
            text: Zeroizing::default(),
            selection: None,
            rows: None,
            font: FontRole::BODY,
            on_submit: None,
            on_focus_lost: None,
            kind: PhantomData,
        }
    }
    /// Sets the text the field starts with.
    pub fn text(mut self, text: &str) -> Self {
        self.text = Zeroizing::new(text.to_string());
        self
    }
    /// Calls `on_submit` with the text when Enter is pressed. In a [multi-line](TextFieldBuilder::multi_line) field,
    /// such as the prompt of a chat, Shift+Enter then starts a new line. The field keeps its text, which `on_submit`
    /// can clear.
    ///
    /// Without it, Enter starts a new line in a multi-line field, and isn't used by a single-line one. While an input
    /// method is composing text, Enter is the input method's.
    pub fn on_submit<F>(mut self, on_submit: F) -> Self
    where
        F: Fn(EventContext<TextField<K>>, K::Text) + 'static,
    {
        self.on_submit = Some(EventFn::new(on_submit));
        self
    }
    fn build_field<F>(self, gui: &mut Gui, on_changed: F) -> WidgetId<TextField<K>>
    where
        F: Fn(EventContext<TextField<K>>, K::Text) + 'static,
    {
        let mut field = TextField::new(gui.font_system(), self.rows, on_changed);
        field.font = self.font;
        field.on_submit = self.on_submit;
        field.on_focus_lost = self.on_focus_lost;
        if K::PASSWORD {
            field.secret = Some(Zeroizing::default());
        }
        field.set_text(&self.text);
        let scroll = field.multi_line().then(|| field.scroll.clone());
        let id = self.node.name(&self.name).build_widget(gui, field);
        if let Some(scroll) = scroll {
            let scrollbar = NodeBuilder::new()
                .visibility(Visibility::Collapsed)
                .parent(id)
                .build_widget(gui, Slider::new_scrollbar(true, scroll));
            // Whether the text fits is known once the field is laid out. The field leaves room for the scrollbar
            // itself, so showing it doesn't change that.
            gui.set_after_layout(id, move |gui| {
                let scrolls = gui.get_widget(id).is_some_and(|field| field.scrolls());
                let visibility = if scrolls {
                    Visibility::Visible
                } else {
                    Visibility::Collapsed
                };
                gui.set_visibility(scrollbar, visibility);
            });
        }
        // The context menu's commands are the field's own, deleted with it, and its keys run them, not the window.
        let commands = Edit::ALL.map(|edit| {
            let command = Command::builder(edit.name())
                .icon(edit.icon())
                .widget_shortcut(edit.shortcut())
                .owner(id)
                .build(gui, move |mut context| id.run_edit(&mut context, edit));
            (edit, command)
        });
        gui.set_context_menu(id, commands.map(|(_, command)| command));
        if let Some(field) = gui.get_widget_mut(id) {
            field.commands = commands.to_vec();
        }
        id.enable_commands(gui);
        id
    }
}

impl TextFieldBuilder<PlainText> {
    /// Makes it a field for code, such as a command, a regular expression or a program, drawn in [`FontRole::CODE`].
    pub fn code(mut self) -> Self {
        self.font = FontRole::CODE;
        self
    }
    /// Makes the field draw no frame, for a widget that frames it, such as a spin box: it has no surface and no
    /// minimum width, and keeps its padding.
    pub(crate) fn frameless(mut self) -> Self {
        self.node = NodeBuilder::new().metric_style(MetricStyle {
            padding: Some(MetricRole::FIELD_PADDING),
            ..Default::default()
        });
        self
    }
    /// Calls `on_focus_lost` with the text when the field loses keyboard focus, so that a widget built on it can
    /// commit what was typed.
    pub(crate) fn on_focus_lost<F>(mut self, on_focus_lost: F) -> Self
    where
        F: Fn(EventContext<TextField>, String) + 'static,
    {
        self.on_focus_lost = Some(EventFn::new(on_focus_lost));
        self
    }
    /// Sets the part of the text that is selected at first, as [`WidgetId::set_selection`] does, such as a file's name
    /// without its extension. Building the field panics if `range` isn't a range of the text.
    pub fn selection(mut self, range: Range<usize>) -> Self {
        self.selection = Some(range);
        self
    }
    /// Makes the field multi-line: Enter starts a new line (Shift+Enter in a field that is
    /// [submitted](Self::on_submit)), the text wraps to the field's width, and the field is at least `rows` lines tall
    /// and grows with its text.
    ///
    /// It grows only as far as there is space, and then scrolls: in a column, it gives way to what else is there
    /// ([`Shrink::Squeeze`]). Limit it further with [`max_height`](Builder::max_height), as for the prompt of a chat, or
    /// let it fill its space from the start with [`grow`](Builder::grow), as for an editor. It needs no scroll area:
    /// inside one that scrolls vertically, it has all the space it asks for, so it grows with its text, and the scroll
    /// area follows the caret.
    pub fn multi_line(mut self, rows: u32) -> Self {
        self.rows = Some(rows.max(1));
        self.node = self.node.modify_style(|style| {
            style.shrink = Shrink::Squeeze;
            // For its scrollbar, at the end of the field.
            style.direction = Direction::Row;
            style.main_align = Align::End;
        });
        self
    }
    /// Creates the text field, which calls `on_changed` with the new text whenever the user changes it.
    pub fn build<F>(self, gui: &mut Gui, on_changed: F) -> WidgetId<TextField>
    where
        F: Fn(EventContext<TextField>, String) + 'static,
    {
        let selection = self.selection.clone();
        let field = self.build_field(gui, on_changed);
        if let Some(range) = selection {
            field.set_selection(gui, range);
        }
        field
    }
}

impl TextFieldBuilder<Password> {
    /// Creates the password field, which calls `on_changed` with the new text whenever the user changes it. The text is
    /// [`Zeroizing`]: it is cleared from memory when the handler drops it, unless the handler copies it.
    pub fn build<F>(self, gui: &mut Gui, on_changed: F) -> WidgetId<TextField<Password>>
    where
        F: Fn(EventContext<TextField<Password>>, Zeroizing<String>) + 'static,
    {
        self.build_field(gui, on_changed)
    }
}

impl<K: TextKind> Builder for TextFieldBuilder<K> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

/// The text and selection of a field, kept for undo. The selection is in bytes of the text as shown. The text is
/// cleared from memory when the snapshot is dropped, since a password field's is a password.
#[derive(Clone)]
struct Snapshot {
    text: Zeroizing<String>,
    anchor: usize,
    focus: usize,
}

/// The kind of the last edit, so that a run of edits of the same kind is undone together.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Typing,
    DeleteBackward,
    DeleteForward,
    /// Anything else (paste, cut, a new line), which is always undone on its own.
    Other,
}

/// What Backspace or Delete deletes when nothing is selected.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Deletion {
    Backward,
    BackwardWord,
    Forward,
    ForwardWord,
}

/// An editing command of a field's context menu, which its keys do too.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl Edit {
    /// The commands in the order the context menu shows them.
    const ALL: [Edit; 6] = [
        Edit::Undo,
        Edit::Redo,
        Edit::Cut,
        Edit::Copy,
        Edit::Paste,
        Edit::SelectAll,
    ];

    fn name(self) -> &'static str {
        match self {
            Edit::Undo => "Undo",
            Edit::Redo => "Redo",
            Edit::Cut => "Cut",
            Edit::Copy => "Copy",
            Edit::Paste => "Paste",
            Edit::SelectAll => "Select All",
        }
    }
    fn icon(self) -> IconRole {
        match self {
            Edit::Undo => IconRole::EDIT_UNDO,
            Edit::Redo => IconRole::EDIT_REDO,
            Edit::Cut => IconRole::EDIT_CUT,
            Edit::Copy => IconRole::EDIT_COPY,
            Edit::Paste => IconRole::EDIT_PASTE,
            Edit::SelectAll => IconRole::EDIT_SELECT_ALL,
        }
    }
    /// The shortcut the field handles for it, shown in the menu. Redo has Ctrl+Y too.
    fn shortcut(self) -> Shortcut {
        let (modifiers, key) = match self {
            Edit::Undo => (Modifiers::COMMAND, Key::Z),
            Edit::Redo => (Modifiers::COMMAND.with(Modifiers::SHIFT), Key::Z),
            Edit::Cut => (Modifiers::COMMAND, Key::X),
            Edit::Copy => (Modifiers::COMMAND, Key::C),
            Edit::Paste => (Modifiers::COMMAND, Key::V),
            Edit::SelectAll => (Modifiers::COMMAND, Key::A),
        };
        Shortcut::new(modifiers, key)
    }
}

/// What an editing command did, besides changing the field: text to copy to the clipboard, or a paste to queue.
#[derive(Default)]
struct Edited {
    changed: bool,
    copy: Option<String>,
    paste: bool,
}

/// The character a password field shows for each character of its text.
const MASK: char = '\u{2022}';

/// What a password field shows for `text`: a mask character for each of its characters.
fn masked(text: &str) -> String {
    std::iter::repeat_n(MASK, text.chars().count()).collect()
}

/// The byte range of a password field's text `secret` shown by the bytes `range` of its mask, in which each
/// character takes [`MASK`]'s length.
fn secret_range(secret: &str, range: Range<usize>) -> Range<usize> {
    let byte = |index: usize| {
        let character = index / MASK.len_utf8();
        secret
            .char_indices()
            .nth(character)
            .map_or(secret.len(), |(byte, _)| byte)
    };
    byte(range.start)..byte(range.end)
}

/// What a key or text event did to a field.
#[derive(Clone, Copy, Default)]
struct Outcome {
    consumed: bool,
    changed: bool,
}

/// Runs `f` with a driver for `editor`, which edits it and keeps its layout up to date.
fn drive<R>(
    font_system: &FontSystem,
    editor: &mut PlainEditor<TextBrush>,
    f: impl FnOnce(&mut PlainEditorDriver<'_, TextBrush>) -> R,
) -> R {
    let (mut fonts, mut layouts) = font_system.contexts();
    let mut driver = editor.driver(&mut fonts, &mut layouts);
    let result = f(&mut driver);
    driver.refresh_layout();
    result
}

/// An editable text field, single-line or multi-line.
///
/// Create one with [`TextField::builder`]. It is focusable, and while it has the focus it takes text input, including
/// from input methods (IMEs), and keys without Ctrl, Alt or the logo key don't trigger shortcuts.
///
/// - The arrow keys move the caret, by words with Ctrl (Option on macOS), and Shift selects. Home and End go to the
///   start and end of the line, and with Ctrl (Command on macOS) of the text.
/// - Backspace and Delete delete a character, or a word with Ctrl (Option on macOS), or the selection.
/// - Ctrl+A selects everything, Ctrl+C, Ctrl+X and Ctrl+V copy, cut and paste (through [`Gui::clipboard`]), and Ctrl+Z
///   undoes, Ctrl+Shift+Z or Ctrl+Y redo (with Command instead of Ctrl on macOS). Typing is undone a word at a time.
/// - Clicking places the caret, dragging selects, Shift+click extends the selection, double-clicking selects a word and
///   triple-clicking a line.
/// - Selected text becomes the primary selection, and a middle click pastes the primary selection where it is clicked
///   (both through [`Gui::clipboard`], on hosts that have a primary selection, as Linux does).
/// - Its context menu, opened with the secondary button, the Menu key or Shift+F10, has Undo, Redo, Cut, Copy, Paste
///   and Select All, each enabled when it can do something, and showing its key. The secondary button focuses the field
///   and moves the caret where it is pressed, unless that is in the selection, which the menu then acts on. The menu's
///   commands are the field's own ([`Gui::context_menu`] lists them), deleted with it, and their shortcuts are [control
///   shortcuts](CommandBuilder::widget_shortcut), so they don't clash with the app's own Copy.
///   [`Gui::set_context_menu`] replaces the menu.
///
/// A single-line field scrolls horizontally to follow the caret. A multi-line field grows with its text, and where
/// there is no space for that, it scrolls, with a scrollbar inside its frame: with the wheel, and to follow the caret,
/// which Page Up and Page Down then move by a page. It asks the scroll areas around it to follow the caret too.
///
/// A tab in the text is a gap about one character wide for now, rather than reaching to a tab stop as in a label: the
/// text layout library's editor has no tab stops yet (<https://github.com/linebender/parley/pull/934>).
///
/// Screen readers see the text as one run per line, with the caret and selection, and can move them.
///
/// A password field, from [`TextField::password_builder`], shows a mask character (•) for each character, and its
/// text can't be copied or cut, only replaced, nor become the primary selection. Its text is one word: Ctrl+Backspace
/// deletes everything before the caret and a double-click selects everything, which doesn't give away where the words
/// are. Screen readers see it as a password input, with the mask characters as its value. Input methods are told that
/// it takes a password ([`InputPurpose::Password`]), so that they don't learn from or suggest what is typed, and its
/// text is cleared from memory when it is no longer needed (see [`Password`]).
///
/// The type parameter is the kind of field, as on [`TextFieldBuilder`]: a plain field is a `TextField`, and a password
/// field a `TextField<Password>`, which gives the app its text as a [`Zeroizing<String>`].
///
/// While the field has the focus, its caret blinks, and stops blinking, shown, after a while without typing, so that
/// an idle window doesn't keep waking up. It is hidden while the window doesn't have the keyboard
/// ([`Gui::set_window_active`]), though a selection still shows. Moving it or typing shows it again at once. (On a host
/// without timers, see [`Gui::next_timer`], it doesn't blink.)
pub struct TextField<K: TextKind = PlainText> {
    /// The minimum number of lines of a multi-line field, or `None` for a single-line field.
    rows: Option<u32>,
    font_system: FontSystem,
    /// The editor, which holds the text as it is shown (a password field's mask) and the text an input method is
    /// composing.
    pub(crate) editor: PlainEditor<TextBrush>,
    /// The font role of the text: [`FontRole::BODY`], or [`FontRole::CODE`].
    font: FontRole,
    /// The font the editor was last given, and the scale. The editor's layout is in physical
    /// pixels.
    shaped: Option<Font>,
    scale: ScaleFactor,
    /// The width of the caret and of an input method's underline, in logical pixels, from the theme.
    caret_width: i32,
    /// How far a single-line field's text is scrolled to the left, in physical pixels.
    scroll_x: f32,
    /// The width of the content box at the last layout, less the scrollbar of a multi-line field that has one.
    view_width: f32,
    /// The width the editor breaks the text into lines at, or `None` if it doesn't.
    wrap_width: Option<f32>,
    /// How far a multi-line field's text is scrolled, shared with its scrollbar, with the heights of the text and of
    /// the content box at the last layout.
    scroll: Rc<ScrollState>,
    /// Whether to scroll a multi-line field to the caret in the next layout: its text has changed.
    follow: bool,
    /// Where the pointer is while it is held above or below the text of a multi-line field, selecting it.
    held: Option<PhysicalPoint>,
    focused: bool,
    /// Whether the window has the keyboard, so that the caret shows while the field has the focus.
    window_active: bool,
    /// Whether the caret is in the shown half of its blink.
    pub(crate) caret_shown: bool,
    /// When the caret last moved, or the field gained the focus, after which it blinks for [`CARET_BLINK_FOR`].
    caret_moved: Instant,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<EditKind>,
    /// Whether the app chose what is selected since it last set the text, so a popover that opens leaves it as it is.
    selection_chosen: bool,
    on_changed: EventFn<K::Text, TextField<K>>,
    on_submit: Option<EventFn<K::Text, TextField<K>>>,
    /// Called with the text when the field loses keyboard focus, for a widget built on it.
    on_focus_lost: Option<EventFn<K::Text, TextField<K>>>,
    /// A password field's text. The editor then holds a mask character for each of its characters, so that editing
    /// works on the editor as usual, and every change to the text is made to both. Each change replaces it with a new
    /// string, so that the old one is cleared rather than left behind by a reallocation.
    secret: Option<Zeroizing<String>>,
    copy: EventFn<String, TextField<K>>,
    paste: EventFn<(), TextField<K>>,
    set_primary: EventFn<String, TextField<K>>,
    /// Pastes the primary selection where the caret is, and focuses the field.
    paste_primary: EventFn<(), TextField<K>>,
    /// The commands of the context menu, which the field enables when they can do something.
    commands: Vec<(Edit, CommandId)>,
    /// Enables the commands that can do something, and disables the others.
    enable_commands: EventFn<(), TextField<K>>,
    /// Focuses the field, for a press of the secondary button.
    focus: EventFn<(), TextField<K>>,
}

impl TextField {
    /// A builder for an empty single-line text field named `name`, which is what assistive technology reads for it,
    /// usually the same as the text next to it.
    pub fn builder(name: &str) -> TextFieldBuilder {
        TextFieldBuilder::new(name)
    }
    /// A builder for an empty password field named `name`: a single-line field that shows a mask character for each
    /// character of its text.
    pub fn password_builder(name: &str) -> TextFieldBuilder<Password> {
        TextFieldBuilder::new(name)
    }
}
impl<K: TextKind> TextField<K> {
    /// How many edits can be undone.
    const UNDO_LIMIT: usize = 100;

    /// A text field widget. `rows` makes it multi-line, with at least that many lines.
    fn new<F>(font_system: &FontSystem, rows: Option<u32>, on_changed: F) -> Self
    where
        F: Fn(EventContext<TextField<K>>, K::Text) + 'static,
    {
        let mut field = TextField {
            rows,
            font_system: font_system.clone(),
            // A placeholder size, replaced by the theme's when the field is first measured.
            editor: PlainEditor::new(14.0),
            font: FontRole::BODY,
            shaped: None,
            scale: ScaleFactor::identity(),
            caret_width: 1,
            scroll_x: 0.0,
            view_width: 0.0,
            wrap_width: None,
            scroll: Rc::new(ScrollState::new()),
            follow: false,
            held: None,
            focused: false,
            window_active: true,
            caret_shown: true,
            caret_moved: Instant::now(),
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            selection_chosen: false,
            on_changed: EventFn::new(on_changed),
            on_submit: None,
            on_focus_lost: None,
            secret: None,
            copy: EventFn::new(|mut context, text: String| context.gui().clipboard().set_text(&text)),
            paste: Self::paste_handler(false),
            set_primary: EventFn::new(|mut context, text: String| context.gui().clipboard().set_primary_text(&text)),
            paste_primary: Self::paste_handler(true),
            commands: Vec::new(),
            enable_commands: EventFn::new(|mut context: EventContext<TextField<K>>, ()| {
                let id = context.widget();
                id.enable_commands(context.gui());
            }),
            focus: EventFn::new(|mut context: EventContext<TextField<K>>, ()| {
                let id = context.widget();
                context.gui().set_focus(id);
            }),
        };
        field.apply_styles();
        field
    }

    /// A handler that pastes the clipboard's text, or the primary selection's (and focuses the field), where the caret
    /// is.
    fn paste_handler(primary: bool) -> EventFn<(), TextField<K>> {
        EventFn::new(move |mut context: EventContext<TextField<K>>, ()| {
            let id = context.widget();
            let gui = context.gui();
            let clipboard = gui.clipboard();
            let text = if primary {
                clipboard.primary_text()
            } else {
                clipboard.text()
            };
            let Some(text) = text else {
                return;
            };
            if primary {
                gui.set_focus(id);
            }
            let Some(field) = gui.get_widget_mut(id) else {
                return;
            };
            let outcome = field.insert(&text, EditKind::Other);
            let on_changed = field.on_changed.clone();
            let new_text = field.text();
            if outcome.changed {
                gui.request_layout(id);
                gui.reveal(id);
                id.enable_commands(gui);
                context.executor().queue(&on_changed, new_text);
            }
        })
    }
    fn multi_line(&self) -> bool {
        self.rows.is_some()
    }
    /// Runs `f` with a driver for the editor, then brings its layout up to date.
    fn drive<R>(&mut self, f: impl FnOnce(&mut PlainEditorDriver<'_, TextBrush>) -> R) -> R {
        drive(&self.font_system, &mut self.editor, f)
    }
    /// Gives the editor the theme's fonts, the font role's size, line height and weight, and the scale.
    fn apply_styles(&mut self) {
        let font = self.shaped.unwrap_or(Font {
            size: 14.0,
            line_height: 20.0,
            weight: 400,
            code: false,
        });
        let typeface = crate::text_layout::typeface(&self.font_system, font.code, font.weight);
        let styles = self.editor.edit_styles();
        for property in typeface {
            styles.insert(property);
        }
        styles.insert(StyleProperty::FontSize(font.size));
        styles.insert(StyleProperty::LineHeight(LineHeight::Absolute(font.line_height)));
        // As labels do, a multi-line field breaks a word that is wider than it, rather than clipping it.
        styles.insert(StyleProperty::OverflowWrap(OverflowWrap::BreakWord));
        styles.insert(StyleProperty::Locale(self.font_system.locale()));
        self.editor.set_scale(self.scale.get());
        self.drive(|_| ());
    }
    /// The layout of the text as shown, which is kept up to date after every change.
    fn layout_ref(&self) -> Option<&Layout<TextBrush>> {
        self.editor.try_layout()
    }
    /// The text, without the text an input method is composing. Lines are separated by newlines.
    pub fn text(&self) -> K::Text {
        K::app_text(self.current_text())
    }
    /// The text, without the text an input method is composing, cleared from memory when it is dropped.
    fn current_text(&self) -> Zeroizing<String> {
        match &self.secret {
            Some(secret) => Zeroizing::new(secret.as_str().to_string()),
            None => Zeroizing::new(self.editor.text().to_string()),
        }
    }
    /// Replaces the text, as the handle's method does. The caller requests layout and updates the context menu's
    /// commands, because the field can't reach its [`Gui`].
    fn set_text(&mut self, text: &str) {
        self.set_editor_text(&self.clean(text));
        self.drive(|driver| driver.move_to_text_end());
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.selection_chosen = false;
        // The start of the text, unless the user is typing in the field.
        self.scroll_x = 0.0;
        self.scroll.set_position(0.0, true);
        self.follow = self.focused;
    }
    /// The text a single-line field can hold: line breaks become spaces.
    fn clean(&self, text: &str) -> Zeroizing<String> {
        Zeroizing::new(if self.multi_line() {
            text.replace("\r\n", "\n")
        } else {
            text.replace("\r\n", " ").replace(['\n', '\r'], " ")
        })
    }
    /// Replaces the editor's text with `text` (masked in a password field), ending any composition.
    fn set_editor_text(&mut self, text: &str) {
        let shown = match &mut self.secret {
            Some(secret) => {
                // The old text is cleared as it is dropped.
                *secret = Zeroizing::new(text.to_string());
                masked(text)
            }
            None => text.to_string(),
        };
        self.editor.set_text(&shown);
        self.drive(|_| ());
    }
    /// What the editor shows for `text`: the text itself, or for a password field, its mask.
    fn shown(&self, text: &str) -> String {
        if self.secret.is_some() {
            masked(text)
        } else {
            text.to_string()
        }
    }
    /// The selection as the anchor and the focus, in bytes of the text as shown.
    fn selection(&self) -> (usize, usize) {
        let selection = self.editor.raw_selection();
        (selection.anchor().index(), selection.focus().index())
    }
    fn has_selection(&self) -> bool {
        !self.editor.raw_selection().is_collapsed()
    }
    /// Replaces the selection with `text` (masked in a password field, whose text changes the same way).
    fn replace_selection(&mut self, text: &str) {
        if let Some(secret) = &mut self.secret {
            // A new string of the right capacity, rather than an edit in place, which could reallocate and leave the
            // old buffer behind uncleared.
            let range = secret_range(secret, self.editor.raw_selection().text_range());
            let mut replaced = Zeroizing::new(String::with_capacity(secret.len() - range.len() + text.len()));
            replaced.push_str(&secret[..range.start]);
            replaced.push_str(text);
            replaced.push_str(&secret[range.end..]);
            *secret = replaced;
        }
        let shown = self.shown(text);
        self.drive(|driver| driver.insert_or_replace_selection(&shown));
    }
    fn snapshot(&self) -> Snapshot {
        let (anchor, focus) = self.selection();
        Snapshot {
            text: self.current_text(),
            anchor,
            focus,
        }
    }
    fn restore(&mut self, snapshot: Snapshot) {
        self.follow = true;
        self.set_editor_text(&snapshot.text);
        self.drive(|driver| driver.select_byte_range(snapshot.anchor, snapshot.focus));
    }
    /// Records the state before an edit of `kind`, unless it continues a run of edits of the same kind.
    fn begin_edit(&mut self, kind: EditKind) {
        self.follow = true;
        if kind == EditKind::Other || self.last_edit != Some(kind) {
            self.undo.push(self.snapshot());
            if self.undo.len() > Self::UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.last_edit = Some(kind);
    }
    fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.restore(snapshot);
        self.last_edit = None;
        true
    }
    fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        self.restore(snapshot);
        self.last_edit = None;
        true
    }

    /// Replaces the selection with `text`, as an edit of `kind`.
    fn insert(&mut self, text: &str, kind: EditKind) -> Outcome {
        let text = self.clean(text);
        if text.is_empty() && !self.has_selection() {
            return Outcome::default();
        }
        // A word boundary ends a run of typing, so typing is undone a word at a time.
        if kind == EditKind::Typing && text.chars().any(char::is_whitespace) {
            self.last_edit = None;
        }
        self.begin_edit(kind);
        self.replace_selection(&text);
        Outcome {
            consumed: true,
            changed: true,
        }
    }
    /// Deletes the selection, or what `deletion` deletes from the caret, as an edit of `kind`.
    fn delete(&mut self, deletion: Deletion, kind: EditKind) -> Outcome {
        let before = self.current_text();
        self.begin_edit(kind);
        if !self.has_selection() {
            if self.secret.is_some() {
                // The mask is one word, and each of its characters is one cluster.
                let caret = self.selection().1;
                let len = self.editor.raw_text().len();
                let range = match deletion {
                    Deletion::Backward => caret.saturating_sub(MASK.len_utf8())..caret,
                    Deletion::BackwardWord => 0..caret,
                    Deletion::Forward => caret..(caret + MASK.len_utf8()).min(len),
                    Deletion::ForwardWord => caret..len,
                };
                self.drive(|driver| driver.select_byte_range(range.start, range.end));
            } else {
                self.drive(|driver| match deletion {
                    Deletion::Backward => driver.backdelete(),
                    Deletion::BackwardWord => driver.backdelete_word(),
                    Deletion::Forward => driver.delete(),
                    Deletion::ForwardWord => driver.delete_word(),
                });
            }
        }
        if self.has_selection() {
            self.replace_selection("");
        }
        Outcome {
            consumed: true,
            changed: self.current_text() != before,
        }
    }
    /// Selects the text of a single-line field, so that typing replaces it, unless the app chose what is selected.
    pub(crate) fn select_line(&mut self) {
        if !self.multi_line() && !self.selection_chosen {
            self.select_all();
        }
    }
    fn select_all(&mut self) {
        self.last_edit = None;
        self.drive(|driver| driver.select_all());
    }
    /// Whether `edit` can do something: undo with something to undo, cut and copy with a selection, but never in a
    /// password field, and select all with text.
    fn can(&self, edit: Edit) -> bool {
        match edit {
            Edit::Undo => !self.undo.is_empty(),
            Edit::Redo => !self.redo.is_empty(),
            Edit::Cut | Edit::Copy => self.secret.is_none() && self.has_selection(),
            Edit::Paste => true,
            Edit::SelectAll => !self.editor.raw_text().is_empty(),
        }
    }
    /// Does `edit`, from a key or the context menu. Copying and pasting are left to the caller, which queues them.
    fn edit(&mut self, edit: Edit) -> Edited {
        let mut edited = Edited::default();
        match edit {
            Edit::Undo => edited.changed = self.undo(),
            Edit::Redo => edited.changed = self.redo(),
            // A password can't be copied or cut, so that it doesn't end up on the clipboard.
            Edit::Cut | Edit::Copy if self.secret.is_some() => {}
            Edit::Cut | Edit::Copy => {
                if let Some(selected) = self.editor.selected_text().filter(|text| !text.is_empty()) {
                    edited.copy = Some(selected.to_string());
                    if edit == Edit::Cut {
                        edited.changed = self.delete(Deletion::Forward, EditKind::Other).changed;
                    }
                }
            }
            Edit::Paste => edited.paste = true,
            Edit::SelectAll => self.select_all(),
        }
        edited
    }
    /// Does `edit` for a key, queuing the copy or paste.
    fn key_edit(&mut self, edit: Edit, context: &mut InputContext) -> Outcome {
        let edited = self.edit(edit);
        if let Some(text) = edited.copy {
            context.queue(&self.copy, text);
        }
        if edited.paste {
            context.queue(&self.paste, ());
        }
        Outcome {
            consumed: true,
            changed: edited.changed,
        }
    }

    /// Shows `text` from an input method at the caret, replacing the previous preedit, with the caret at `cursor`.
    fn set_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        let text = text.replace(['\n', '\r'], " ");
        if text.is_empty() {
            self.remove_preedit();
            return;
        }
        if !self.editor.is_composing() && self.has_selection() {
            // Composing replaces the selection.
            self.begin_edit(EditKind::Other);
            self.replace_selection("");
        }
        // A password field masks what is being composed too, with the caret after the same characters.
        let shown_index = |index: usize| self.shown(text.get(..index.min(text.len())).unwrap_or(&text)).len();
        let cursor = cursor.map(|(start, end)| (shown_index(start), shown_index(end)));
        let shown = self.shown(&text);
        self.follow = true;
        self.drive(|driver| driver.set_compose(&shown, cursor));
    }
    fn remove_preedit(&mut self) {
        if self.editor.is_composing() {
            self.drive(|driver| driver.clear_compose());
        }
    }

    /// Handles a key event while focused.
    fn key(&mut self, key: &KeyInput, context: &mut InputContext) -> Outcome {
        let consumed = Outcome {
            consumed: true,
            changed: false,
        };
        let composing = self.editor.is_composing();
        if !key.pressed || composing {
            // While composing, the input method handles keys.
            return Outcome {
                consumed: composing,
                changed: false,
            };
        }
        let mods = key.modifiers;
        let shift = mods.shift;
        let base = Modifiers { shift: false, ..mods };
        let command = base == Modifiers::COMMAND;
        let word = base == Modifiers::WORD;
        let plain = base == Modifiers::NONE;
        let multi_line = self.multi_line();
        let motion = |field: &mut Self, f: fn(&mut PlainEditorDriver<'_, TextBrush>)| {
            field.last_edit = None;
            field.drive(f);
            consumed
        };
        match key.key {
            Key::ArrowLeft if plain || word => motion(
                self,
                match (word, shift) {
                    (false, false) => |d| d.move_left(),
                    (false, true) => |d| d.select_left(),
                    (true, false) => |d| d.move_word_left(),
                    (true, true) => |d| d.select_word_left(),
                },
            ),
            Key::ArrowRight if plain || word => motion(
                self,
                match (word, shift) {
                    (false, false) => |d| d.move_right(),
                    (false, true) => |d| d.select_right(),
                    (true, false) => |d| d.move_word_right(),
                    (true, true) => |d| d.select_word_right(),
                },
            ),
            Key::ArrowUp if plain && multi_line => {
                motion(self, if shift { |d| d.select_up() } else { |d| d.move_up() })
            }
            Key::ArrowDown if plain && multi_line => {
                motion(self, if shift { |d| d.select_down() } else { |d| d.move_down() })
            }
            // Where the text fits, a scroll area around the field uses them.
            Key::PageUp if plain && self.scrolls() => self.move_by_page(-1.0, shift),
            Key::PageDown if plain && self.scrolls() => self.move_by_page(1.0, shift),
            Key::Home if plain || command => motion(
                self,
                match (command, shift) {
                    (false, false) => |d| d.move_to_line_start(),
                    (false, true) => |d| d.select_to_line_start(),
                    (true, false) => |d| d.move_to_text_start(),
                    (true, true) => |d| d.select_to_text_start(),
                },
            ),
            Key::End if plain || command => motion(
                self,
                match (command, shift) {
                    (false, false) => |d| d.move_to_line_end(),
                    (false, true) => |d| d.select_to_line_end(),
                    (true, false) => |d| d.move_to_text_end(),
                    (true, true) => |d| d.select_to_text_end(),
                },
            ),
            Key::Backspace if plain || word => {
                let deletion = if word {
                    Deletion::BackwardWord
                } else {
                    Deletion::Backward
                };
                self.delete(deletion, EditKind::DeleteBackward)
            }
            Key::Delete if plain || word => {
                let deletion = if word { Deletion::ForwardWord } else { Deletion::Forward };
                self.delete(deletion, EditKind::DeleteForward)
            }
            // Enter submits a field that can be, so there Shift+Enter starts a new line.
            Key::Enter if plain && multi_line && shift == self.on_submit.is_some() => {
                self.insert("\n", EditKind::Other)
            }
            Key::Enter if plain && !shift => match &self.on_submit {
                Some(on_submit) => {
                    context.queue(on_submit, self.text());
                    consumed
                }
                None => Outcome::default(),
            },
            Key::A if command && !shift => self.key_edit(Edit::SelectAll, context),
            Key::C if command && !shift => self.key_edit(Edit::Copy, context),
            Key::X if command && !shift => self.key_edit(Edit::Cut, context),
            Key::V if command && !shift => self.key_edit(Edit::Paste, context),
            Key::Z if command => self.key_edit(if shift { Edit::Redo } else { Edit::Undo }, context),
            Key::Y if command && !shift => self.key_edit(Edit::Redo, context),
            // The Menu key and Shift+F10 open the context menu, rather than typing.
            Key::ContextMenu if mods == Modifiers::NONE => Outcome::default(),
            Key::F10 if mods == Modifiers::SHIFT => Outcome::default(),
            // Keys that type text: the text comes in its own event, and the key itself does nothing else.
            _ if plain && typing_key(key.key) => consumed,
            _ => Outcome::default(),
        }
    }

    /// The position of the text's top left corner, in layout coordinates, for a field whose content box is `content`.
    fn text_origin(&self, content: PhysicalRect) -> (f32, f32) {
        let top = if self.multi_line() {
            (content.min_y() - self.scroll_y()) as f32
        } else {
            // A single line is centered vertically.
            content.min_y() as f32 + ((content.height() as f32 - self.line_height()) / 2.0).max(0.0)
        };
        (content.min_x() as f32 - self.scroll_x, top)
    }
    /// The height of a line, in physical pixels.
    pub(crate) fn line_height(&self) -> f32 {
        self.shaped
            .map_or(20.0, |font| font.line_height)
            .to_physical(self.scale)
    }
    /// The caret's rectangle, relative to the text's top left corner, if it is shown.
    fn caret(&self) -> Option<BoundingBox> {
        self.layout_ref()?;
        self.editor
            .cursor_geometry(self.caret_width.to_physical(self.scale) as f32)
    }
    fn caret_rect(&self, area: &Area) -> PhysicalRect {
        let (left, top) = self.text_origin(area.content_rect);
        let (x, y) = self
            .caret()
            .map_or((0.0, 0.0), |caret| (caret.x0 as f32, caret.y0 as f32));
        PhysicalRect::new(
            PhysicalPoint::new((left + x).round() as i32, (top + y).round() as i32),
            PhysicalSize::new(
                self.caret_width.to_physical(self.scale),
                self.line_height().ceil() as i32,
            ),
        )
    }
    /// Whether a multi-line field's text didn't fit in it at the last layout.
    fn scrolls(&self) -> bool {
        self.scroll_range() > 0
    }
    /// How far a multi-line field's text can be scrolled, in physical pixels.
    fn scroll_range(&self) -> i32 {
        (self.scroll.content.get().height - self.scroll.view.get().height).max(0)
    }
    /// How far a multi-line field's text is scrolled, in physical pixels.
    fn scroll_y(&self) -> i32 {
        (self.scroll.position().y * self.scroll_range() as f64).round() as i32
    }
    /// Scrolls a multi-line field's text by `offset`, or as far as it goes.
    fn scroll_to(&mut self, offset: f32) {
        let range = self.scroll_range();
        let position = if range > 0 { offset as f64 / range as f64 } else { 0.0 };
        self.scroll.set_position(position, true);
    }
    /// Lays the text out in lines `width` wide, or as wide as they are, unless it is already.
    fn lay_out_within(&mut self, width: Option<f32>) {
        // The editor lays the text out again whenever it is given a width, even the one it has, and that takes long for
        // a long text, which every edit has just laid out.
        if width != self.wrap_width {
            self.wrap_width = width;
            self.editor.set_width(width);
        }
        self.drive(|_| ());
    }
    /// The height of the text as laid out, in whole pixels.
    fn text_height(&self) -> i32 {
        self.layout_ref().map_or(0.0, |layout| layout.height()).ceil() as i32
    }
    /// The height of a multi-line field's text in lines `width` wide, or `limit` if it is taller. Often that is known
    /// without breaking the text into lines, which takes long for a long text.
    fn text_height_within(&mut self, width: Option<f32>, limit: Limit) -> i32 {
        let hard_lines = self.editor.raw_text().bytes().filter(|byte| *byte == b'\n').count() + 1;
        if let Limit::Max(limit) = limit
            && hard_lines as f32 * self.line_height().floor() > limit as f32
        {
            return limit;
        }
        self.lay_out_within(width);
        match limit {
            Limit::Max(limit) => self.text_height().min(limit),
            Limit::Unbounded => self.text_height(),
        }
    }
    /// Moves the caret by as many lines as are shown, less one, down or up (`direction` is 1 or -1), and scrolls with
    /// it. It extends the selection if `select`.
    fn move_by_page(&mut self, direction: f32, select: bool) -> Outcome {
        self.last_edit = None;
        let line = self.line_height();
        let page = direction * (self.scroll.view.get().height as f32 - line).max(line);
        if let Some(caret) = self.caret() {
            let (x, y) = (caret.x0 as f32, (caret.y0 + caret.y1) as f32 / 2.0 + page);
            self.drive(|driver| match select {
                true => driver.extend_selection_to_point(x, y),
                false => driver.move_to_point(x, y),
            });
        }
        self.scroll_to(self.scroll_y() as f32 + page);
        Outcome {
            consumed: true,
            changed: false,
        }
    }
    /// Scrolls the text so that the caret is visible.
    fn follow_caret(&mut self) {
        let Some(caret) = self.caret() else {
            return;
        };
        if self.multi_line() {
            let (top, bottom) = (caret.y0 as f32, caret.y0 as f32 + self.line_height());
            let (offset, view) = (self.scroll_y() as f32, self.scroll.view.get().height as f32);
            if top < offset || bottom - top > view {
                self.scroll_to(top.floor());
            } else if bottom > offset + view {
                self.scroll_to((bottom - view).ceil());
            }
            return;
        }
        let x = caret.x0 as f32;
        let caret_width = self.caret_width.to_physical(self.scale) as f32;
        let text_width = self.layout_ref().map_or(0.0, |layout| layout.width().ceil());
        let max_scroll = (text_width + caret_width - self.view_width).max(0.0);
        if x < self.scroll_x {
            self.scroll_x = x;
        } else if x + caret_width > self.scroll_x + self.view_width {
            self.scroll_x = x + caret_width - self.view_width;
        }
        self.scroll_x = self.scroll_x.clamp(0.0, max_scroll);
    }
    /// The rectangles to draw for the selection (`false`) and the underline of an input method's preedit (`true`), in
    /// layout coordinates, for a field whose content box is `content`. The selection is only included if it is `shown`.
    pub(crate) fn highlights(&self, content: PhysicalRect, shown: bool) -> Vec<(PhysicalRect, bool)> {
        let Some(layout) = self.layout_ref() else {
            return Vec::new();
        };
        let (left, top) = self.text_origin(content);
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
            let min = PhysicalPoint::new((left + x0 as f32).floor() as i32, (top + y0 as f32).floor() as i32);
            let max = PhysicalPoint::new((left + x1 as f32).ceil() as i32, (top + y1 as f32).ceil() as i32);
            PhysicalRect::new(min, (max - min).to_size())
        };
        let mut highlights = Vec::new();
        if shown && self.has_selection() {
            for (bounds, _) in self.editor.selection_geometry() {
                highlights.push((rect(bounds.x0, bounds.y0, bounds.x1, bounds.y1), false));
            }
        }
        if let Some(compose) = self.editor.raw_compose() {
            let underline = self.caret_width.to_physical(self.scale) as f64;
            let selection = Selection::new(
                Cursor::from_byte_index(layout, compose.start, Affinity::Downstream),
                Cursor::from_byte_index(layout, compose.end, Affinity::Upstream),
            );
            for (bounds, _) in selection.geometry(layout) {
                highlights.push((rect(bounds.x0, bounds.y1 - underline, bounds.x1, bounds.y1), true));
            }
        }
        highlights
    }
    /// The point in the text, relative to its top left corner, under `pointer`.
    fn hit_point(&self, pointer: PhysicalPoint, area: &Area) -> (f32, f32) {
        let (left, top) = self.text_origin(area.content_rect);
        (pointer.x as f32 - left, pointer.y as f32 - top)
    }
}

impl<K: TextKind> TextField<K> {
    /// The text as shown, as runs, one for each line, covering all of the text in order.
    fn text_runs(&self) -> Vec<TextRun> {
        let text = self.editor.raw_text();
        (self.layout_ref()).map_or_else(Vec::new, |layout| text_runs(layout, text, 0..text.len()))
    }
}

/// Whether a key without modifiers types text, rather than doing something else.
fn typing_key(key: Key) -> bool {
    !matches!(
        key,
        Key::Enter
            | Key::Escape
            | Key::Tab
            | Key::Insert
            | Key::PageUp
            | Key::PageDown
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
    )
}

impl<K: TextKind> Widget for TextField<K> {
    fn framing(&self) -> Framing {
        // A multi-line field holds text that can fill part of a window, and merges with the borders it reaches; a
        // single-line one is a control.
        if self.multi_line() {
            Framing::Region
        } else {
            Framing::Content
        }
    }
    fn theme_changed(&mut self, theme: &Theme) {
        // Lay the text out again, with the new theme's fonts and font sizes, keeping the caret and selection.
        self.font_system = theme.font_system().clone();
        self.shaped = None;
        self.apply_styles();
    }
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let scale = context.scale();
        let theme = context.theme();
        let font = crate::theme::font(theme, self.font);
        self.caret_width = theme.metric(MetricRole::CARET_WIDTH).unwrap_or(1.0).round() as i32;
        if scale != self.scale || Some(font) != self.shaped {
            self.scale = scale;
            self.shaped = Some(font);
            self.apply_styles();
        }
        let line_height = self.line_height();
        match self.rows {
            None => PhysicalSize::new(0, line_height.ceil() as i32),
            Some(rows) => {
                let width = available_space.width.bound();
                let text_height = self.text_height_within(width.map(|width| width as f32), available_space.height);
                let height = (rows as f32 * line_height).ceil() as i32;
                PhysicalSize::new(width.unwrap_or(0), height.max(text_height))
            }
        }
    }
    fn layout(&mut self, area: &Area, context: &mut LayoutContext) {
        let view = area.content_rect.size;
        self.view_width = view.width as f32;
        if !self.multi_line() {
            self.follow_caret();
            return;
        }
        // One more than fits, to tell a text that fits exactly from a taller one.
        let limit = Limit::Max(view.height + 1);
        if self.text_height_within(Some(self.view_width), limit) > view.height {
            // The scrollbar is over the padding, so this leaves as much space beside it as beside the frame.
            self.view_width = (view.width - ScrollState::bar_width(context)).max(1) as f32;
        }
        self.lay_out_within(Some(self.view_width));
        // The same line stays at the top when text is added below it.
        let offset = self.scroll_y();
        self.scroll.view.set(view);
        self.scroll
            .content
            .set(PhysicalSize::new(view.width, self.text_height()));
        self.scroll_to(offset as f32);
        if std::mem::take(&mut self.follow) {
            self.follow_caret();
        }
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let area = context.area();
        let before = (self.selection(), self.editor.raw_compose().clone());
        let outcome = match &input.event {
            InputKind::Key(key) if input.focused => self.key(key, context),
            InputKind::Text(text) if input.focused => {
                self.remove_preedit();
                self.insert(text, EditKind::Typing)
            }
            InputKind::Preedit { text, cursor } if input.focused => {
                self.set_preedit(text, *cursor);
                context.request_layout();
                Outcome {
                    consumed: true,
                    changed: false,
                }
            }
            InputKind::PointerDown {
                button: PointerButton::Primary,
                clicks,
            } if input.pointer_over(area.content_rect) || input.pointer_over(area.background_rect) => {
                self.remove_preedit();
                self.last_edit = None;
                let (x, y) = self.hit_point(input.pointer, area);
                let password = self.secret.is_some();
                self.drive(|driver| match clicks {
                    1 if input.modifiers.shift => driver.shift_click_extension(x, y),
                    1 => driver.move_to_point(x, y),
                    // A password field's text is one word.
                    2 if password => driver.select_all(),
                    2 => driver.select_word_at_point(x, y),
                    _ => driver.select_hard_line_at_point(x, y),
                });
                Outcome {
                    consumed: true,
                    changed: false,
                }
            }
            // The secondary button opens the context menu, after this: it focuses the field, and moves the caret where
            // it is pressed, unless that is in the selection, which the menu then acts on.
            InputKind::PointerDown {
                button: PointerButton::Secondary,
                ..
            } if input.pointer_over(area.background_rect) => {
                self.remove_preedit();
                self.last_edit = None;
                let in_selection = (self.highlights(area.content_rect, self.focused).iter())
                    .any(|(rect, underline)| !underline && rect.contains(input.pointer));
                if !in_selection {
                    let (x, y) = self.hit_point(input.pointer, area);
                    self.drive(|driver| driver.move_to_point(x, y));
                }
                context.queue(&self.focus, ());
                Outcome {
                    consumed: true,
                    changed: false,
                }
            }
            InputKind::PointerDown {
                button: PointerButton::Middle,
                ..
            } if input.pointer_over(area.background_rect) => {
                self.remove_preedit();
                self.last_edit = None;
                let (x, y) = self.hit_point(input.pointer, area);
                self.drive(|driver| driver.move_to_point(x, y));
                context.queue(&self.paste_primary, ());
                Outcome {
                    consumed: true,
                    changed: false,
                }
            }
            InputKind::PointerMove if input.captured => {
                let (x, y) = self.hit_point(input.pointer, area);
                self.drive(|driver| driver.extend_selection_to_point(x, y));
                let view = area.content_rect;
                let outside = !(view.min_y()..view.max_y()).contains(&input.pointer.y);
                self.held = (outside && self.scrolls()).then_some(input.pointer);
                Outcome {
                    consumed: true,
                    changed: false,
                }
            }
            event if event.is_pointer() && (input.pointer_over(area.background_rect) || input.captured) => Outcome {
                consumed: true,
                changed: false,
            },
            _ => Outcome::default(),
        };
        if matches!(input.event, InputKind::PointerUp { .. }) {
            self.held = None;
        }
        let moved = (self.selection(), self.editor.raw_compose().clone()) != before;
        // The selection becomes the primary selection once it is made: when a drag ends, rather than at every move.
        let selected = match &input.event {
            InputKind::PointerMove => false,
            InputKind::PointerUp {
                button: PointerButton::Primary,
            } => input.captured,
            _ => moved,
        };
        if selected
            && self.secret.is_none()
            && let Some(text) = self.editor.selected_text().filter(|text| !text.is_empty())
        {
            context.queue(&self.set_primary, text.to_string());
        }
        if outcome.changed {
            context.queue(&self.on_changed, self.text());
            context.request_layout();
        }
        if outcome.changed || moved {
            context.queue(&self.enable_commands, ());
            self.follow_caret();
            context.request_redraw();
            context.request_reveal();
            if self.focused {
                self.caret_moved = Instant::now();
                self.caret_shown = true;
                context.request_timer(CARET_BLINK / 2);
            }
        }
        if self.held.is_some() {
            context.request_timer(HOLD_INTERVAL);
        }
        if outcome.consumed {
            InputAction::Block
        } else {
            InputAction::Pass
        }
    }
    fn draw(&mut self, context: &mut DrawContext) {
        self.drive(|_| ());
        let area = context.area();
        // The field's context menu has the focus while it is open, and acts on what is selected.
        let selection_shown = self.focused || context.gets_focus_back();
        let renderer = context.renderer();
        let foreground = renderer.foreground();
        let selection = renderer.color(ColorRole::SELECTION);
        let content = area.content_rect;
        let (left, top) = self.text_origin(content);
        renderer.push_scroll_area(content, PhysicalVector::zero());
        let highlights = self.highlights(content, selection_shown);
        let fill = |renderer: &mut GuiRenderer, rect: PhysicalRect, color: Rgba| {
            renderer.draw_theme_quad(render::Quad {
                rect: rect.to_box2d(),
                uv: GuiRenderer::UV_WHITE,
                color,
            })
        };
        for (rect, _) in highlights.iter().filter(|(_, underline)| !underline) {
            fill(renderer, *rect, selection);
        }
        if let Some(layout) = self.layout_ref() {
            renderer.draw_layout(layout, self.editor.raw_text(), (left, top), foreground);
        }
        for (rect, _) in highlights.iter().filter(|(_, underline)| *underline) {
            fill(renderer, *rect, foreground);
        }
        if self.focused
            && self.window_active
            && self.caret_shown
            && let Some(caret) = self.caret()
        {
            let x = (left + caret.x0 as f32).round() as i32;
            let y = (top + caret.y0 as f32).round() as i32;
            let size = PhysicalSize::new(
                self.caret_width.to_physical(self.scale),
                self.line_height().ceil() as i32,
            );
            fill(renderer, PhysicalRect::new(PhysicalPoint::new(x, y), size), foreground);
        }
        renderer.pop_scroll_area();
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE_FIELD
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_changed(&mut self, focused: bool, context: &mut FocusContext) {
        self.focused = focused;
        if focused {
            self.window_active_changed(true, context);
        }
        if !focused && let Some(on_focus_lost) = &self.on_focus_lost {
            context.queue(on_focus_lost, self.text());
        }
        if focused {
            self.follow_caret();
        } else {
            self.remove_preedit();
            self.last_edit = None;
            self.held = None;
        }
    }
    fn window_active_changed(&mut self, active: bool, context: &mut FocusContext) {
        self.window_active = active;
        if active {
            self.caret_shown = true;
            self.caret_moved = Instant::now();
            context.request_timer(CARET_BLINK / 2);
        }
    }
    fn wheel(&mut self, delta: WheelDelta, context: &mut InputContext) -> bool {
        let pixels = delta.pixels(context.area().scale).y;
        if !self.scrolls() || pixels == 0.0 {
            return false;
        }
        // Positive deltas move the text toward its start.
        let position = self.scroll.position().y - pixels as f64 / self.scroll_range() as f64;
        self.scroll.set_position(position, true);
        context.request_redraw();
        true
    }
    fn scrolled_content(&self, area: &Area) -> Option<PhysicalRect> {
        self.scrolls().then(|| {
            let origin = area.content_rect.origin - PhysicalVector::new(0, self.scroll_y());
            PhysicalRect::new(origin, self.scroll.content.get())
        })
    }
    fn timer(&mut self, context: &mut InputContext) {
        // Held above or below the text, the pointer goes on selecting, faster the further away it is.
        if let Some(pointer) = self.held {
            let (x, y) = self.hit_point(pointer, context.area());
            self.drive(|driver| driver.extend_selection_to_point(x, y));
            self.follow_caret();
            context.request_redraw();
            context.request_timer(HOLD_INTERVAL);
            return;
        }
        if !(self.focused && self.window_active) {
            return;
        }
        if self.caret_moved.elapsed() >= CARET_BLINK_FOR {
            // Stopped blinking: shown until the caret moves.
            if !self.caret_shown {
                self.caret_shown = true;
                context.request_redraw();
            }
            return;
        }
        self.caret_shown = !self.caret_shown;
        context.request_redraw();
        context.request_timer(CARET_BLINK / 2);
    }
    fn text_input_purpose(&self) -> InputPurpose {
        if K::PASSWORD {
            InputPurpose::Password
        } else {
            InputPurpose::Normal
        }
    }
    fn text_input_area(&self, area: &Area) -> Option<PhysicalRect> {
        Some(self.caret_rect(area))
    }
    fn reveal_rect(&self, area: &Area) -> PhysicalRect {
        if self.multi_line() {
            // The caret's line, with as much of the field's padding and border as there is around it, so that the
            // first and last lines are shown with the field's edge.
            let caret = self.caret_rect(area);
            let frame = area.border_rect();
            let edges = SideOffsets2D::new(
                area.content_rect.min_y() - frame.min_y(),
                0,
                frame.max_y() - area.content_rect.max_y(),
                0,
            );
            // The user can have scrolled the field away from the caret.
            caret.outer_rect(edges).intersection(&frame).unwrap_or(frame)
        } else {
            area.border_rect()
        }
    }
    fn cursor(&self, _pointer: PhysicalPoint, _area: &Area) -> CursorIcon {
        CursorIcon::Text
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        context: &mut accessibility::AccessibilityContext,
    ) {
        use accessibility::accesskit::{Action as AccessAction, Role, TextPosition, TextSelection};
        node.set_role(if self.secret.is_some() {
            Role::PasswordInput
        } else if self.multi_line() {
            Role::MultilineTextInput
        } else {
            Role::TextInput
        });
        // A password field's value is its mask, as is the text in its runs.
        node.set_value(self.shown(&self.current_text()));
        node.add_action(AccessAction::SetValue);
        node.add_action(AccessAction::SetTextSelection);
        if self.scrolls() {
            node.set_scroll_y(self.scroll_y() as f64);
            node.set_scroll_y_min(0.0);
            node.set_scroll_y_max(self.scroll_range() as f64);
        }
        // One text run per line as shown, so that screen readers can read by character, word and line, and follow the
        // caret.
        let (left, top) = self.text_origin(context.area().content_rect);
        let runs = self.text_runs();
        for run in &runs {
            context.add_child(run.access_node((left, top), context));
        }
        let position = |index: usize| {
            let (run, character_index) = position_in_runs(runs.iter(), index)?;
            Some(TextPosition {
                node: context.child_id(run),
                character_index,
            })
        };
        let (anchor, focus) = self.selection();
        if self.editor.is_cursor_visible()
            && let (Some(anchor), Some(focus)) = (position(anchor), position(focus))
        {
            node.set_text_selection(TextSelection { anchor, focus });
        }
    }
    /// A field takes dropped text, as it takes pasted text, but for a password field, whose text never comes from
    /// somewhere visible, and a field inside another widget (a spin box's), which commits its text itself.
    fn drop_kind(&self, kinds: &[DragKind]) -> Option<DragKind> {
        let takes = self.secret.is_none() && self.on_focus_lost.is_none() && kinds.contains(&DragKind::Text);
        takes.then_some(DragKind::Text)
    }
    /// Inserts the dropped text where it was dropped, as an edit that can be undone.
    fn accept_drop(&mut self, data: &DragData, pointer: PhysicalPoint, context: &mut InputContext) {
        let Some(text) = data.text() else {
            return;
        };
        self.remove_preedit();
        self.last_edit = None;
        let (x, y) = self.hit_point(pointer, context.area());
        self.drive(|driver| driver.move_to_point(x, y));
        if self.insert(text, EditKind::Other).changed {
            context.queue(&self.on_changed, self.text());
            context.request_layout();
        }
        context.queue(&self.enable_commands, ());
        self.follow_caret();
        context.request_redraw();
    }
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        use accessibility::accesskit::{Action as AccessAction, ActionData};
        match (request.action, &request.data) {
            (AccessAction::SetValue, Some(ActionData::Value(value))) => {
                self.remove_preedit();
                self.select_all();
                if self.insert(value, EditKind::Other).changed {
                    context.queue(&self.on_changed, self.text());
                    context.request_layout();
                }
                context.queue(&self.enable_commands, ());
                true
            }
            (AccessAction::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
                self.remove_preedit();
                let runs = self.text_runs();
                let index = |position: &accessibility::accesskit::TextPosition| {
                    let run = runs.get(accessibility::AccessibilityContext::child_index(position.node)?)?;
                    Some(run.index_of(position.character_index))
                };
                let (Some(anchor), Some(focus)) = (index(&selection.anchor), index(&selection.focus)) else {
                    return false;
                };
                self.last_edit = None;
                self.drive(|driver| driver.select_byte_range(anchor, focus));
                context.queue(&self.enable_commands, ());
                self.follow_caret();
                context.request_redraw();
                context.request_reveal();
                true
            }
            _ => false,
        }
    }
}
impl WidgetId<TextField> {
    /// The part of the text that is selected, in bytes, by the user or with [`set_selection`](Self::set_selection). It
    /// is empty where the caret is if nothing is selected, or while an input method is composing text there, which
    /// isn't in [`text`](Self::text) yet. `None` if the field has been deleted.
    ///
    /// It is a range of the text the field has now, so after [`set_text`](Self::set_text) with another text, one read
    /// before may not be a range of it.
    pub fn selection(&self, gui: &Gui) -> Option<Range<usize>> {
        let field = gui.get_widget(*self)?;
        Some(match field.editor.raw_compose() {
            Some(compose) => compose.start..compose.start,
            None => field.editor.raw_selection().text_range(),
        })
    }
    /// Selects `range` of the text, in bytes, with the caret at its end; an empty range only places the caret. The text
    /// stays as it is, and so does the focus. Does nothing if the field has been deleted.
    ///
    /// When a popover or a command's form opens, the text of the single-line field with the focus is selected, so that
    /// typing replaces it, unless the app chose a selection, with this or [`TextFieldBuilder::selection`].
    ///
    /// # Panics
    ///
    /// Panics if `range` isn't a range of [`text`](Self::text): if it is out of bounds, or doesn't start and end
    /// between characters, as slicing the text would.
    pub fn set_selection(&self, gui: &mut Gui, range: Range<usize>) {
        let Some(field) = gui.get_widget_mut(*self) else {
            return;
        };
        field.remove_preedit();
        let text = field.current_text();
        assert!(
            text.get(range.clone()).is_some(),
            "{range:?} isn't a range of the field's text, {:?}",
            text.as_str()
        );
        field.last_edit = None;
        field.selection_chosen = true;
        field.drive(|driver| driver.select_byte_range(range.start, range.end));
        field.follow_caret();
        self.enable_commands(gui);
    }
    /// Shows `text`, a text of the app's state, from now on: see [`Gui::follow_state`].
    ///
    /// While the field has the focus, what the user types stays as it is, even if the state isn't the same: the
    /// handler may have trimmed it, or refused it and kept the text before. The field shows the state once it loses the
    /// focus, or when the state changes other than by typing. So an app that refuses some text should still keep it in
    /// its state, beside the last one it could use, for the user to correct: otherwise it is lost when they go on to
    /// the next field.
    pub fn follow<A: 'static, S: AsRef<str>>(&self, gui: &mut Gui, text: impl Fn(&A) -> S + 'static) {
        /// What the last run saw.
        struct Last {
            /// The text of the state.
            text: String,
            /// The field's text, after showing it.
            shown: String,
        }
        let id = *self;
        let last: RefCell<Option<Last>> = RefCell::new(None);
        gui.follow_state(id, move |gui, state| {
            let text = text(state).as_ref().to_string();
            let before = last.take();
            let focused = gui.focused() == Some(id.into());
            let typing =
                focused && (before.as_ref()).is_some_and(|before| before.text == text || before.shown != id.text(gui));
            if !typing {
                id.set_text(gui, &text);
            }
            // As when a popover opens, whose first field got the focus before it had its text.
            if before.is_none()
                && focused
                && let Some(field) = gui.get_widget_mut(id)
            {
                field.select_line();
            }
            let shown = id.text(gui);
            last.replace(Some(Last { text, shown }));
        });
    }
}
impl<K: TextKind> WidgetId<TextField<K>> {
    /// The text. Empty if the field has been deleted.
    pub fn text(&self, gui: &Gui) -> K::Text {
        gui.get_widget(*self)
            .map_or_else(|| K::app_text(Zeroizing::default()), |field| field.text())
    }
    /// Replaces the text, puts the caret at its end, and forgets the undo history, without calling the handler. A
    /// single-line field turns line breaks into spaces. Does nothing if that is the field's text already, so the caret
    /// and the undo history stay, or if the field has been deleted.
    pub fn set_text(&self, gui: &mut Gui, text: &str) {
        if (gui.get_widget(*self)).is_none_or(|field| *field.current_text() == *field.clean(text)) {
            return;
        }
        if let Some(field) = gui.get_widget_mut(*self) {
            field.set_text(text);
            gui.request_layout(*self);
            self.enable_commands(gui);
        }
    }
    /// Enables the context menu's commands that can do something now, and disables the others.
    fn enable_commands(&self, gui: &mut Gui) {
        let Some(field) = gui.get_widget(*self) else {
            return;
        };
        let commands: Vec<(CommandId, bool)> = (field.commands.iter())
            .map(|(edit, command)| (*command, field.can(*edit)))
            .collect();
        for (command, enabled) in commands {
            if command.is_enabled(gui) != enabled {
                command.set_enabled(gui, enabled);
            }
        }
    }
    /// Does `edit` from the context menu, as its key would.
    fn run_edit(&self, context: &mut EventContext, edit: Edit) {
        let id = *self;
        let gui = context.gui();
        let Some(field) = gui.get_widget_mut(id) else {
            return;
        };
        field.remove_preedit();
        let before = field.selection();
        let edited = field.edit(edit);
        let moved = field.selection() != before;
        field.follow_caret();
        let text = edited.changed.then(|| field.text());
        // Selecting everything makes it the primary selection, as selecting it with keys does.
        let primary = (moved && field.secret.is_none())
            .then(|| field.editor.selected_text().map(str::to_string))
            .flatten()
            .filter(|text| !text.is_empty());
        let (on_changed, copy, paste, set_primary) = (
            field.on_changed.clone(),
            field.copy.clone(),
            field.paste.clone(),
            field.set_primary.clone(),
        );
        if edited.changed || moved {
            gui.request_layout(id);
            gui.reveal(id);
        }
        id.enable_commands(gui);
        let executor = context.executor();
        if let Some(text) = text {
            executor.queue_from(id, &on_changed, text);
        }
        if let Some(text) = edited.copy {
            executor.queue_from(id, &copy, text);
        }
        if edited.paste {
            executor.queue_from(id, &paste, ());
        }
        if let Some(text) = primary {
            executor.queue_from(id, &set_primary, text);
        }
    }
}
