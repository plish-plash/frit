use std::time::Duration;

use euclid::{point2, size2, vec2};
use frit_theme::{Bitmap, BitmapRect, BitmapSize};
use frit_wgpu::{Texture, UvRect, wgpu};
use web_time::Instant;

use crate::{
    render::{Enlarged, Quad},
    *,
};

/// How large an [`ImageView`] shows its image.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ImageZoom {
    /// As large as shows all of it, and again when the size of the view changes. A bitmap is never enlarged for this.
    #[default]
    Fit,
    /// This many times its size, so 1 is 100%: a pixel of a bitmap is then a physical pixel, so that it is exact on any
    /// screen, and an SVG has the size it declares, in logical pixels.
    Scale(f32),
}

/// Shows an image to look at closely: it fits it in its space, zooms in at the pointer and moves it around.
///
/// It is for a window or pane about the image, as in an image viewer. An image among other content is a [`Picture`].
/// It is a region with a [`SurfaceRole::PANEL`] frame, which merges with the borders it reaches, as a [`ScrollArea`]'s
/// does. It has no size of its own: let it [`grow`](Builder::grow), or give it a [`min_size`](Builder::min_size).
///
/// - The mouse wheel zooms at the pointer. A touchpad moves the image, and zooms with Ctrl held.
/// - Dragging with the primary or the middle button moves the image, which stays centered along a side that fits, and
///   otherwise stops at its edges.
/// - A double click switches between the fitted image and 100%.
/// - The arrow keys move the image, and Plus and Minus zoom. While all of the image shows, the arrow keys aren't used,
///   so an app can have them go to the previous and next image.
///
/// Zoom commands belong to the app, which decides where they are shown. They call [`zoom_in`](WidgetId::zoom_in),
/// [`zoom_out`](WidgetId::zoom_out) and [`set_zoom`](WidgetId::set_zoom).
///
/// From twice its size on, a bitmap's pixels are drawn as sharp squares. An SVG is rendered again at each zoom, once it
/// is still for a moment, so it is always sharp. Behind an image with transparent parts there is a checkerboard
/// ([`ColorRole::IMAGE_BACKGROUND`]).
///
/// A bitmap is uploaded to the GPU in full detail, with four bytes for each pixel and a third more for smaller copies.
/// That is no trouble for photos, but an app that opens any file can compare [`Image::size`] to a limit first, and show
/// a [reduced](Bitmap::reduced) copy of a gigantic one. Decode large files on another thread.
///
/// ```no_run
/// # use frit::*;
/// # struct App { zoom: f32 }
/// # fn example(gui: &mut Gui, photo: Bitmap) {
/// let view = ImageView::builder("The view from the summit", photo)
///     .grow()
///     .build(gui, |mut context, zoom| context.app::<App>().zoom = zoom);
/// let zoom_in = Command::builder("Zoom In")
///     .icon_only(IconRole::ZOOM_IN)
///     .shortcut(Shortcut::new(Modifiers::COMMAND, Key::Equal))
///     .build(gui, move |mut context| view.zoom_in(context.gui()));
/// # }
/// ```
pub struct ImageView {
    image: Image,
    /// Whether nothing shows behind the image.
    opaque: bool,
    zoom: ImageZoom,
    /// The point of the image in the middle of the view, from 0 to 1 along each side.
    center: Point,
    /// The size of the view and the scale factor, as of the last layout.
    view: PhysicalSize,
    scale: ScaleFactor,
    pointer: PointerHold,
    /// The modifiers held at the last event, for the wheel, whose event has none.
    modifiers: Modifiers,
    svg: Option<SvgDrawing>,
    on_zoomed: EventFn<f32, ImageView>,
    /// The zoom last given to `on_zoomed`.
    reported: Option<f32>,
}

/// A point in the view, in physical pixels, or in the image, from 0 to 1 along each side.
type Point = euclid::default::Point2D<f64>;
/// A zoom and the point of the image in the middle of the view.
type Zoomed = (ImageZoom, Point);

