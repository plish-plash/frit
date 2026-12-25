mod action_bar;
mod breadcrumbs;
mod builder;
mod button;
mod canvas;
mod document;
mod dropdown;
mod exclusive;
mod expander;
mod feed;
mod form;
mod group;
mod image_view;
mod label;
mod list;
mod list_core;
mod menu;
mod more;
mod outline;
mod paragraph;
mod picture;
mod pointer_hold;
mod popover_button;
mod progress;
mod rows;
mod scroll;
mod segmented;
mod slider;
mod spin;
mod split;
mod splitter;
mod table;
mod tabs;
mod text;
mod titlebar;
mod tree;

pub use self::{
    action_bar::*, breadcrumbs::*, builder::*, button::*, canvas::*, document::*, dropdown::*, expander::*, feed::*,
    form::*, group::*, image_view::*, label::*, list::*, more::*, paragraph::*, picture::*, popover_button::*,
    progress::*, scroll::*, segmented::*, slider::*, spin::*, split::*, splitter::*, table::*, tabs::*, text::*,
    titlebar::*, tree::*,
};
pub(crate) use self::{exclusive::*, menu::*, pointer_hold::*};
use crate::*;

/// Conversion to [`Any`], so that [`Gui`] can downcast widgets to their concrete type.
///
/// Implemented automatically for every [`Widget`]; you never need to implement it.
pub trait Upcast {
    /// `self` as `&dyn Any`.
    fn as_any(&self) -> &dyn Any;
    /// `self` as `&mut dyn Any`.
    fn as_any_mut(&mut self) -> &mut dyn Any;
    /// The name of the concrete type, for error messages.
    fn type_name(&self) -> &'static str;
}

