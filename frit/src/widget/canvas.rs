use std::{rc::Rc, time::Duration};

use euclid::{point2, size2};
use frit_wgpu::{Gpu, TargetSize, Texture, UvRect, wgpu};
use web_time::Instant;

use crate::{render::Quad, *};

/// What a [`Canvas`] shows: something the app draws itself with wgpu, such as a 3D model, a map or a chart.
///
/// It keeps what belongs to the view, such as the camera, so that moving it doesn't go through the app's state. The app
/// changes it with [`change`](WidgetId::<Canvas<C>>::change).
///
/// It is for content, never for controls: buttons and fields drawn in a canvas would have no names, focus or theme.
/// Put widgets beside the canvas instead.
pub trait CanvasContent: 'static {
    /// Draws the content into [`context.view()`](CanvasContext::view), a texture as large as the canvas, by recording
    /// render passes on [`context.encoder()`](CanvasContext::encoder). The texture's format is always
    /// [`Canvas::FORMAT`], whatever the window's.
    ///
    /// Clear the view first: what is in it otherwise isn't defined. Clear it to transparent to draw over what is behind
    /// the canvas. Its alpha is premultiplied, which is what blending over a transparent background with
    /// [`BlendState::ALPHA_BLENDING`](wgpu::BlendState::ALPHA_BLENDING) leaves.
    ///
    /// Create pipelines and buffers at the first call and keep them. The device is the same at every call. A depth
    /// buffer or a multisampled texture is the content's own: create it again when [`context.size()`](CanvasContext::size)
    /// changes.
    ///
    /// Called while the canvas is in view, and only when something changed: after
    /// [`change`](WidgetId::<Canvas<C>>::change), after [`input`](Self::input) that returned `true`, when the size, the
    /// scale or the theme changes, and when [`request_redraw_after`](CanvasContext::request_redraw_after) asked for it.
    fn draw(&mut self, context: &mut CanvasContext);
    /// Handles input, if the canvas is [`interactive`](CanvasBuilder::interactive). Returns whether it did something: the
    /// content is then drawn again, and a turn of the wheel or a key goes no further. A wheel event that wasn't used
    /// scrolls what is around the canvas, and a key can be a command's shortcut.
    ///
    /// To tell the app something, such as which object was clicked, keep an [`EventFn<P, Canvas<Self>>`](EventFn) and
    /// [queue](InputContext::queue) it on `context`.
    ///
    /// Everything the pointer does here needs another way too (DESIGN.md, principle 7): handle keys here, or offer
    /// commands that [`change`](WidgetId::<Canvas<C>>::change) the content, such as one that resets the view.
    ///
    /// The default does nothing and returns `false`.
    #[allow(unused_variables)]
    fn input(&mut self, input: &CanvasInput, context: &mut InputContext) -> bool {
        false
    }
    /// The cursor to show at `pointer`, relative to the canvas, while `held` is the button that holds the pointer (see
    /// [`CanvasInput::held`]), such as [`CursorIcon::Grab`] for something to drag, and [`CursorIcon::Grabbing`] while
    /// it is. Only asked if the canvas is interactive. The default is [`CursorIcon::Default`].
    #[allow(unused_variables)]
    fn cursor(&self, pointer: PhysicalPoint, held: Option<PointerButton>) -> CursorIcon {
        CursorIcon::Default
    }
}

/// What [`CanvasContent::draw`] draws with. Everything is in physical pixels.
pub struct CanvasContext<'a> {
    gpu: Gpu<'a>,
    encoder: &'a mut wgpu::CommandEncoder,
    view: &'a wgpu::TextureView,
    size: TargetSize,
    scale: ScaleFactor,
    theme: Rc<Theme>,
    foreground: Rgba,
    redraw_after: Option<Duration>,
}