impl ImageView {
    /// The largest zoom, unless fitting an SVG takes more.
    const MAX_ZOOM: f64 = 32.0;
    /// How much a notch of the wheel, a key or a command zooms.
    const STEP: f64 = 1.25;
    /// How far a touchpad scrolls for as much zoom as a notch of the wheel, in physical pixels.
    const PIXELS_PER_STEP: f64 = 50.0;
    /// From this zoom on, the pixels of a bitmap are sharp.
    const SHARP_ZOOM: f64 = 2.0;

    /// A builder for a view of `image`. `name` is what assistive technology reads instead of it: what it shows, or the
    /// name of its file. Change it with [`Gui::set_name`] when the image changes.
    pub fn builder(name: &str, image: impl Into<Image>) -> ImageViewBuilder {
        ImageViewBuilder {
            node: NodeBuilder::new().name(name).surface(SurfaceRole::PANEL),
            image: image.into(),
        }
    }
    /// The size of the image at 100%, in physical pixels.
    fn full_size(&self) -> euclid::default::Size2D<f64> {
        let size = self.image.size().to_f64().to_untyped();
        match self.image.svg() {
            Some(_) => size * self.scale.get() as f64,
            None => size,
        }
    }
    /// Whether there is nothing to show, or nowhere to show it.
    fn is_empty(&self) -> bool {
        self.full_size().is_empty() || self.view.is_empty()
    }
    /// The zoom that fits the image in the view.
    fn fitting_zoom(&self) -> f64 {
        if self.is_empty() {
            return 1.0;
        }
        let (full, view) = (self.full_size(), self.view.to_f64());
        let zoom = (view.width / full.width).min(view.height / full.height);
        if self.image.svg().is_some() {
            zoom
        } else {
            zoom.min(1.0)
        }
    }
    fn is_fitting(&self, zoom: f64) -> bool {
        (zoom / self.fitting_zoom() - 1.0).abs() < 1e-4
    }
    /// The zoom that is shown.
    fn shown_zoom(&self) -> f64 {
        match self.zoom {
            ImageZoom::Fit => self.fitting_zoom(),
            ImageZoom::Scale(zoom) => self.limit(zoom as f64),
        }
    }
    /// `zoom`, within what is allowed: no smaller than both 100% and the whole image.
    fn limit(&self, zoom: f64) -> f64 {
        let fitting = self.fitting_zoom();
        zoom.max(fitting.min(1.0)).min(Self::MAX_ZOOM.max(fitting))
    }
    /// The size of the whole image at `zoom`, in physical pixels.
    fn size_at(&self, zoom: f64) -> PhysicalSize {
        let size = (self.full_size() * zoom).round();
        PhysicalSize::new(size.width.max(1.0) as i32, size.height.max(1.0) as i32)
    }
    /// Where the whole image is, from the top left corner of the view.
    pub(crate) fn image_rect(&self) -> PhysicalRect {
        let size = self.size_at(self.shown_zoom());
        let place = |size: i32, view: i32, center: f64| {
            if size <= view {
                (view - size) / 2
            } else {
                let start = (view as f64 / 2.0 - center * size as f64).round() as i32;
                start.clamp(view - size, 0)
            }
        };
        let origin = point2(
            place(size.width, self.view.width, self.center.x),
            place(size.height, self.view.height, self.center.y),
        );
        PhysicalRect::new(origin, size)
    }
    /// Whether part of the image is out of view, so that it can be moved.
    fn can_move(&self) -> bool {
        let size = self.image_rect().size;
        !self.is_empty() && (size.width > self.view.width || size.height > self.view.height)
    }
    /// The center that puts the point of the image at `at`, from 0 to 1 along each side, at `pointer` in the view, as
    /// far as the edges of the image allow at `zoom`.
    fn center_with(&self, zoom: f64, at: Point, pointer: Point) -> Point {
        let size = self.size_at(zoom).to_f64();
        let center = |at: f64, pointer: f64, size: f64, view: f64| {
            // Half of the view, as a part of the image.
            let half = view / 2.0 / size;
            if half >= 0.5 {
                0.5
            } else {
                (at + half - pointer / size).clamp(half, 1.0 - half)
            }
        };
        let view = self.view.to_f64();
        point2(
            center(at.x, pointer.x, size.width, view.width),
            center(at.y, pointer.y, size.height, view.height),
        )
    }
    /// The point of the image at `pointer` in the view, from 0 to 1 along each side.
    fn point_at(&self, pointer: Point) -> Point {
        let rect = self.image_rect().to_f64();
        point2(
            (pointer.x - rect.origin.x) / rect.size.width,
            (pointer.y - rect.origin.y) / rect.size.height,
        )
    }
    /// Moves the image in the view.
    fn move_by(&mut self, by: PhysicalVector) {
        if !self.is_empty() {
            let at = self.point_at(point2(0.0, 0.0));
            self.center = self.center_with(self.shown_zoom(), at, point2(by.x as f64, by.y as f64));
        }
    }
    /// The middle of the view, for zooming without a pointer.
    fn middle(&self) -> Point {
        (self.view.to_f64() / 2.0).to_vector().to_point().to_untyped()
    }
    /// Where the pointer is in the view.
    fn pointer_at(&self) -> Point {
        self.pointer.pointer().to_f64().to_untyped()
    }
    /// The zoom and center after setting the zoom to `zoom`, with what is at `pointer` in the view kept there.
    fn zoomed_to(&self, zoom: ImageZoom, pointer: Point) -> Zoomed {
        if self.is_empty() {
            return (zoom, self.center);
        }
        let limited = match zoom {
            ImageZoom::Fit => self.fitting_zoom(),
            ImageZoom::Scale(zoom) => self.limit(zoom as f64),
        };
        let center = self.center_with(limited, self.point_at(pointer), pointer);
        // Zoomed out as far as it goes, it is fitted again, and stays so when the view changes.
        let zoom = if self.is_fitting(limited) {
            ImageZoom::Fit
        } else {
            ImageZoom::Scale(limited as f32)
        };
        (zoom, center)
    }
    /// The same after zooming in by `steps`, or out if it is negative, stopping at 100% on the way.
    fn zoomed_by(&self, steps: f64, pointer: Point) -> Zoomed {
        let from = self.shown_zoom();
        let mut to = from * Self::STEP.powf(steps);
        let passes = (from < 0.999 && to > 1.0) || (from > 1.001 && to < 1.0);
        if passes || (to - 1.0).abs() < 0.001 {
            to = 1.0;
        }
        self.zoomed_to(ImageZoom::Scale(to as f32), pointer)
    }
    /// Shows `zoomed`, after input.
    fn show(&mut self, zoomed: Zoomed, context: &mut InputContext) {
        if (self.zoom, self.center) != zoomed {
            (self.zoom, self.center) = zoomed;
            self.changed(context);
        }
    }
    /// The zoom to give to `on_zoomed`, if it has changed since it was last given one.
    fn unreported_zoom(&self) -> Option<f32> {
        let zoom = self.shown_zoom() as f32;
        (!self.is_empty() && self.reported != Some(zoom)).then_some(zoom)
    }
    fn report_zoom(&mut self, context: &mut InputContext) {
        if let Some(zoom) = self.unreported_zoom() {
            self.reported = Some(zoom);
            context.queue(&self.on_zoomed, zoom);
        }
    }
    /// Asks for what is needed after input that changed the zoom or moved the image.
    fn changed(&mut self, context: &mut InputContext) {
        self.report_zoom(context);
        context.request_redraw();
    }
}

