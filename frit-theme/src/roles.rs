//! Typed roles, and the looks a theme gives visual roles.

use std::fmt;

use euclid::{Box2D, SideOffsets2D};
use frit_asset::Bitmap;
use frit_color::Rgba;
use serde::Deserialize;

/// A rectangle in a theme's atlas, in pixels: `min` is inclusive and `max` exclusive.
pub type AtlasRect = Box2D<u32, Bitmap>;
/// The size of a nine-slice's corners on each side, in atlas pixels.
pub type AtlasInsets = SideOffsets2D<u32, Bitmap>;

macro_rules! role_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(&'static str);

        impl $name {
            /// A role named `name`, such as an app's own. Names are dot-separated, from general to specific
            /// (`button.publish`). A role the theme doesn't define falls back to the role named without its last part
            /// (`button`).
            pub const fn new(name: &'static str) -> Self {
                $name(name)
            }
            /// The role's name.
            pub const fn name(&self) -> &'static str {
                self.0
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "{}({:?})", stringify!($name), self.0)
            }
        }
        impl RoleName for $name {
            fn role_name(&self) -> &'static str {
                self.0
            }
        }
    };
}

/// A role's name, for code that handles every kind of role alike.
pub(crate) trait RoleName {
    fn role_name(&self) -> &'static str;
}

role_type! {
    /// What a color is for, such as the window background. The theme gives each role a color.
    ColorRole
}
role_type! {
    /// What text is for, such as body text or a title. The theme gives each role a [`Font`]: a size, a line height and
    /// a weight.
    FontRole
}
role_type! {
    /// What a size is for, such as the height of controls or the size of body text. The theme gives each role a
    /// [`Metric`] in logical pixels.
    MetricRole
}
role_type! {
    /// What a container is, such as a panel or a text field. The theme gives each role a [`Look`] that is drawn behind
    /// the container's content, and whose border is the container's border in layout.
    SurfaceRole
}
role_type! {
    /// What something drawn from the theme's atlas is for, such as a button or a check mark. The theme gives each role a
    /// [`Look`] for each [`VisualState`].
    VisualRole
}

/// What an icon shows, such as opening a document. The theme gives each role an [`Image`](frit_asset::Image), drawn
/// as a template in the foreground color, and an app adds its own with an [`Extension`](crate::Extension).
///
/// Names follow the freedesktop icon naming specification (`document-open`, `edit-delete`), so that the same names find
/// icons in a Linux icon theme. A role that isn't defined falls back to the role named without its last dash-separated
/// part, as the specification says: `edit-clear-all`, then `edit-clear`, then `edit` ([`fallbacks`](Self::fallbacks)).
///
/// # Icons that aren't built in
///
/// Every theme defines the roles in [`BUILT_IN`](Self::BUILT_IN): the icons frit uses, and the most common
/// actions' icons. The other constants are common names from the specification, which a Linux icon theme has, given to
/// the GUI by the host's icon provider (as `frit-wayland` does), but which the built-in themes don't. Where neither
/// the provider nor the theme (with the app's [`Extension`](crate::Extension)s) has one, or a name it falls back to,
/// the icon draws nothing. So an app that uses one either shows it beside a label, or adds the icon to its theme with
/// an extension, so that it shows on every platform and when embedded.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct IconRole(&'static str);

impl IconRole {
    // Built in: every theme defines these.

    /// Adds an item to a list.
    pub const LIST_ADD: IconRole = IconRole("list-add");
    /// Removes an item from a list.
    pub const LIST_REMOVE: IconRole = IconRole("list-remove");
    /// Cuts the selection to the clipboard.
    pub const EDIT_CUT: IconRole = IconRole("edit-cut");
    /// Copies the selection to the clipboard.
    pub const EDIT_COPY: IconRole = IconRole("edit-copy");
    /// Pastes from the clipboard.
    pub const EDIT_PASTE: IconRole = IconRole("edit-paste");
    /// Undoes the last change.
    pub const EDIT_UNDO: IconRole = IconRole("edit-undo");
    /// Redoes the last change undone.
    pub const EDIT_REDO: IconRole = IconRole("edit-redo");
    /// Selects everything.
    pub const EDIT_SELECT_ALL: IconRole = IconRole("edit-select-all");
    /// Deletes something.
    pub const EDIT_DELETE: IconRole = IconRole("edit-delete");
    /// Searches.
    pub const EDIT_FIND: IconRole = IconRole("edit-find");
    /// Clears a field.
    pub const EDIT_CLEAR: IconRole = IconRole("edit-clear");
    /// Opens a document.
    pub const DOCUMENT_OPEN: IconRole = IconRole("document-open");
    /// Saves a document.
    pub const DOCUMENT_SAVE: IconRole = IconRole("document-save");
    /// Goes back, or to the previous item.
    pub const GO_PREVIOUS: IconRole = IconRole("go-previous");
    /// Goes forward, or to the next item.
    pub const GO_NEXT: IconRole = IconRole("go-next");
    /// Goes up, such as to the parent folder.
    pub const GO_UP: IconRole = IconRole("go-up");
    /// Loads something again.
    pub const VIEW_REFRESH: IconRole = IconRole("view-refresh");
    /// Closes a window, tab or panel.
    pub const WINDOW_CLOSE: IconRole = IconRole("window-close");
    /// Minimizes a window, on the title bar frit draws when the desktop doesn't.
    pub const WINDOW_MINIMIZE: IconRole = IconRole("window-minimize");
    /// Maximizes a window, on the title bar frit draws when the desktop doesn't.
    pub const WINDOW_MAXIMIZE: IconRole = IconRole("window-maximize");
    /// Returns a maximized window to its size before, on the title bar frit draws when the desktop doesn't.
    pub const WINDOW_RESTORE: IconRole = IconRole("window-restore");
    /// Shows something larger.
    pub const ZOOM_IN: IconRole = IconRole("zoom-in");
    /// Shows something smaller.
    pub const ZOOM_OUT: IconRole = IconRole("zoom-out");
    /// Shows something at its own size.
    pub const ZOOM_ORIGINAL: IconRole = IconRole("zoom-original");
    /// Shows something as large as fits.
    pub const ZOOM_FIT_BEST: IconRole = IconRole("zoom-fit-best");