/// The behavior of a node: its intrinsic size, its response to input and how it draws.
///
/// Only [`draw`](Self::draw) is required. A widget is created by a builder that returns a [`WidgetId`], and changed
/// through methods on that `WidgetId` that take `&mut Gui`. Widgets should draw through the theme rather than with
/// literal colors (see ARCHITECTURE.md, Custom widgets). The `custom_widget` example of
/// `frit-winit` is a step-by-step guide to writing one.
#[allow(unused)]
pub trait Widget: Upcast + 'static {
    /// Returns the size of the widget's content in physical pixels, given the space available for the node's content
    /// box. The node is at least this size, and at least as large as its children.
    ///
    /// Convert the widget's own logical sizes, such as a font size, with [`ToPhysical`] at
    /// [`context.scale()`](LayoutContext::scale). Text is shaped at its physical size, so the text that is measured is
    /// the text that is drawn.
    ///
    /// - It may be called several times in a layout pass, in different spaces (a row that doesn't fit asks how small
    ///   its [shrinking](Shrink) children get), and must return the same result for the same input. Work out what
    ///   drawing needs again in [`layout`](Self::layout): the last call isn't necessarily for the final area.
    /// - What it returns is kept for later layouts too, until the widget requests layout
    ///   ([`InputContext::request_layout`], [`Gui::request_layout`]): request it whenever the result may change.
    /// - An axis may be [`Limit::Unbounded`], and the widget must still return a finite size for it.
    /// - The final area may be larger or smaller than the size returned here.
    ///
    /// The default returns zero, so the node's size comes from its style and children.
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        PhysicalSize::zero()
    }
    /// Called once per layout pass with the node's final area, unless the node is hidden. Cache anything that depends
    /// on the final size here. The node's size is settled by then: what the widget measures mustn't depend on it.
    fn layout(&mut self, area: &Area, context: &mut LayoutContext) {}
    /// The widths of the columns of a node laid out as [`Columns::Custom`], in physical pixels, when its content box is
    /// `width` wide, or the widths they would best have if that is unbounded. They should fit in `width`, with the gaps
    /// between them. Nodes whose widgets share their widths line up, as the rows of a table do. Like what
    /// [`measure`](Self::measure) returns, the result must be the same for the same input until the widget requests
    /// layout.
    ///
    /// The default is one column, as wide as there is room for.
    fn column_widths(&mut self, width: Limit, context: &mut LayoutContext) -> Vec<i32> {
        vec![width.bound().unwrap_or(0)]
    }
    /// Handles an input event.
    ///
    /// Called for every event routed through the tree, on every visible node, including events another widget has
    /// already consumed ([`GuiInput::blocked`]), so the widget can clear its hover state. Hit-test with
    /// [`GuiInput::pointer_over`], against the widget's [`area`](InputContext::area) (usually its `content_rect`).
    /// Consuming a press of the primary button captures the pointer until it is released (see [`Gui::handle_input`]),
    /// and so does one of another button if the widget asks ([`InputContext::capture_pointer`]).
    /// To run app code, [queue](InputContext::queue) an event on `context`. When the widget's appearance changes, call
    /// [`InputContext::request_redraw`], and when its measured size may change, [`InputContext::request_layout`].
    ///
    /// A disabled widget (see [`Gui::set_enabled`]) sees only pointer events, always blocked, and `Gui` consumes those
    /// over it; it needs no checks of its own.
    ///
    /// The default passes every event.
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        InputAction::Pass
    }
    /// Draws the widget within its [`area`](DrawContext::area). Called every frame for visible nodes, after the node's
    /// surface and before its children.
    fn draw(&mut self, context: &mut DrawContext);
    /// For a widget that scrolls its children, the offset to move them by. The children are then clipped to
    /// `area.content_rect`, both when drawing and for pointer input. Offsets and clips of nested scroll areas combine.
    ///
    /// The default returns `None`: the children are neither moved nor clipped.
    fn scroll_offset(&self, area: &Area) -> Option<PhysicalVector> {
        None
    }
    /// Handles the mouse wheel, for a widget that scrolls. Returns whether it scrolled (or would have, but is already
    /// at the end); if not, the event is offered to the node's parent.
    ///
    /// Called after [`input`](Self::input), on the topmost widget that consumed the wheel event, then on its ancestors.
    /// Also called, with pixels, while a drag is held near the edge of a widget with
    /// [`scrolled_content`](Self::scrolled_content), if that reaches further that way. The default returns `false`.
    fn wheel(&mut self, delta: WheelDelta, context: &mut InputContext) -> bool {
        false
    }
    /// For a widget that [`wheel`](Self::wheel) scrolls, where all of what it scrolls is now, in the coordinates of
    /// `area`, whose content box shows a part of it.
    ///
    /// The default is the children of a widget with a [`scroll_offset`](Self::scroll_offset). A widget that scrolls
    /// what it draws itself, as a text field does, returns where that is.
    fn scrolled_content(&self, area: &Area) -> Option<PhysicalRect> {
        let offset = self.scroll_offset(area)?;
        Some(PhysicalRect::new(area.content_rect.origin + offset, area.children_size))
    }
    /// Describes the widget to assistive technology, by filling in `node`: its role, its name if it has one that
    /// can't be inferred, its state and the actions it supports. `Gui` has already set the bounds, the children, the
    /// [`Focus`](accessibility::accesskit::Action::Focus) action for focusable widgets, and the role
    /// [`GenericContainer`](accessibility::accesskit::Role::GenericContainer).
    ///
    /// A widget without a name of its own, such as a button with a text label inside it, is named after the text of
    /// the labels inside it if its role is one that is named by its content (see [`accessibility`]).
    ///
    /// `context` has the widget's area, converts rectangles to bounds, and adds nodes of the widget's own as children
    /// of `node`, such as the text runs of a text field.
    ///
    /// The default leaves `node` as it is.
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        context: &mut accessibility::AccessibilityContext,
    ) {
    }
    /// Performs an action that assistive technology requested, such as
    /// [`Click`](accessibility::accesskit::Action::Click) for a button. Queue events and request redraws on `context`,
    /// as in [`input`](Self::input). Returns whether the widget handled it.
    ///
    /// Only actions the widget declared in [`accessibility`](Self::accessibility) are requested.
    /// [`Focus`](accessibility::accesskit::Action::Focus) is handled by `Gui`. The default handles nothing.
    fn accessibility_action(
        &mut self,
        request: &accessibility::accesskit::ActionRequest,
        context: &mut InputContext,
    ) -> bool {
        false
    }
    /// For a widget that takes text input (a text field), where the caret is, in the same coordinates as `area`;
    /// `None` for every other widget. While a widget that takes text has the focus, keys without Ctrl, Alt or the logo
    /// key don't trigger shortcuts, and the host enables the input method (see [`Gui::text_input`]).
    ///
    /// The default is `None`.
    fn text_input_area(&self, area: &Area) -> Option<PhysicalRect> {
        None
    }
    /// For a widget that takes text input, what kind of text it is, which the host tells the input method (see
    /// [`Gui::text_input`]). Only asked while [`text_input_area`](Self::text_input_area) is `Some`.
    ///
    /// The default is [`InputPurpose::Normal`].
    fn text_input_purpose(&self) -> InputPurpose {
        InputPurpose::Normal
    }
    /// Called when the widget gains (`true`) or loses (`false`) keyboard focus. A redraw follows. Events queued on
    /// `context`, such as a field committing its text when it loses the focus, run with the next events the host runs
    /// (see [`FocusContext`]). The default does nothing.
    fn focus_changed(&mut self, focused: bool, context: &mut FocusContext) {}
    /// Called on the focused widget when the GUI's window gets the keyboard (`true`) or loses it (`false`), while the
    /// widget keeps the focus within the GUI ([`Gui::set_window_active`]). A widget that gains the focus while the
    /// window doesn't have the keyboard gets `false` right after [`focus_changed`](Self::focus_changed). A redraw
    /// follows.
    ///
    /// For what shows where typing goes, such as a caret, which a window without the keyboard doesn't show: the GUI
    /// hides the focus indicator itself. Don't commit or cancel anything here, since the user is coming back. The
    /// default does nothing.
    fn window_active_changed(&mut self, active: bool, context: &mut FocusContext) {}
    /// Called on the widget of a popup's node when the popup stopped being shown without being removed by
    /// [`Gui::remove_popup`]: the host dismissed it ([`Gui::dismiss_popup`]), or the popup it was opened from closed. The
    /// popup is already removed; queue an event on `context` so that what opened it can clean up, as a dropdown's menu
    /// does. The events run with the next events the host runs. The default does nothing.
    fn dismissed(&mut self, context: &mut FocusContext) {}
    /// Called once when the timer the widget asked for is due ([`InputContext::request_timer`],
    /// [`FocusContext::request_timer`], [`DrawContext::request_timer`]), for what happens over time without input: a
    /// caret blinking, or a held button repeating. A widget has one timer at a time, and asks again here to be called
    /// again. Queue events and request redraws on `context`, as in [`input`](Self::input). Timers aren't exact: the host calls this as soon as
    /// it can after the timer is due, and a widget deleted first isn't called. The default does nothing.
    ///
    /// Timers need the host's help (see [`Gui::next_timer`]); a host that doesn't call [`Gui::handle_timers`] never
    /// calls this, so a widget must work without it, as a caret that doesn't blink still shows where typing goes.
    fn timer(&mut self, context: &mut InputContext) {}
    /// The part of the widget to scroll into view when it is focused from the keyboard or asks for it with
    /// [`InputContext::request_reveal`], in the same coordinates as `area`. The default is the border box.
    fn reveal_rect(&self, area: &Area) -> PhysicalRect {
        area.border_rect()
    }
    /// For a widget that scrolls its children (see [`scroll_offset`](Self::scroll_offset)), scrolls so that `rect`,
    /// in the children's unscrolled layout coordinates, is visible, moving as little as possible. Returns whether it
    /// scrolled. The default does nothing and returns `false`.
    fn scroll_to_reveal(&mut self, rect: PhysicalRect, area: &Area) -> bool {
        false
    }
    /// Whether the widget can take keyboard focus, through Tab or a click. A focusable widget must be operable from the
    /// keyboard: it handles keys while [`GuiInput::focused`] is set.
    ///
    /// The default is `false`. A disabled widget isn't focusable, whatever this returns (see [`Gui::set_enabled`]).
    fn focusable(&self) -> bool {
        false
    }
    /// For a widget made of others, the node inside it that has the keys of the whole, such as the rows of a
    /// [`ListView`]: it takes the focus when the app gives it to this widget ([`Gui::set_focus`]). The widget isn't
    /// [`focusable`](Self::focusable) itself. The default is `None`.
    fn focus_target(&self) -> Option<NodeId> {
        None
    }
    /// Called when the [`Gui`]'s theme is replaced ([`Gui::set_theme`]), before the tree is laid out again. A widget
    /// that keeps something from the theme, such as a label's font system, takes the new theme's here. Roles need
    /// nothing: they are resolved when the widget measures and draws. The default does nothing.
    fn theme_changed(&mut self, theme: &Theme) {}
    /// The visual the theme draws over the widget's [`focus_rect`](Self::focus_rect) while it has keyboard focus,
    /// matching its shape: [`VisualRole::FOCUS`] for rounded corners (the default), [`VisualRole::FOCUS_SQUARE`] for
    /// square ones, or [`VisualRole::FOCUS_SQUARE_FIELD`] for a text field's frame.
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS
    }
    /// Whether the theme draws the focus indicator around this widget while one of its descendants has keyboard focus,
    /// instead of around the focused widget: for a widget built around a focusable one, such as a spin box around its
    /// text field. The nearest such ancestor of the focused widget shows it. The default is `false`.
    fn shows_focus_for_descendants(&self) -> bool {
        false
    }
    /// Where the theme draws the focus indicator while the widget has keyboard focus, in the same coordinates as
    /// `area`. The default is the widget's border box. A widget that draws itself beyond its border box, such as a
    /// segment of a segmented control drawn over the edge it shares with its neighbor, returns the rectangle it draws,
    /// so that the indicator follows its shape.
    fn focus_rect(&self, area: &Area, theme: &Theme) -> PhysicalRect {
        area.border_rect()
    }
    /// For a widget in several places, such as a link that goes on to the next line, where the theme draws a focus
    /// indicator around each, in the same coordinates as `area`. The default is [`focus_rect`](Self::focus_rect) alone.
    fn focus_rects(&self, area: &Area, theme: &Theme) -> Vec<PhysicalRect> {
        vec![self.focus_rect(area, theme)]
    }
    /// What the widget is for borders and padding (DESIGN.md, Surfaces and borders): content, a region with a frame of
    /// its own that merges with the borders it reaches, a line that divides its container, or a container made of
    /// other widgets that passes the borders it reaches on to them, as a plain container or as a region with something
    /// attached to it. `Gui` works out the node's margin, padding and
    /// border from it, and from where the node is, before every layout. The default is [`Framing::Content`].
    fn framing(&self) -> Framing {
        Framing::Content
    }
    /// What the widget becomes in the menu of a [`MoreButton`], while the row it is in is too narrow for it and drops
    /// it ([`Shrink::Drop`]). A widget that does something when it is activated, as a button does, returns
    /// [`WhenDropped::Activate`], so that it can still be reached. Asked each time the menu opens.
    ///
    /// The default is [`WhenDropped::Unlisted`].
    fn when_dropped(&self) -> WhenDropped {
        WhenDropped::Unlisted
    }
    /// A tooltip from the widget's own state, such as a shortened label's whole text, shown as one set with
    /// [`Gui::set_tooltip`] is, when the pointer rests on the widget or a node inside it. A tooltip set on the node or
    /// a node around it replaces it. Asked when the pointer moves onto the widget, and again when the tooltip shows.
    ///
    /// The default is `None`.
    fn tooltip(&self) -> Option<String> {
        None
    }
    /// For a widget that shows text to be read, as a [`Paragraph`] does, the text, which a [`Document`] around the
    /// widget lets the user select and copy, together with the text around it. Return the same one each time. Not for
    /// the name of a control. The default is `None`.
    fn selectable_text(&self) -> Option<&SelectableText> {
        None
    }
    /// The cursor to show while the pointer is over the widget at `pointer` (in the same coordinates as `area`), or
    /// while the widget has captured the pointer. Asked after each pointer event the widget consumes.
    ///
    /// The default is [`CursorIcon::Default`].
    fn cursor(&self, pointer: PhysicalPoint, area: &Area) -> CursorIcon {
        CursorIcon::Default
    }
    /// Which of `kinds`, the kinds of data being dragged, the widget accepts if it is dropped on it, for a widget that
    /// takes drops itself, as a text field takes text. A node with a [drop target](Gui::set_drop_target) of its own
    /// accepts what the target accepts instead. While the widget accepts the drag, the theme draws a ring around its
    /// [`focus_rect`](Self::focus_rect), shaped like its focus indicator. The default accepts nothing.
    ///
    /// A widget that takes drops has a way to do the same from the keyboard, as pasting is for a text field (DESIGN.md,
    /// principle 7).
    fn drop_kind(&self, kinds: &[DragKind]) -> Option<DragKind> {
        None
    }
    /// Takes `data`, dropped on the widget at `pointer` (in the same coordinates as `context.area()`), which carries
    /// the kind [`drop_kind`](Self::drop_kind) accepted. The widget queues its events and requests on `context`, as
    /// in [`input`](Self::input). The default does nothing.
    fn accept_drop(&mut self, data: &DragData, pointer: PhysicalPoint, context: &mut InputContext) {}
    /// Whether the widget is in the way of something dragged to `pointer` (in the same coordinates as `area`), which is
    /// inside its border box, and so of the widgets under it. The default is `true`. A widget that lies over others and
    /// takes the pointer in only part of its area, such as a splitter's grip, returns `false` elsewhere.
    fn covers(&self, pointer: PhysicalPoint, area: &Area, theme: &Theme) -> bool {
        true
    }
    /// Whether the widget opens when something dragged is held over it for a moment, to show places to drop it that
    /// aren't shown now, as a tree view's collapsed item expands. The default is `false`.
    fn opens_for_drag(&self) -> bool {
        false
    }
    /// Opens the widget, after something dragged was held over it while [`opens_for_drag`](Self::opens_for_drag). The
    /// widget queues its events and requests on `context`, as in [`input`](Self::input). Like a
    /// [timer](Self::timer), it needs the host's help. The default does nothing.
    fn open_for_drag(&mut self, context: &mut InputContext) {}
}