impl<'a> CanvasContext<'a> {
    /// The device and queue. The desktop backends' device has the limits of WebGL 2 but for texture and buffer sizes,
    /// so it has no compute shaders or storage buffers.
    pub fn gpu(&self) -> Gpu<'a> {
        self.gpu
    }
    /// The encoder to record the content's render passes on. It is submitted when
    /// [`draw`](CanvasContent::draw) returns.
    pub fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        self.encoder
    }
    /// The texture to draw into, as a color attachment in the format [`Canvas::FORMAT`]. It isn't multisampled; a
    /// multisampled texture of the content's own can be resolved into it.
    pub fn view(&self) -> &'a wgpu::TextureView {
        self.view
    }
    /// The size of the texture. Neither side is 0.
    pub fn size(&self) -> TargetSize {
        self.size
    }
    /// How many physical pixels a logical one is, for the width of lines and the like.
    pub fn scale(&self) -> ScaleFactor {
        self.scale
    }
    /// The color the theme gives `role`, for what should match the interface, such as a chart's axes.
    ///
    /// # Panics
    ///
    /// Panics if `role` is neither built in nor one of the app's roles ([`Gui::set_roles`]), nor falls back to one.
    pub fn color(&self, role: ColorRole) -> Rgba {
        crate::theme::role_color(&self.theme, role)
    }
    /// The color of text and icons where the canvas is.
    pub fn foreground(&self) -> Rgba {
        self.foreground
    }
    /// Asks to be drawn again after `delay`, for something that moves by itself: zero for the next frame. Ask each time
    /// it is drawn, for as long as it moves, and work out where it is from the time, since it may be drawn earlier or
    /// later. Nothing is drawn while the canvas is out of view.
    pub fn request_redraw_after(&mut self, delay: Duration) {
        self.redraw_after = Some(delay);
    }
}

/// An input event as [`CanvasContent::input`] sees it. Positions are in physical pixels.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CanvasInput {
    /// What happened.
    pub event: CanvasEvent,
    /// Where the pointer is, from the top left corner of the canvas. It can be outside while a button is held.
    pub pointer: PhysicalPoint,
    /// How far the pointer moved, for [`CanvasEvent::PointerMove`]; zero for other events. While a button is held it
    /// stays zero until the pointer has moved [far enough](Gui::drag_distance) for a drag, and then makes up for it, so
    /// that a click doesn't nudge what a drag moves.
    pub moved: PhysicalVector,
    /// The button that was pressed on the canvas and holds the pointer, so that the canvas follows it outside too: the
    /// primary or the middle one, until it is released. A press of another button meanwhile doesn't change it. The
    /// secondary button opens the context menu ([`Gui::set_context_menu`]), so it never holds the pointer.
    pub held: Option<PointerButton>,
    /// The modifier keys held.
    pub modifiers: Modifiers,
    /// The size of the canvas, as the content is drawn.
    pub size: PhysicalSize,
}

/// What happened in a [`CanvasInput`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CanvasEvent {
    /// The pointer moved over the canvas, or anywhere while a button is [held](CanvasInput::held).
    PointerMove,
    /// The pointer isn't over the canvas any more: stop showing what it was over.
    PointerLeave,
    /// A button went down over the canvas.
    PointerDown {
        /// The button.
        button: PointerButton,
        /// 1 for a single click, 2 for the second press of a double click, and so on.
        clicks: u32,
    },
    /// A button went up. [`CanvasInput::held`] is still the button if it held the pointer.
    PointerUp {
        /// The button.
        button: PointerButton,
        /// Whether it was a click: the button held the pointer, which didn't move far enough for a drag.
        click: bool,
    },
    /// The wheel was turned over the canvas, or a touchpad scrolled.
    Wheel(WheelDelta),
    /// A key went down, repeated or went up while the canvas had the focus.
    Key(KeyInput),
}