    // Common freedesktop names that themes needn't define: see the type's docs.

    /// Creates a new document.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const DOCUMENT_NEW: IconRole = IconRole("document-new");
    /// Saves a document under another name. Falls back to [`DOCUMENT_SAVE`](Self::DOCUMENT_SAVE).
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const DOCUMENT_SAVE_AS: IconRole = IconRole("document-save-as");
    /// Prints a document.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const DOCUMENT_PRINT: IconRole = IconRole("document-print");
    /// Shows a document's properties.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const DOCUMENT_PROPERTIES: IconRole = IconRole("document-properties");
    /// Goes back to the saved document, losing the changes since.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const DOCUMENT_REVERT: IconRole = IconRole("document-revert");
    /// Creates a new folder.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const FOLDER_NEW: IconRole = IconRole("folder-new");
    /// Finds and replaces text. Falls back to [`EDIT_FIND`](Self::EDIT_FIND).
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const EDIT_FIND_REPLACE: IconRole = IconRole("edit-find-replace");
    /// Goes down, or to the item below.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const GO_DOWN: IconRole = IconRole("go-down");
    /// Goes to the start, such as the home folder.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const GO_HOME: IconRole = IconRole("go-home");
    /// Goes to the first item.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const GO_FIRST: IconRole = IconRole("go-first");
    /// Goes to the last item.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const GO_LAST: IconRole = IconRole("go-last");
    /// Goes to the top.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const GO_TOP: IconRole = IconRole("go-top");
    /// Goes to the bottom.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const GO_BOTTOM: IconRole = IconRole("go-bottom");
    /// Goes to a place given by the user, such as a line number.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const GO_JUMP: IconRole = IconRole("go-jump");
    /// Shows something full screen.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const VIEW_FULLSCREEN: IconRole = IconRole("view-fullscreen");
    /// Leaves full screen.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const VIEW_RESTORE: IconRole = IconRole("view-restore");
    /// Sorts in ascending order.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const VIEW_SORT_ASCENDING: IconRole = IconRole("view-sort-ascending");
    /// Sorts in descending order.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const VIEW_SORT_DESCENDING: IconRole = IconRole("view-sort-descending");
    /// Makes text bold.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const FORMAT_TEXT_BOLD: IconRole = IconRole("format-text-bold");
    /// Makes text italic.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const FORMAT_TEXT_ITALIC: IconRole = IconRole("format-text-italic");
    /// Underlines text.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const FORMAT_TEXT_UNDERLINE: IconRole = IconRole("format-text-underline");
    /// Aligns text to the left.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const FORMAT_JUSTIFY_LEFT: IconRole = IconRole("format-justify-left");
    /// Centers text.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const FORMAT_JUSTIFY_CENTER: IconRole = IconRole("format-justify-center");
    /// Aligns text to the right.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const FORMAT_JUSTIFY_RIGHT: IconRole = IconRole("format-justify-right");
    /// Inserts an image.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const INSERT_IMAGE: IconRole = IconRole("insert-image");
    /// Inserts a link.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const INSERT_LINK: IconRole = IconRole("insert-link");
    /// Rotates something a quarter turn counterclockwise.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const OBJECT_ROTATE_LEFT: IconRole = IconRole("object-rotate-left");
    /// Rotates something a quarter turn clockwise.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const OBJECT_ROTATE_RIGHT: IconRole = IconRole("object-rotate-right");
    /// Flips something left to right.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const OBJECT_FLIP_HORIZONTAL: IconRole = IconRole("object-flip-horizontal");
    /// Flips something upside down.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const OBJECT_FLIP_VERTICAL: IconRole = IconRole("object-flip-vertical");
    /// Starts playing, or starts something that runs, such as a timer.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const MEDIA_PLAYBACK_START: IconRole = IconRole("media-playback-start");
    /// Pauses what is playing or running.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const MEDIA_PLAYBACK_PAUSE: IconRole = IconRole("media-playback-pause");
    /// Stops what is playing or running.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const MEDIA_PLAYBACK_STOP: IconRole = IconRole("media-playback-stop");
    /// Skips to the previous track or chapter.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const MEDIA_SKIP_BACKWARD: IconRole = IconRole("media-skip-backward");
    /// Skips to the next track or chapter.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const MEDIA_SKIP_FORWARD: IconRole = IconRole("media-skip-forward");
    /// Starts recording.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const MEDIA_RECORD: IconRole = IconRole("media-record");
    /// Sends a message.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const MAIL_SEND: IconRole = IconRole("mail-send");
    /// Stops something in progress, such as loading.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const PROCESS_STOP: IconRole = IconRole("process-stop");
    /// Searches everywhere, rather than in what is shown.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const SYSTEM_SEARCH: IconRole = IconRole("system-search");
    /// Shows information about the app.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const HELP_ABOUT: IconRole = IconRole("help-about");
    /// Shows the app's help.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const HELP_CONTENTS: IconRole = IconRole("help-contents");
    /// Quits the app.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const APPLICATION_EXIT: IconRole = IconRole("application-exit");
    /// Opens a new window.
    ///
    /// Not built in: see [Icons that aren't built in](Self#icons-that-arent-built-in).
    pub const WINDOW_NEW: IconRole = IconRole("window-new");