impl<T: Widget> Upcast for T {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }
}
impl LayoutWidget for Box<dyn Widget> {
    type Context = LayoutContext;
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        Widget::measure(self.as_mut(), available_space, context)
    }
    fn layout(&mut self, area: &Area, context: &mut LayoutContext) {
        Widget::layout(self.as_mut(), area, context)
    }
    fn column_widths(&mut self, width: Limit, context: &mut LayoutContext) -> Vec<i32> {
        Widget::column_widths(self.as_mut(), width, context)
    }
}

/// A thin line that divides the container it is in into sections, drawn in a solid color over its whole content
/// area.
///
/// It runs across its container from border to border: where it reaches the container's edges, it extends over the
/// container's padding, and what is beside it is padded from it as from a border (DESIGN.md, Surfaces and borders). It
/// isn't decoration between controls in a row: commands are grouped in action bars. Create one with
/// [`Separator::builder`].
pub struct Separator(ColorRole);

impl Separator {
    /// A builder for a separator in [`ColorRole::SEPARATOR`], at least [`MetricRole::SEPARATOR_WIDTH`] in each
    /// direction. In a row it is stretched to the row's height by the default cross alignment.
    pub fn builder() -> SeparatorBuilder {
        SeparatorBuilder {
            node: NodeBuilder::new().metric_style(MetricStyle::square(MetricRole::SEPARATOR_WIDTH)),
            color: ColorRole::SEPARATOR,
        }
    }
}