impl Widget for ImageView {
    fn framing(&self) -> Framing {
        Framing::Region
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_role(&self) -> VisualRole {
        VisualRole::FOCUS_SQUARE
    }
    fn focus_rect(&self, area: &Area, _theme: &Theme) -> PhysicalRect {
        area.content_rect
    }
    fn layout(&mut self, area: &Area, context: &mut LayoutContext) {
        self.view = area.content_rect.size;
        self.scale = context.scale();
    }
    fn input(&mut self, input: &GuiInput, context: &mut InputContext) -> InputAction {
        self.modifiers = input.modifiers;
        if input.event.is_pointer() {
            match self.pointer.update(input, context) {
                PointerAction::Moved(moved) if self.pointer.held().is_some() && self.can_move() => {
                    self.move_by(moved);
                    self.changed(context);
                }
                PointerAction::Down {
                    button: PointerButton::Primary,
                    clicks: 2,
                } => {
                    let zoom = match self.zoom {
                        ImageZoom::Fit => ImageZoom::Scale(1.0),
                        ImageZoom::Scale(_) => ImageZoom::Fit,
                    };
                    self.show(self.zoomed_to(zoom, self.pointer_at()), context);
                }
                _ => {}
            }
            return PointerHold::blocks(input, context.area());
        }
        let Some(key) = input.event.key().filter(|key| input.focused && key.pressed) else {
            return InputAction::Pass;
        };
        let plain = key.modifiers == Modifiers::NONE;
        let step = |x: f32, y: f32| {
            let line = ScrollArea::LINE_HEIGHT * self.scale.get();
            vec2((x * line).round() as i32, (y * line).round() as i32)
        };
        let moved = match key.key {
            // Plus is Shift and Equal on many keyboards.
            Key::Equal if plain || key.modifiers == Modifiers::SHIFT => {
                self.show(self.zoomed_by(1.0, self.middle()), context);
                return InputAction::Block;
            }
            Key::Minus if plain => {
                self.show(self.zoomed_by(-1.0, self.middle()), context);
                return InputAction::Block;
            }
            // Toward what the arrow points at.
            Key::ArrowLeft => step(1.0, 0.0),
            Key::ArrowRight => step(-1.0, 0.0),
            Key::ArrowUp => step(0.0, 1.0),
            Key::ArrowDown => step(0.0, -1.0),
            _ => return InputAction::Pass,
        };
        if !plain || !self.can_move() {
            return InputAction::Pass;
        }
        self.move_by(moved);
        self.changed(context);
        InputAction::Block
    }
    fn wheel(&mut self, delta: WheelDelta, context: &mut InputContext) -> bool {
        let steps = match delta {
            WheelDelta::Lines(lines) => lines.y as f64,
            WheelDelta::Pixels(pixels) if self.modifiers.ctrl || self.modifiers.logo => {
                pixels.y as f64 / Self::PIXELS_PER_STEP
            }
            WheelDelta::Pixels(pixels) => {
                if self.can_move() {
                    self.move_by(pixels.round().to_i32());
                    self.changed(context);
                    return true;
                }
                return false;
            }
        };
        if steps == 0.0 || self.is_empty() {
            return false;
        }
        self.show(self.zoomed_by(steps, self.pointer_at()), context);
        true
    }
    fn cursor(&self, _pointer: PhysicalPoint, _area: &Area) -> CursorIcon {
        match self.pointer.held() {
            _ if !self.can_move() => CursorIcon::Default,
            Some(_) => CursorIcon::Grabbing,
            None => CursorIcon::Grab,
        }
    }
    fn timer(&mut self, context: &mut InputContext) {
        // For an SVG to be rendered at the size it now has.
        self.changed(context);
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let view = context.area().content_rect;
        if self.is_empty() {
            return;
        }
        let rect = self.image_rect().translate(view.origin.to_vector());
        let Some(visible) = rect.intersection(&view) else {
            return;
        };
        let renderer = context.renderer();
        renderer.push_scroll_area(view, PhysicalVector::zero());
        if !self.opaque {
            renderer.draw_checkerboard(visible);
        }
        let mut wake = None;
        if self.image.svg().is_some() {
            let fitted = self.size_at(self.fitting_zoom());
            let format = renderer.target_format();
            let drawing = (self.svg.take())
                .filter(|drawing| drawing.format == format)
                .unwrap_or_else(|| SvgDrawing::new(format));
            wake = self.svg.insert(drawing).draw(renderer, &self.image, rect, view, fitted);
        } else {
            let enlarged = if self.shown_zoom() >= Self::SHARP_ZOOM {
                Enlarged::Sharp
            } else {
                Enlarged::Smooth
            };
            renderer.draw_zoomed_image(&self.image, rect, enlarged);
        }
        renderer.pop_scroll_area();
        // A new size of the view changes the zoom of a fitted image without input. The handler can't be called while
        // drawing.
        if self.unreported_zoom().is_some() {
            wake = Some(Duration::ZERO);
        }
        if let Some(delay) = wake {
            context.request_timer(delay);
        }
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_role(accessibility::accesskit::Role::Image);
        node.set_value(format!("{}%", (self.shown_zoom() * 100.0).round()));
    }
}

/// What an SVG is drawn from: all of it, rendered at the size that fits the view, and the part in view, rendered at the
/// size it has now. Rendering takes a while, so while the image is moved or zoomed, these are stretched.
struct SvgDrawing {
    /// The format of the window's target, whose resources the textures are for.
    format: wgpu::TextureFormat,
    whole: Option<(Texture, PhysicalSize)>,
    part: Option<SvgPart>,
    /// Where the image and the view were at the last draw, and when that changed.
    drawn: Option<(PhysicalRect, PhysicalRect)>,
    changed: Option<Instant>,
}

struct SvgPart {
    texture: Texture,
    /// The size of the whole image it is part of, and where it is in it.
    size: PhysicalSize,
    rect: PhysicalRect,
}

impl SvgDrawing {
    /// How long the image stays still before it is rendered again.
    const SETTLE: Duration = Duration::from_millis(150);