    /// The icon roles every theme must define.
    pub const BUILT_IN: &[IconRole] = &[
        Self::LIST_ADD,
        Self::LIST_REMOVE,
        Self::EDIT_CUT,
        Self::EDIT_COPY,
        Self::EDIT_PASTE,
        Self::EDIT_UNDO,
        Self::EDIT_REDO,
        Self::EDIT_SELECT_ALL,
        Self::EDIT_DELETE,
        Self::EDIT_FIND,
        Self::EDIT_CLEAR,
        Self::DOCUMENT_OPEN,
        Self::DOCUMENT_SAVE,
        Self::GO_PREVIOUS,
        Self::GO_NEXT,
        Self::GO_UP,
        Self::VIEW_REFRESH,
        Self::WINDOW_CLOSE,
        Self::WINDOW_MINIMIZE,
        Self::WINDOW_MAXIMIZE,
        Self::WINDOW_RESTORE,
        Self::ZOOM_IN,
        Self::ZOOM_OUT,
        Self::ZOOM_ORIGINAL,
        Self::ZOOM_FIT_BEST,
    ];

    /// An icon role named `name`, as in the freedesktop icon naming specification, such as an app's own.
    pub const fn new(name: &'static str) -> Self {
        IconRole(name)
    }
    /// The role's name.
    pub const fn name(&self) -> &'static str {
        self.0
    }
    /// The role's name, then each shorter name made by removing its last dash-separated part, as the freedesktop icon
    /// naming specification falls back: `edit-clear-all`, `edit-clear`, `edit`.
    pub fn fallbacks(&self) -> impl Iterator<Item = &'static str> + use<> {
        std::iter::successors(Some(self.0), |name| name.rsplit_once('-').map(|(rest, _)| rest))
    }
}
impl fmt::Debug for IconRole {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "IconRole({:?})", self.0)
    }
}

impl ColorRole {
    /// The window background. Hosts clear to it.
    pub const BACKGROUND: ColorRole = ColorRole("background");
    /// Text and icons, and separators.
    pub const FOREGROUND: ColorRole = ColorRole("foreground");
    /// The theme's accent: the focus indicator.
    pub const ACCENT: ColorRole = ColorRole("accent");
    /// The background of selected text.
    pub const SELECTION: ColorRole = ColorRole("selection");
    /// Text that is less important than what is around it, such as the shortcuts in a menu. It should be readable on
    /// the theme's backgrounds and surfaces; on a highlight, such as a hovered menu item or a selected row, the
    /// foreground is drawn instead. Optional: a theme without it uses the foreground.
    pub const FOREGROUND_DIM: ColorRole = ColorRole("foreground.dim");
    /// Separators: thin lines between groups of widgets.
    pub const SEPARATOR: ColorRole = ColorRole("separator");
    /// Links inside text. It should be readable on the theme's backgrounds, surfaces and
    /// [`CODE_BACKGROUND`](Self::CODE_BACKGROUND); on a highlight, such as a selected row, the foreground is drawn
    /// instead. Text in this color is always underlined, so that a link isn't told by its color alone, and nothing but
    /// a link should be in it.
    pub const LINK: ColorRole = ColorRole("link");
    /// Behind code inside other text, such as a command in a sentence. The text's colors should be readable on it. It
    /// isn't drawn on a highlight.
    pub const CODE_BACKGROUND: ColorRole = ColorRole("code.background");
    /// Behind an image with transparent parts in an image view, as a checkerboard with
    /// [`IMAGE_CHECK`](Self::IMAGE_CHECK), which says that they are transparent. Dark and light parts of an image should
    /// both show on the two. Optional: a theme without it uses the background.
    pub const IMAGE_BACKGROUND: ColorRole = ColorRole("background.image");
    /// The other squares of the checkerboard behind an image. Optional: a theme without it has a plain
    /// [`IMAGE_BACKGROUND`](Self::IMAGE_BACKGROUND).
    pub const IMAGE_CHECK: ColorRole = ColorRole("background.image.check");
    /// The color roles every theme must define.
    pub const BUILT_IN: &[ColorRole] = &[
        Self::BACKGROUND,
        Self::FOREGROUND,
        Self::ACCENT,
        Self::SELECTION,
        Self::SEPARATOR,
        Self::LINK,
        Self::CODE_BACKGROUND,
    ];
}

impl FontRole {
    /// Secondary text, such as captions.
    pub const SMALL: FontRole = FontRole("font.small");
    /// Most text: labels, button labels, text fields.
    pub const BODY: FontRole = FontRole("font.body");
    /// Section titles.
    pub const HEADING: FontRole = FontRole("font.heading");
    /// The titles of the smaller parts of a section, in text to read. Falls back to [`HEADING`](Self::HEADING).
    pub const SUBHEADING: FontRole = FontRole("font.heading.sub");
    /// Window and page titles.
    pub const TITLE: FontRole = FontRole("font.title");
    /// Code, commands, diffs and paths, in the theme's code fonts, which are usually monospace.
    pub const CODE: FontRole = FontRole("font.code");
    /// The font roles every theme must define: the type scale. [`SUBHEADING`](Self::SUBHEADING) falls back to one.
    pub const BUILT_IN: &[FontRole] = &[Self::SMALL, Self::BODY, Self::HEADING, Self::TITLE, Self::CODE];
}

fn regular() -> u16 {
    400
}

/// How text of a [`FontRole`] is drawn: its size, line height and weight, and whether it is code.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Font {
    /// The font size, in logical pixels.
    pub size: f32,
    /// The height of a line, in logical pixels.
    pub line_height: f32,
    /// The weight, from 100 (thin) to 900 (black): 400 is regular and 600 semibold. Defaults to 400.
    #[serde(default = "regular")]
    pub weight: u16,
    /// Whether it is drawn in the theme's code fonts rather than its text fonts (see
    /// [`FontSystem::code_family`](crate::FontSystem::code_family)). Defaults to `false`.
    #[serde(default)]
    pub code: bool,
}