/// A place for content that the app draws itself with wgpu (a [`CanvasContent`]), such as a 3D model, a map or a chart.
///
/// The content is drawn into a texture of its own, and only when it changed, so a canvas that stays still costs no more
/// than a picture. It has no size of its own: let it [`grow`](Builder::grow), or give it a
/// [`min_size`](Builder::min_size).
///
/// By default a canvas is something to look at, like a [`Picture`]. One the user can move around in or click is
/// [`interactive`](CanvasBuilder::interactive): it is focusable, and has a frame, which merges with the borders it
/// reaches as a [`ScrollArea`]'s does.
///
/// ```no_run
/// use frit::{render::wgpu, *};
///
/// /// Fills the canvas with a color.
/// struct Fill(wgpu::Color);
///
/// impl CanvasContent for Fill {
///     fn draw(&mut self, context: &mut CanvasContext) {
///         let view = context.view();
///         context
///             .encoder()
///             .begin_render_pass(&wgpu::RenderPassDescriptor {
///                 color_attachments: &[Some(wgpu::RenderPassColorAttachment {
///                     view,
///                     depth_slice: None,
///                     resolve_target: None,
///                     ops: wgpu::Operations {
///                         load: wgpu::LoadOp::Clear(self.0),
///                         store: wgpu::StoreOp::Store,
///                     },
///                 })],
///                 ..Default::default()
///             });
///     }
/// }
///
/// # fn example(gui: &mut Gui) {
/// let canvas = Canvas::builder("Status color", Fill(wgpu::Color::RED))
///     .min_size(Size::new(8, 8))
///     .build(gui);
/// canvas.change(gui, |fill| fill.0 = wgpu::Color::GREEN);
/// # }
/// ```
///
/// The `canvas` example of `frit-winit` shows a 3D model with a depth buffer and multisampling, a camera, and faces to
/// click.
pub struct Canvas<C> {
    content: C,
    interactive: bool,
    /// Whether the content has to be drawn again.
    changed: bool,
    drawn: Option<Drawn>,
    /// When the content asked to be drawn again.
    redraw_at: Option<Instant>,
    /// Whether the pointer was over the canvas at the last event.
    hovered: bool,
    /// The button that holds the pointer.
    held: Option<PointerButton>,
    /// Whether the pointer moved far enough since the press for a drag.
    dragged: bool,
    /// Where the pointer was, up to which movement was reported.
    pointer: PhysicalPoint,
    /// The modifiers held at the last event, for the wheel, whose event has none.
    modifiers: Modifiers,
}

/// The texture the content was drawn into.
struct Drawn {
    texture: Texture,
    view: wgpu::TextureView,
    size: TargetSize,
    /// The scale and foreground it was drawn with.
    scale: ScaleFactor,
    foreground: Rgba,
    /// The format of the window's target, whose resources the texture is for.
    target_format: wgpu::TextureFormat,
}

impl Canvas<()> {
    /// The format of the texture that every canvas's content is drawn into: colors written by a shader are linear, and
    /// alpha is premultiplied.
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
}