    fn new(format: wgpu::TextureFormat) -> Self {
        SvgDrawing {
            format,
            whole: None,
            part: None,
            drawn: None,
            changed: None,
        }
    }
    /// Draws `image` over `rect`, seen through `view`. `fitted` is its size when all of it is in view. Returns when to
    /// draw it again, if it was stretched.
    fn draw(
        &mut self,
        renderer: &mut render::GuiRenderer,
        image: &Image,
        rect: PhysicalRect,
        view: PhysicalRect,
        fitted: PhysicalSize,
    ) -> Option<Duration> {
        let (svg, visible) = (image.svg()?, rect.intersection(&view)?);
        let now = Instant::now();
        if self.drawn.is_some_and(|drawn| drawn != (rect, view)) {
            self.changed = Some(now);
        }
        self.drawn = Some((rect, view));
        let wait = (self.changed)
            .map(|changed| Self::SETTLE.saturating_sub(now - changed))
            .filter(|wait| !wait.is_zero());

        let stale = (self.whole.as_ref()).is_none_or(|(_, size)| *size != fitted && wait.is_none());
        if stale && let Some(bitmap) = svg.render(fitted.width as u32, fitted.height as u32) {
            self.whole = Some((renderer.upload_bitmap(&bitmap), fitted));
        }
        let (whole, whole_size) = self.whole.as_ref()?;
        if *whole_size == rect.size {
            self.part = None;
            Self::draw_texture(renderer, whole, rect);
            return None;
        }

        let needed = visible.translate(-rect.origin.to_vector());
        let exact = |part: &SvgPart| part.size == rect.size && part.rect.contains_rect(&needed);
        let mut is_exact = self.part.as_ref().is_some_and(exact);
        if !is_exact
            && wait.is_none()
            && let Some(bitmap) = Self::render(svg, rect.size, needed)
        {
            self.part = Some(SvgPart {
                texture: renderer.upload_bitmap(&bitmap),
                size: rect.size,
                rect: needed,
            });
            is_exact = true;
        }
        // The part, and the whole image where the part doesn't reach.
        let Some(part) = &self.part else {
            Self::draw_texture(renderer, whole, rect);
            return wait;
        };
        let scale = (
            rect.width() as f64 / part.size.width as f64,
            rect.height() as f64 / part.size.height as f64,
        );
        let part_rect = (part.rect.to_f64().to_box2d())
            .scale(scale.0, scale.1)
            .round()
            .to_i32()
            .to_rect()
            .translate(rect.origin.to_vector());
        for clip in around(visible, part_rect) {
            renderer.push_scroll_area(clip, PhysicalVector::zero());
            Self::draw_texture(renderer, whole, rect);
            renderer.pop_scroll_area();
        }
        if !part_rect.is_empty() {
            Self::draw_texture(renderer, &part.texture, part_rect);
        }
        wait.filter(|_| !is_exact)
    }
    fn render(svg: &Svg, size: PhysicalSize, part: PhysicalRect) -> Option<Bitmap> {
        let size = BitmapSize::new(size.width as u32, size.height as u32);
        let part: BitmapRect = part.to_box2d().to_u32().cast_unit();
        svg.render_part(size, part)
    }
    fn draw_texture(renderer: &mut render::GuiRenderer, texture: &Texture, rect: PhysicalRect) {
        let quad = Quad {
            rect: rect.to_box2d(),
            uv: UvRect::new(point2(0.0, 0.0), point2(1.0, 1.0)),
            color: Rgba::WHITE,
        };
        renderer.draw_quad(texture, quad);
    }
}

/// How many times the resolution of an image of size `from` one of size `to` has, if it can be the same image: it has
/// the same proportions, as far as whole pixels allow. `None` if not, or if the sizes are so close that the image has
/// more likely grown a little, which shouldn't take it off a zoom of 100%.
fn resolution_change(from: euclid::default::Size2D<f64>, to: euclid::default::Size2D<f64>) -> Option<f64> {
    if from.is_empty() || to.is_empty() {
        return None;
    }
    // The longer side says it more exactly.
    let ((from_long, from_short), (to_long, to_short)) = if from.width >= from.height {
        ((from.width, from.height), (to.width, to.height))
    } else {
        ((from.height, from.width), (to.height, to.width))
    };
    let change = to_long / from_long;
    // Each side of both images may be rounded by half a pixel.
    let rounding = (1.0 + change) * 0.5 * (1.0 + from_short / from_long);
    let same_proportions = (to_short - from_short * change).abs() <= rounding;
    (same_proportions && (change - 1.0).abs() > 0.05).then_some(change)
}

/// `rect` without `hole`, as up to four rectangles.
fn around(rect: PhysicalRect, hole: PhysicalRect) -> Vec<PhysicalRect> {
    let Some(hole) = rect.intersection(&hole) else {
        return vec![rect];
    };
    let between = |left: i32, top: i32, right: i32, bottom: i32| {
        PhysicalRect::new(point2(left, top), size2(right - left, bottom - top))
    };
    [
        between(rect.min_x(), rect.min_y(), rect.max_x(), hole.min_y()),
        between(rect.min_x(), hole.max_y(), rect.max_x(), rect.max_y()),
        between(rect.min_x(), hole.min_y(), hole.min_x(), hole.max_y()),
        between(hole.max_x(), hole.min_y(), rect.max_x(), hole.max_y()),
    ]
    .into_iter()
    .filter(|rect| !rect.is_empty())
    .collect()
}

impl WidgetId<ImageView> {
    /// Shows another image, fitted. For a new version of the same one, use [`update_image`](Self::update_image). Does
    /// nothing if the view shows it already or has been deleted.
    pub fn set_image(&self, gui: &mut Gui, image: impl Into<Image>) {
        self.replace_image(gui, image.into(), |view, _| {
            view.zoom = ImageZoom::Fit;
            view.center = point2(0.5, 0.5);
        });
    }
    /// Shows a new version of the image, such as when its file has changed, with the same part of it in view. Does
    /// nothing if the view shows it already or has been deleted.
    ///
    /// A fitted image stays fitted. Otherwise, one of another size but the same proportions is taken for the same image
    /// at another resolution, so it is shown as large as before, at another zoom. One of other proportions, or of
    /// nearly the same size, keeps the zoom.
    pub fn update_image(&self, gui: &mut Gui, image: impl Into<Image>) {
        self.replace_image(gui, image.into(), |view, previous| {
            if let ImageZoom::Scale(zoom) = view.zoom
                && let Some(resolution) = resolution_change(previous, view.full_size())
            {
                view.zoom = ImageZoom::Scale((zoom as f64 / resolution) as f32);
            }
        });
    }
    /// Shows `image`, then calls `place` with the size at 100% of the previous one, to set the zoom and center.
    fn replace_image(
        &self,
        gui: &mut Gui,
        image: Image,
        place: impl FnOnce(&mut ImageView, euclid::default::Size2D<f64>),
    ) {
        if gui.get_widget(*self).is_some_and(|view| view.image != image)
            && let Some(view) = gui.get_widget_mut(*self)
        {
            let previous = view.full_size();
            view.opaque = image.is_opaque();
            view.image = image;
            view.svg = None;
            place(view, previous);
        }
    }
    /// The zoom that is shown, with 1 for 100% (see [`ImageZoom::Scale`]), also while the image is fitted. `None` until
    /// the view has been laid out, and if it has been deleted.
    pub fn zoom(&self, gui: &Gui) -> Option<f32> {
        gui.get_widget(*self)
            .filter(|view| !view.is_empty())
            .map(|view| view.shown_zoom() as f32)
    }
    /// Whether the image is [fitted](ImageZoom::Fit), and stays so when the size of the view changes. `false` if the view
    /// has been deleted.
    pub fn is_fitted(&self, gui: &Gui) -> bool {
        gui.get_widget(*self).is_some_and(|view| view.zoom == ImageZoom::Fit)
    }
    /// Sets the zoom, keeping what is in the middle of the view there. It goes from 100%, or less if the image needs
    /// that to fit, to 3200%. Does nothing if the view has been deleted.
    pub fn set_zoom(&self, gui: &mut Gui, zoom: ImageZoom) {
        self.change(gui, |view| view.zoomed_to(zoom, view.middle()));
    }
    /// Zooms in by a step, as Plus does, keeping what is in the middle of the view there. Does nothing if the view has
    /// been deleted.
    pub fn zoom_in(&self, gui: &mut Gui) {
        self.change(gui, |view| view.zoomed_by(1.0, view.middle()));
    }
    /// Zooms out by a step, as Minus does, until all of the image shows. Does nothing if the view has been deleted.
    pub fn zoom_out(&self, gui: &mut Gui) {
        self.change(gui, |view| view.zoomed_by(-1.0, view.middle()));
    }
    /// Shows the zoom and center that `zoomed` gives.
    fn change(&self, gui: &mut Gui, zoomed: impl FnOnce(&ImageView) -> Zoomed) {
        let Some(view) = gui.get_widget(*self) else {
            return;
        };
        let zoomed = zoomed(view);
        if (view.zoom, view.center) != zoomed
            && let Some(view) = gui.get_widget_mut(*self)
        {
            (view.zoom, view.center) = zoomed;
        }
    }
}

/// Builds an [`ImageView`]. Create one with [`ImageView::builder`].
#[must_use]
pub struct ImageViewBuilder {
    node: NodeBuilder,
    image: Image,
}

impl ImageViewBuilder {
    /// Creates the view, which calls `on_zoomed` with the zoom that is shown, 1 for 100%, for the app to show it: when
    /// the view is first shown, and whenever it changes, whether by the user, the app or a new size of the view.
    pub fn build<F>(self, gui: &mut Gui, on_zoomed: F) -> WidgetId<ImageView>
    where
        F: Fn(EventContext<ImageView>, f32) + 'static,
    {
        let view = ImageView {
            opaque: self.image.is_opaque(),
            image: self.image,
            zoom: ImageZoom::Fit,
            center: point2(0.5, 0.5),
            view: PhysicalSize::zero(),
            scale: gui.scale_factor(),
            pointer: PointerHold::default(),
            modifiers: Modifiers::NONE,
            svg: None,
            on_zoomed: EventFn::new(on_zoomed),
            reported: None,
        };
        self.node.build_widget(gui, view)
    }
}
impl Builder for ImageViewBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