impl MetricRole {
    /// The base grid unit that the theme's other metrics are multiples of, a whole number of logical pixels. Style
    /// lengths are in grid units (see [`Theme::grid`](crate::Theme::grid)).
    pub const GRID: MetricRole = MetricRole("grid");
    /// The space between controls that belong together, such as a dialog's buttons, or a slider and its value.
    pub const SPACING_RELATED: MetricRole = MetricRole("spacing.related");
    /// The space between controls that are separate, such as the rows of a form.
    pub const SPACING_UNRELATED: MetricRole = MetricRole("spacing.unrelated");
    /// The space between sections of a window or page, such as a title, a tab view and a row of buttons.
    pub const SPACING_SECTION: MetricRole = MetricRole("spacing.section");
    /// The space between a window's edge and its content, and around a popup's or inline dialog's content. Regions and
    /// lines that reach the edge extend over it.
    pub const WINDOW_PADDING: MetricRole = MetricRole("window.padding");
    /// The space between a region's frame, such as a panel's or a splitter's, and its content, and
    /// between content and a line or region beside it. Regions and lines that reach the frame extend over it.
    pub const PANEL_PADDING: MetricRole = MetricRole("panel.padding");
    /// The height of controls that sit in a row (buttons, text fields, dropdowns), and the size of square ones (check
    /// boxes, the handles of sliders), and the minimum length of a scrollbar's handle.
    pub const CONTROL_HEIGHT: MetricRole = MetricRole("control.height");
    /// The minimum width of a button.
    pub const BUTTON_MIN_WIDTH: MetricRole = MetricRole("button.min_width");
    /// The space around a button's label: side offsets.
    pub const BUTTON_PADDING: MetricRole = MetricRole("button.padding");
    /// The minimum width of a text field.
    pub const FIELD_MIN_WIDTH: MetricRole = MetricRole("field.min_width");
    /// The space between a text field's border and its text: side offsets.
    pub const FIELD_PADDING: MetricRole = MetricRole("field.padding");
    /// The width of a text field's caret.
    pub const CARET_WIDTH: MetricRole = MetricRole("caret.width");
    /// The space between tabs.
    pub const TAB_GAP: MetricRole = MetricRole("tab.gap");
    /// The thickness of a separator.
    pub const SEPARATOR_WIDTH: MetricRole = MetricRole("separator.width");
    /// The minimum width of a spin box, including its buttons.
    pub const SPIN_MIN_WIDTH: MetricRole = MetricRole("spin.min_width");
    /// The width of a spin box's up and down buttons.
    pub const SPIN_BUTTON_WIDTH: MetricRole = MetricRole("spin.button_width");
    /// The space between a list view's row (or grid cell) and its content: side offsets.
    pub const LIST_ROW_PADDING: MetricRole = MetricRole("list.row_padding");
    /// The space around the content of an [`Expander`](https://docs.rs/frit/latest/frit/struct.Expander.html), below its
    /// heading: side offsets. Falls back to [`PANEL_PADDING`](Self::PANEL_PADDING), but the heading has space of its
    /// own, so the content needs less above it.
    pub const EXPANDER_PADDING: MetricRole = MetricRole("panel.padding.expander");
    /// The space around the heading of an [`Expander`](https://docs.rs/frit/latest/frit/struct.Expander.html): side
    /// offsets. Falls back to [`LIST_ROW_PADDING`](Self::LIST_ROW_PADDING), but the arrow's image has empty space around
    /// the arrow, so the heading needs less before it.
    pub const EXPANDER_HEADING_PADDING: MetricRole = MetricRole("list.row_padding.expander");
    /// How far an item of a tree view is indented from the item it is inside, which is also the width of the arrow
    /// before each item. About an icon's width.
    pub const TREE_INDENT: MetricRole = MetricRole("tree.indent");
    /// How far to either side of a splitter's divider it can be grabbed, over the panes. The divider itself is a line
    /// [`SEPARATOR_WIDTH`](Self::SEPARATOR_WIDTH) thick, which would be hard to hit alone.
    pub const SPLITTER_GRAB: MetricRole = MetricRole("splitter.grab");
    /// The thickness of a scroll area's scrollbars. Their handles are at least
    /// [`CONTROL_HEIGHT`](Self::CONTROL_HEIGHT) long.
    pub const SCROLLBAR_WIDTH: MetricRole = MetricRole("scrollbar.width");
    /// The size of an icon's square: icons are drawn at their own size in the middle of it.
    pub const ICON_SIZE: MetricRole = MetricRole("icon.size");
    /// The width of the edge of a segment's inner image on each side, as side offsets: its border, and at the bottom
    /// usually its shadow too. Each segment of a segmented control after the first is drawn over the one before it by
    /// that segment's right value in a row, or its bottom value in a column, so that the edges they share are drawn
    /// once. A pressed look must keep its border where the normal look's is, so that it lines up with its neighbors.
    pub const SEGMENT_OVERLAP: MetricRole = MetricRole("segment.overlap");
    /// The space between a window's title bar, when frit draws it, and its title and buttons, as side offsets.
    pub const TITLEBAR_PADDING: MetricRole = MetricRole("titlebar.padding");
    /// The width and height of the buttons on a window's title bar, when frit draws it.
    pub const TITLEBAR_BUTTON_SIZE: MetricRole = MetricRole("titlebar.button_size");
    /// How far outside a window's frame, when frit draws it, the pointer can grab its edge to resize it. The border
    /// is invisible, and floating windows have it; maximized and tiled ones don't.
    pub const WINDOW_RESIZE_BORDER: MetricRole = MetricRole("window.resize_border");
    /// The metric roles every theme must define.
    pub const BUILT_IN: &[MetricRole] = &[
        Self::GRID,
        Self::SPACING_RELATED,
        Self::SPACING_UNRELATED,
        Self::SPACING_SECTION,
        Self::WINDOW_PADDING,
        Self::PANEL_PADDING,
        Self::CONTROL_HEIGHT,
        Self::BUTTON_MIN_WIDTH,
        Self::BUTTON_PADDING,
        Self::FIELD_MIN_WIDTH,
        Self::FIELD_PADDING,
        Self::CARET_WIDTH,
        Self::TAB_GAP,
        Self::SEPARATOR_WIDTH,
        Self::SEGMENT_OVERLAP,
        Self::SPIN_MIN_WIDTH,
        Self::SPIN_BUTTON_WIDTH,
        Self::LIST_ROW_PADDING,
        Self::TREE_INDENT,
        Self::SPLITTER_GRAB,
        Self::SCROLLBAR_WIDTH,
        Self::ICON_SIZE,
        Self::TITLEBAR_PADDING,
        Self::TITLEBAR_BUTTON_SIZE,
        Self::WINDOW_RESIZE_BORDER,
    ];
    /// The built-in roles whose metric is side offsets rather than one number.
    pub const BUILT_IN_SIDES: &[MetricRole] = &[
        Self::BUTTON_PADDING,
        Self::FIELD_PADDING,
        Self::SEGMENT_OVERLAP,
        Self::LIST_ROW_PADDING,
        Self::TITLEBAR_PADDING,
    ];
}