impl<C: CanvasContent> Canvas<C> {
    /// A builder for a canvas that shows `content`. `name` is what assistive technology reads instead of it: what it
    /// shows, as far as it matters to the user. Change it with [`Gui::set_name`] when the content becomes something
    /// else.
    pub fn builder(name: &str, content: C) -> CanvasBuilder<C> {
        CanvasBuilder {
            node: NodeBuilder::new().name(name),
            canvas: Canvas {
                content,
                interactive: false,
                changed: true,
                drawn: None,
                redraw_at: None,
                hovered: false,
                held: None,
                dragged: false,
                pointer: PhysicalPoint::origin(),
                modifiers: Modifiers::NONE,
            },
        }
    }
    /// Passes `event` to the content. Returns whether it used it.
    fn send(&mut self, event: CanvasEvent, moved: PhysicalVector, context: &mut InputContext) -> bool {
        let area = context.area().content_rect;
        let input = CanvasInput {
            event,
            pointer: self.pointer,
            moved,
            held: self.held,
            modifiers: self.modifiers,
            size: area.size,
        };
        let used = self.content.input(&input, context);
        if used {
            self.changed = true;
            context.request_redraw();
        }
        used
    }
    /// Handles a pointer event.
    fn pointer_input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        let rect = context.area().content_rect;
        if !input.captured {
            // The capture can end without a release, such as when a dialog opens.
            self.held = None;
        }
        let over = input.pointer_over(rect);
        if !over && !input.captured {
            if std::mem::take(&mut self.hovered) {
                self.send(CanvasEvent::PointerLeave, PhysicalVector::zero(), context);
            }
            // The frame is part of the canvas, so that clicks don't fall through it.
            return if input.pointer_over(context.area().border_rect()) {
                InputAction::Block
            } else {
                InputAction::Pass
            };
        }
        let pointer = input.pointer - rect.origin.to_vector();
        let first = !std::mem::replace(&mut self.hovered, true);
        let mut moved = PhysicalVector::zero();
        if self.held.is_none() || self.dragged || self.is_drag(pointer, context) {
            self.dragged = self.held.is_some();
            // It didn't move here from where it left the canvas.
            if !first {
                moved = pointer - self.pointer;
            }
            self.pointer = pointer;
        }
        match &input.event {
            InputKind::PointerMove => {
                self.send(CanvasEvent::PointerMove, moved, context);
            }
            InputKind::PointerDown { button, clicks } => {
                if self.held.is_none() && matches!(button, PointerButton::Primary | PointerButton::Middle) {
                    self.held = Some(*button);
                    self.dragged = false;
                    context.capture_pointer();
                }
                let event = CanvasEvent::PointerDown {
                    button: *button,
                    clicks: *clicks,
                };
                self.send(event, PhysicalVector::zero(), context);
            }
            InputKind::PointerUp { button } => {
                let ends = self.held == Some(*button);
                let event = CanvasEvent::PointerUp {
                    button: *button,
                    click: ends && !self.dragged,
                };
                self.send(event, PhysicalVector::zero(), context);
                if ends {
                    self.held = None;
                }
            }
            // The wheel comes to `wheel`, so that what isn't used scrolls something else.
            _ => {}
        }
        InputAction::Block
    }
    /// Whether the pointer, now at `pointer`, was dragged from where the button was pressed.
    fn is_drag(&self, pointer: PhysicalPoint, context: &InputContext) -> bool {
        (pointer - self.pointer).to_f32().length() >= context.drag_distance()
    }
}

impl<C: CanvasContent> Widget for Canvas<C> {
    fn framing(&self) -> Framing {
        if self.interactive {
            Framing::Region
        } else {
            Framing::Content
        }
    }
    fn focusable(&self) -> bool {
        self.interactive
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn focus_rect(&self, area: &Area, _theme: &Theme) -> PhysicalRect {
        area.content_rect
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        if !self.interactive {
            return InputAction::Pass;
        }
        self.modifiers = input.modifiers;
        if input.event.is_pointer() {
            return self.pointer_input(input, context);
        }
        if input.focused
            && let Some(key) = input.event.key()
            && self.send(CanvasEvent::Key(*key), PhysicalVector::zero(), context)
        {
            return InputAction::Block;
        }
        InputAction::Pass
    }
    fn wheel(&mut self, delta: WheelDelta, context: &mut InputContext) -> bool {
        self.interactive && self.send(CanvasEvent::Wheel(delta), PhysicalVector::zero(), context)
    }
    fn cursor(&self, pointer: PhysicalPoint, area: &Area) -> CursorIcon {
        let pointer = pointer - area.content_rect.origin.to_vector();
        self.content.cursor(pointer, self.held)
    }
    fn theme_changed(&mut self, _theme: &Theme) {
        self.changed = true;
    }
    fn timer(&mut self, context: &mut InputContext) {
        context.request_redraw();
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = context.area().content_rect;
        if rect.is_empty() || !context.renderer().shows(rect) {
            return;
        }
        let (scale, foreground) = (context.scale(), context.foreground());
        let renderer = context.renderer();
        let (gpu, target_format) = (renderer.gpu(), renderer.target_format());
        let max = gpu.device.limits().max_texture_dimension_2d;
        let size = TargetSize::new(rect.width() as u32, rect.height() as u32).min(size2(max, max));
        if (self.drawn.as_ref()).is_none_or(|drawn| drawn.size != size || drawn.target_format != target_format) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("frit canvas"),
                size: wgpu::Extent3d {
                    width: size.width,
                    height: size.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: Canvas::FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.drawn = Some(Drawn {
                view: texture.create_view(&Default::default()),
                texture: renderer.wrap_texture(texture),
                size,
                scale,
                foreground,
                target_format,
            });
            self.changed = true;
        }
        let Some(drawn) = &mut self.drawn else {
            return;
        };
        if (drawn.scale, drawn.foreground) != (scale, foreground) {
            (drawn.scale, drawn.foreground) = (scale, foreground);
            self.changed = true;
        }
        let now = Instant::now();
        if self.changed || self.redraw_at.is_some_and(|at| at <= now) {
            let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frit canvas"),
            });
            let mut canvas = CanvasContext {
                gpu,
                encoder: &mut encoder,
                view: &drawn.view,
                size,
                scale,
                theme: renderer.theme().clone(),
                foreground,
                redraw_after: None,
            };
            self.content.draw(&mut canvas);
            self.redraw_at = canvas.redraw_after.map(|delay| now + delay);
            self.changed = false;
            gpu.queue.submit([encoder.finish()]);
        }
        let quad = Quad {
            rect: rect.to_box2d(),
            uv: UvRect::new(point2(0.0, 0.0), point2(1.0, 1.0)),
            color: Rgba::WHITE,
        };
        renderer.draw_premultiplied_quad(&drawn.texture, quad);
        // Asked for at every draw, since the request is dropped while the canvas is out of view.
        if let Some(at) = self.redraw_at {
            context.request_timer(at.saturating_duration_since(now));
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(if self.interactive {
            accessibility::accesskit::Role::Canvas
        } else {
            accessibility::accesskit::Role::Image
        });
    }
}