/// Builds a [`Separator`]. Create one with [`Separator::builder`].
#[must_use]
pub struct SeparatorBuilder {
    node: NodeBuilder,
    color: ColorRole,
}

impl SeparatorBuilder {
    /// Draws the separator in the color the theme gives `role`. The default is [`ColorRole::SEPARATOR`].
    pub fn color(mut self, role: ColorRole) -> Self {
        self.color = role;
        self
    }
    /// Creates the separator.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Separator> {
        self.node.build_widget(gui, Separator(self.color))
    }
}
impl Builder for SeparatorBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
impl Widget for Separator {
    fn framing(&self) -> Framing {
        Framing::Line
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let color = context.color(self.0);
        let rect = context.area().content_rect.to_box2d();
        context.renderer().draw_theme_quad(render::Quad {
            rect,
            uv: GuiRenderer::UV_WHITE,
            color,
        });
    }
}

/// A visual from the theme, drawn at its own size in the middle of its node: decoration inside another widget, such as
/// a dropdown's arrow, hidden from assistive technology. Apps show the theme's icons with [`Icon`].
pub(crate) struct ThemeIcon(pub(crate) VisualRole);

impl Widget for ThemeIcon {
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = context.area().content_rect;
        context.draw_visual(self.0, VisualState::default(), rect);
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_hidden();
    }
}