/// A size in logical pixels: one number, or a value for each side (top, right, bottom, left) for spacing such as
/// padding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metric {
    /// The top, right, bottom and left values. All four are equal for a metric given as one number.
    pub sides: [f32; 4],
}

impl Metric {
    /// The metric as one number, or `None` if its sides differ.
    pub fn value(&self) -> Option<f32> {
        let [top, right, bottom, left] = self.sides;
        (top == right && top == bottom && top == left).then_some(top)
    }
}

impl SurfaceRole {
    /// A group of related controls, such as the page of a tab view.
    pub const PANEL: SurfaceRole = SurfaceRole("panel");
    /// Something shown above the rest of the window, such as a dropdown's menu.
    pub const POPUP: SurfaceRole = SurfaceRole("popup");
    /// A tooltip: a short description of a widget, shown while the pointer rests on it. Optional: without it, a
    /// tooltip is drawn as a [`POPUP`](Self::POPUP).
    pub const POPUP_TOOLTIP: SurfaceRole = SurfaceRole("popup.tooltip");
    /// Where the user enters a value, such as a text field.
    pub const FIELD: SurfaceRole = SurfaceRole("field");
    /// The frame of a window, when frit draws its decorations because the desktop doesn't: around the title bar and
    /// the window's content. Its nine-slice's insets are the frame's border.
    pub const WINDOW: SurfaceRole = SurfaceRole("window");
    /// The frame of a window that isn't the active one. Falls back to [`WINDOW`](Self::WINDOW), whose border it must be
    /// as thick as, so that the content doesn't move when the window is activated.
    pub const WINDOW_INACTIVE: SurfaceRole = SurfaceRole("window.inactive");
    /// A window's title bar, when frit draws it, inside the [`WINDOW`](Self::WINDOW) frame. Its nine-slice's insets are
    /// the title bar's border, such as a line along the bottom that separates it from the content.
    pub const TITLEBAR: SurfaceRole = SurfaceRole("titlebar");
    /// The title bar of a window that isn't the active one. Falls back to [`TITLEBAR`](Self::TITLEBAR), whose border it
    /// must be as thick as.
    pub const TITLEBAR_INACTIVE: SurfaceRole = SurfaceRole("titlebar.inactive");
    /// The surface roles every theme must define.
    pub const BUILT_IN: &[SurfaceRole] = &[Self::PANEL, Self::POPUP, Self::FIELD, Self::WINDOW, Self::TITLEBAR];
}