impl<C: CanvasContent> WidgetId<Canvas<C>> {
    /// The content; `None` if the canvas has been deleted.
    pub fn content<'a>(&self, gui: &'a Gui) -> Option<&'a C> {
        gui.get_widget(*self).map(|canvas| &canvas.content)
    }
    /// Changes the content with `change`, and has it drawn again. Returns what `change` returns, or `None` without
    /// calling it if the canvas has been deleted.
    ///
    /// To show the app's state, call this in [`Gui::follow_changes`], which runs only when what it depends on changed:
    ///
    /// ```no_run
    /// # use frit::*;
    /// # struct Chart { values: Vec<f32> }
    /// # impl CanvasContent for Chart { fn draw(&mut self, _: &mut CanvasContext) {} }
    /// # struct App { values: Vec<f32> }
    /// # fn example(gui: &mut Gui, chart: WidgetId<Canvas<Chart>>) {
    /// gui.follow_changes(
    ///     chart,
    ///     |_, app: &App| app.values.clone(),
    ///     move |gui, _, values| {
    ///         chart.change(gui, |chart| chart.values = values.clone());
    ///     },
    /// );
    /// # }
    /// ```
    pub fn change<R>(&self, gui: &mut Gui, change: impl FnOnce(&mut C) -> R) -> Option<R> {
        let canvas = gui.get_widget_mut(*self)?;
        canvas.changed = true;
        Some(change(&mut canvas.content))
    }
}

/// Builds a [`Canvas`]. Create one with [`Canvas::builder`].
#[must_use]
pub struct CanvasBuilder<C> {
    node: NodeBuilder,
    canvas: Canvas<C>,
}

impl<C: CanvasContent> CanvasBuilder<C> {
    /// Gives the content input ([`CanvasContent::input`]), for one that the user can move around in or click. The
    /// canvas is then focusable, with a [`SurfaceRole::PANEL`] frame.
    pub fn interactive(mut self) -> Self {
        self.canvas.interactive = true;
        self.node = self.node.surface(SurfaceRole::PANEL);
        self
    }
    /// Creates the canvas.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Canvas<C>> {
        self.node.build_widget(gui, self.canvas)
    }
}
impl<C> Builder for CanvasBuilder<C> {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