impl VisualRole {
    /// An ordinary button. Every role whose name starts with `button.` falls back to it.
    pub const BUTTON: VisualRole = VisualRole("button");
    /// A button for a destructive action, such as Delete ([`CommandRole::DELETE`]). It must never be the default
    /// action of a dialog.
    pub const BUTTON_DELETE: VisualRole = VisualRole("button.delete");
    /// A button for an action that is risky but not destructive, such as Overwrite or Disconnect
    /// ([`CommandRole::WARNING`]). Optional: it falls back to [`BUTTON`](Self::BUTTON).
    pub const BUTTON_WARNING: VisualRole = VisualRole("button.warning");
    /// A button for an action that makes something new, such as New or Add ([`CommandRole::CREATE`]). Optional: it
    /// falls back to [`BUTTON`](Self::BUTTON).
    pub const BUTTON_CREATE: VisualRole = VisualRole("button.create");
    /// A button for an action that sends something out of the app, such as Send, Publish or Share
    /// ([`CommandRole::SEND`]). Optional: it falls back to [`BUTTON`](Self::BUTTON).
    pub const BUTTON_SEND: VisualRole = VisualRole("button.send");
    /// The default button, which Enter triggers: the affirmative action of a dialog, such as OK or Save, in green in
    /// the built-in themes.
    pub const BUTTON_DEFAULT: VisualRole = VisualRole("button.default");
    /// A button without a frame until it is hovered, such as an item in a menu.
    pub const BUTTON_FLAT: VisualRole = VisualRole("button.flat");
    /// One of a spin box's up and down buttons: flat until hovered. Optional: it falls back to
    /// [`BUTTON_FLAT`](Self::BUTTON_FLAT).
    pub const BUTTON_FLAT_STEPPER: VisualRole = VisualRole("button.flat.stepper");
    /// A tab. Toggled on, it is the active tab, which joins the panel below it: its look is drawn over the panel's
    /// top border too, so it must be open at the bottom, with the panel's fill.
    pub const BUTTON_TAB: VisualRole = VisualRole("button.tab");
    /// The box of a check box. Toggled on, the check box is checked, which [`CHECKMARK`](Self::CHECKMARK) shows.
    pub const BUTTON_CHECKBOX: VisualRole = VisualRole("button.checkbox");
    /// A dropdown button.
    pub const BUTTON_DROPDOWN: VisualRole = VisualRole("button.dropdown");
    /// The handle of a slider or scrollbar.
    pub const BUTTON_HANDLE: VisualRole = VisualRole("button.handle");
    /// A segment of a segmented control. Its look's [inner image](Shape::Image::inner) is drawn along the sides where
    /// the segment is joined to its neighbors, and each segment after the first is drawn over the one before it by
    /// [`MetricRole::SEGMENT_OVERLAP`]. Toggled on, the segment is selected.
    pub const BUTTON_SEGMENT: VisualRole = VisualRole("button.segment");
    /// The heading of a table's column that can be sorted by, joined on every side: to the headings beside it, the
    /// frame above it and the rows below it. Falls back to [`BUTTON_SEGMENT`](Self::BUTTON_SEGMENT).
    pub const BUTTON_HEADING: VisualRole = VisualRole("button.segment.heading");
    /// The buttons on a window's title bar (minimize, maximize, close), when frit draws it because the desktop
    /// doesn't. They show icons in the title bar's foreground.
    pub const BUTTON_TITLEBAR: VisualRole = VisualRole("button.titlebar");
    /// The buttons on the title bar of a window that isn't the active one. Falls back to
    /// [`BUTTON_TITLEBAR`](Self::BUTTON_TITLEBAR).
    pub const BUTTON_TITLEBAR_INACTIVE: VisualRole = VisualRole("button.titlebar.inactive");
    /// The check mark of a check box that is on.
    pub const CHECKMARK: VisualRole = VisualRole("checkmark");
    /// An arrow pointing down, as on a dropdown button.
    pub const ARROW_DOWN: VisualRole = VisualRole("arrow.down");
    /// Grip lines on a handle that is dragged sideways, such as a horizontal slider's: drawn at their own size in the
    /// middle of the handle, in its foreground color.
    pub const GRIP: VisualRole = VisualRole("grip");
    /// Grip lines on a handle that is dragged up and down, such as a vertical slider's. Falls back to
    /// [`GRIP`](Self::GRIP).
    pub const GRIP_COLUMN: VisualRole = VisualRole("grip.column");
    /// A small arrow pointing up, as on a spin box's up button, which is half a control tall.
    pub const ARROW_UP_SMALL: VisualRole = VisualRole("arrow.up.small");
    /// A small arrow pointing down, as on a spin box's down button, or before a tree view's expanded item.
    pub const ARROW_DOWN_SMALL: VisualRole = VisualRole("arrow.down.small");
    /// A small arrow pointing right, as before a tree view's collapsed item.
    pub const ARROW_RIGHT_SMALL: VisualRole = VisualRole("arrow.right.small");
    /// The arrow beside the heading of the column a table is sorted by, ascending, so pointing up. Falls back to
    /// [`ARROW_UP_SMALL`](Self::ARROW_UP_SMALL). It should look different from a dropdown button's arrow, since the
    /// heading opens nothing.
    pub const ARROW_UP_SORT: VisualRole = VisualRole("arrow.up.small.sort");
    /// The arrow beside the heading of the column a table is sorted by, descending, so pointing down. Falls back to
    /// [`ARROW_DOWN_SMALL`](Self::ARROW_DOWN_SMALL).
    pub const ARROW_DOWN_SORT: VisualRole = VisualRole("arrow.down.small.sort");
    /// The track a slider or scrollbar handle moves along, drawn behind the handle over the whole slider.
    pub const TRACK: VisualRole = VisualRole("track");
    /// The track of a scrollbar, behind the handle, over the whole scrollbar. Square, since it isn't something to press
    /// and sits at the edge of the scrolled content. Falls back to [`TRACK`](Self::TRACK).
    pub const TRACK_SCROLLBAR: VisualRole = VisualRole("track.scrollbar");
    /// The background of a progress bar, over the whole bar. Falls back to [`TRACK`](Self::TRACK).
    pub const TRACK_PROGRESS: VisualRole = VisualRole("track.progress");
    /// The bar of a progress bar, drawn over its track from the start, as long as the progress.
    pub const PROGRESS: VisualRole = VisualRole("progress");
    /// Where a splitter's divider can be grabbed: its line and [`MetricRole::SPLITTER_GRAB`] to either side of it,
    /// over the edges of the panes, behind the line. Usually nothing until it is hovered or pressed, when it shows what
    /// can be grabbed.
    pub const SPLITTER: VisualRole = VisualRole("splitter");
    /// A row of a list view, or a cell of one laid out as a grid, behind its content. Flat, with a hover look; toggled
    /// on, the row is selected, in the selection color.
    pub const LIST_ROW: VisualRole = VisualRole("list.row");
    /// The focus indicator of a widget with rounded corners, such as a button: drawn over it after keyboard
    /// navigation.
    pub const FOCUS: VisualRole = VisualRole("focus");
    /// The focus indicator of something with square corners and no border of its own, such as a list's current row or
    /// a scroll area: at its edge. Falls back to [`FOCUS`](Self::FOCUS).
    pub const FOCUS_SQUARE: VisualRole = VisualRole("focus.square");
    /// The focus indicator of a text field (or a spin box), drawn over the field's frame, so inside its border. Falls
    /// back to [`FOCUS_SQUARE`](Self::FOCUS_SQUARE).
    pub const FOCUS_SQUARE_FIELD: VisualRole = VisualRole("focus.square.field");
    /// The ring around what something dragged would be dropped on, shaped like [`FOCUS`](Self::FOCUS) and drawn over
    /// the same rectangle, in another color, while what is dragged is over something that accepts it.
    pub const DROP: VisualRole = VisualRole("drop");
    /// The drop ring around something with square corners, shaped like [`FOCUS_SQUARE`](Self::FOCUS_SQUARE). Falls
    /// back to [`DROP`](Self::DROP).
    pub const DROP_SQUARE: VisualRole = VisualRole("drop.square");
    /// The drop ring around a text field, shaped like [`FOCUS_SQUARE_FIELD`](Self::FOCUS_SQUARE_FIELD). Falls back to
    /// [`DROP_SQUARE`](Self::DROP_SQUARE).
    pub const DROP_SQUARE_FIELD: VisualRole = VisualRole("drop.square.field");
    /// The visual roles every theme must define. The other `button.` roles fall back to [`BUTTON`](Self::BUTTON).
    pub const BUILT_IN: &[VisualRole] = &[
        Self::BUTTON,
        Self::CHECKMARK,
        Self::ARROW_DOWN,
        Self::ARROW_UP_SMALL,
        Self::ARROW_DOWN_SMALL,
        Self::ARROW_RIGHT_SMALL,
        Self::GRIP,
        Self::TRACK,
        Self::PROGRESS,
        Self::LIST_ROW,
        Self::SPLITTER,
        Self::FOCUS,
        Self::DROP,
    ];
}

/// What a [`Command`](../frit/struct.Command.html) does, which the buttons built from it show by color: a
/// [`VisualRole`] named `button.something`, such as [`DELETE`](Self::DELETE), [`CREATE`](Self::CREATE) or an app's own
/// `button.publish`.
///
/// Most commands have no role, and their buttons are drawn as [`VisualRole::BUTTON`], gray in the built-in themes. A
/// role is for the few actions worth telling apart at a glance. Only buttons take the role's color: menu items look
/// the same whatever their command's role. Every role but [`DELETE`](Self::DELETE) is optional in a theme, falling back
/// along its name to `button`.
///
/// The roles of the other kinds of button (`button.tab`, `button.checkbox`, `button.segment`, `button.dropdown`,
/// `button.handle`, `button.flat`, `button.titlebar`) come from the widget that creates the button, and
/// `button.default` from being a window's default button rather than from a role, so none of them, nor the roles named
/// after them, can be a command role.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CommandRole(VisualRole);

impl CommandRole {
    /// A destructive action, such as Delete, in red in the built-in themes. A button with this role, or one named
    /// after it (`button.delete.forever`), can't be a window's default button.
    pub const DELETE: CommandRole = CommandRole(VisualRole::BUTTON_DELETE);
    /// An action that is risky but not destructive, such as Overwrite, Force Quit or Disconnect, in orange in the
    /// built-in themes.
    pub const WARNING: CommandRole = CommandRole(VisualRole::BUTTON_WARNING);
    /// An action that makes something new, such as New, Add or Compose, in teal in the built-in themes.
    pub const CREATE: CommandRole = CommandRole(VisualRole::BUTTON_CREATE);
    /// An action that sends something out of the app, such as Send, Publish or Share, in indigo in the built-in
    /// themes.
    pub const SEND: CommandRole = CommandRole(VisualRole::BUTTON_SEND);
    /// The visual roles of other kinds of button, which a command role can't be or be named after.
    const RESERVED: &[&str] = &[
        "button.default",
        "button.flat",
        "button.tab",
        "button.checkbox",
        "button.dropdown",
        "button.handle",
        "button.segment",
        "button.titlebar",
    ];

    /// A command role named `name`, such as an app's own `button.publish`, which falls back along its name to
    /// `button`, as visual roles do.
    ///
    /// # Panics
    ///
    /// Panics, at compile time when used in a constant, if `name` doesn't start with `button.`, or is the role of
    /// another kind of button or named after one (see [`CommandRole`]).
    pub const fn new(name: &'static str) -> Self {
        assert!(
            starts_with(name, "button.") && name.len() > "button.".len(),
            "a command role's name starts with `button.`"
        );
        let mut index = 0;
        while index < Self::RESERVED.len() {
            assert!(
                !is_or_under(name, Self::RESERVED[index]),
                "a command role can't be the role of another kind of button"
            );
            index += 1;
        }
        CommandRole(VisualRole::new(name))
    }
    /// The visual role the button is drawn with, for a [`RoleSet`](crate::RoleSet).
    pub const fn visual(self) -> VisualRole {
        self.0
    }
    /// Whether the role is for a destructive action: [`DELETE`](Self::DELETE), or a role named after it.
    pub const fn is_destructive(self) -> bool {
        is_or_under(self.0.name(), "button.delete")
    }
}
impl fmt::Debug for CommandRole {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "CommandRole({:?})", self.0.name())
    }
}

/// Whether `name` starts with `prefix`.
const fn starts_with(name: &str, prefix: &str) -> bool {
    let (name, prefix) = (name.as_bytes(), prefix.as_bytes());
    if name.len() < prefix.len() {
        return false;
    }
    let mut index = 0;
    while index < prefix.len() {
        if name[index] != prefix[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Whether `name` is the role `role` or a role that falls back to it: `role` followed by a dot and more.
const fn is_or_under(name: &str, role: &str) -> bool {
    starts_with(name, role) && (name.len() == role.len() || name.as_bytes()[role.len()] == b'.')
}

/// How the user is interacting with something drawn with a visual role.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Interaction {
    /// Enabled, with the pointer elsewhere.
    #[default]
    Normal,
    /// The pointer is over it.
    Hover,
    /// It is being pressed.
    Press,
    /// It is disabled and ignores input.
    Disabled,
}

/// The state a visual role is drawn in: the interaction, and whether it is toggled on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VisualState {
    /// How the user is interacting with it.
    pub interaction: Interaction,
    /// Whether it is on, for check boxes, selected segments and the active tab.
    pub toggled: bool,
}

impl VisualState {
    /// The state for `interaction`, toggled on or not.
    pub const fn new(interaction: Interaction, toggled: bool) -> Self {
        VisualState { interaction, toggled }
    }
    /// The index of the state's look in a [`Visual`].
    fn index(self) -> usize {
        self.interaction as usize + if self.toggled { 4 } else { 0 }
    }
}

fn transparent() -> Rgba {
    Rgba::NONE
}

/// The colors of the parts of a template image.
///
/// Every image in a theme's atlas is a template: each of its channels holds how much of one part covers each pixel,
/// without the part's color. Red is the fill, green the border, blue the highlight and alpha the shadow, and the parts
/// don't overlap, so together they add up to the image's coverage. The image is drawn by painting each part with its
/// color. A part without a color isn't drawn.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PartColors {
    /// The red channel: the body of a button, or the whole of a single-color image such as an icon.
    #[serde(default = "transparent")]
    pub fill: Rgba,
    /// The green channel: the outline.
    #[serde(default = "transparent")]
    pub border: Rgba,
    /// The blue channel: the light edge.
    #[serde(default = "transparent")]
    pub highlight: Rgba,
    /// The alpha channel: the dark edge.
    #[serde(default = "transparent")]
    pub shadow: Rgba,
}

impl PartColors {
    /// Every part in `color`.
    pub const fn splat(color: Rgba) -> Self {
        PartColors {
            fill: color,
            border: color,
            highlight: color,
            shadow: color,
        }
    }
    /// The colors with `f` applied to each.
    pub fn map(self, f: impl Fn(Rgba) -> Rgba) -> Self {
        PartColors {
            fill: f(self.fill),
            border: f(self.border),
            highlight: f(self.highlight),
            shadow: f(self.shadow),
        }
    }
}

/// What a look draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A template image from the atlas. With insets, it is a nine-slice stretched over the area it is drawn in;
    /// without, it is drawn at its own size, centered.
    Image {
        /// Where the image is in the atlas.
        rect: AtlasRect,
        /// The size of its corners, for a nine-slice.
        insets: Option<AtlasInsets>,
        /// For a nine-slice, another image of the same size and insets, whose cells are drawn instead along the sides
        /// where the shape is joined to its neighbors, such as the square edges between the segments of a segmented
        /// control.
        inner: Option<AtlasRect>,
    },
    /// The whole area, in [`Look::colors`]'s fill color.
    Fill,
}

/// How a visual role looks in one state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// What it draws.
    pub shape: Shape,
    /// The colors of the image's parts, or for [`Shape::Fill`], the fill color. `None` draws every part in the
    /// foreground color that applies where it is drawn, which is how icons follow the text color.
    pub colors: Option<PartColors>,
    /// The color of text and icons drawn on it, such as a button's label. `None` keeps the foreground color.
    pub foreground: Option<Rgba>,
}

/// A change a theme makes to a look to derive a state it doesn't define.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tint {
    /// The red, green and blue of every color are multiplied by this. Above 1 brightens. Doesn't apply to the
    /// foreground.
    #[serde(default = "one")]
    pub multiply: f32,
    /// The opacity of every color, including the foreground, is multiplied by this.
    #[serde(default = "one")]
    pub opacity: f32,
    /// Makes the look flat: the highlight takes the fill's color, and the shadow isn't drawn. The built-in themes'
    /// disabled controls are flat (`frit-theme/themes/DESIGN.md`, States).
    #[serde(default)]
    pub flat: bool,
}

fn one() -> f32 {
    1.0
}

impl Tint {
    /// No change.
    pub const NONE: Tint = Tint {
        multiply: 1.0,
        opacity: 1.0,
        flat: false,
    };
    /// `colors` with the tint applied: flattened if the tint is flat, then each color tinted.
    pub fn apply_parts(self, mut colors: PartColors) -> PartColors {
        if self.flat {
            colors.highlight = colors.fill;
            colors.shadow = Rgba::NONE;
        }
        colors.map(|color| self.apply(color))
    }
    /// `color` with the tint applied.
    pub fn apply(self, color: Rgba) -> Rgba {
        (color * self.multiply).with_alpha(color.a * self.opacity)
    }
    /// `color` with only the tint's opacity applied, for foreground colors.
    pub fn apply_opacity(self, color: Rgba) -> Rgba {
        color.mul_alpha(self.opacity)
    }
}

/// How a theme derives the looks of the states its visual roles don't define, from their normal (or toggled) look.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StateRules {
    /// For [`Interaction::Hover`].
    pub hover: Tint,
    /// For [`Interaction::Press`].
    pub press: Tint,
    /// For [`Interaction::Disabled`].
    pub disabled: Tint,
}

impl StateRules {
    fn tint(&self, interaction: Interaction) -> Tint {
        match interaction {
            Interaction::Normal => Tint::NONE,
            Interaction::Hover => self.hover,
            Interaction::Press => self.press,
            Interaction::Disabled => self.disabled,
        }
    }
}

/// The looks of a visual role: one for each [`VisualState`], of which only the normal look is required.
#[derive(Clone, Debug, PartialEq)]
pub struct Visual {
    pub(crate) looks: [Option<Look>; 8],
}

impl Visual {
    /// The look for `state` that the theme defines, if any.
    pub fn defined(&self, state: VisualState) -> Option<&Look> {
        self.looks[state.index()].as_ref()
    }
    /// The look for `state`, and the tint to draw it with.
    ///
    /// A state the theme doesn't define is derived: a toggled state from the toggled look (or, without one, the
    /// untoggled state), and an interaction from the normal look of the same toggled state, tinted by `rules`.
    pub fn look(&self, state: VisualState, rules: &StateRules) -> (Look, Tint) {
        if let Some(look) = self.defined(state) {
            return (*look, Tint::NONE);
        }
        let toggled_normal = VisualState::new(Interaction::Normal, true);
        if state.toggled
            && let Some(look) = self.defined(toggled_normal)
        {
            return (*look, rules.tint(state.interaction));
        }
        let untoggled = VisualState::new(state.interaction, false);
        if let Some(look) = self.defined(untoggled) {
            return (*look, Tint::NONE);
        }
        let normal = self.looks[0].expect("a visual always has a normal look");
        (normal, rules.tint(state.interaction))
    }
}
