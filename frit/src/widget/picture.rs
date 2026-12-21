use crate::*;

/// A symbolic icon, drawn in the foreground color, so that it dims on a disabled button as a label does. It comes from
/// the GUI's [`IconProvider`], if it has one, or the theme with the app's extensions.
///
/// It is decoration: assistive technology doesn't see it, because what it means is said by the widget it is in (an
/// icon-only button's name, for example) or the text next to it. It is [`MetricRole::ICON_SIZE`] square, and the icon
/// fills it. Create one with [`Icon::builder`]; buttons show one with
/// [`Button::icon_builder`] or [`icon`](ButtonBuilder::<PushButton>::icon).
pub struct Icon {
    role: IconRole,
}

impl Icon {
    /// A builder for an icon showing `role`.
    pub fn builder(role: IconRole) -> IconBuilder {
        IconBuilder {
            node: NodeBuilder::new().metric_style(MetricStyle::square(MetricRole::ICON_SIZE)),
            role,
        }
    }
}
impl Widget for Icon {
    fn draw(&mut self, context: &mut DrawContext) {
        let rect = context.area().content_rect;
        context.draw_icon(self.role, rect);
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        node.set_hidden();
    }
}
impl WidgetId<Icon> {
    /// Shows another icon. Does nothing if the icon has been deleted.
    pub fn set_icon(&self, gui: &mut Gui, role: IconRole) {
        if gui.get_widget(*self).is_some_and(|icon| icon.role != role)
            && let Some(icon) = gui.get_widget_mut(*self)
        {
            icon.role = role;
        }
    }
}

/// Builds an [`Icon`]. Create one with [`Icon::builder`].
#[must_use]
pub struct IconBuilder {
    node: NodeBuilder,
    role: IconRole,
}

impl IconBuilder {
    /// Creates the icon.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Icon> {
        self.node.build_widget(gui, Icon { role: self.role })
    }
}
impl Builder for IconBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}

/// An image that is content, such as a photo, a thumbnail, a file's icon in a file browser or an app's own artwork,
/// drawn with its own colors.
///
/// Its natural size is the image's size, a pixel to a logical pixel (an SVG's declared size), so it is drawn larger on
/// high-resolution screens, or the size set in grid units with [`PictureBuilder::size`]. Offered less space, it
/// shrinks to fit, keeping its proportions, and it is drawn as large as fits in its area, in the middle. An SVG is
/// rendered at the size it is drawn, so it stays sharp at any scale. Assistive technology reads its alt text, unless
/// it is decorative. Create one with [`Picture::builder`] or [`Picture::decorative_builder`].
///
/// A picture can show a named image from the GUI's [`IconProvider`] instead ([`PictureBuilder::named`]), such as the
/// full-color icon of a file's mime type from the user's icon theme, which `frit-wayland` provides. Its image is
/// then the fallback, shown without a provider or a match.
///
/// For the app's interface, such as on buttons, use an [`Icon`], which follows the theme.
pub struct Picture {
    image: Image,
    /// The names to look up in the icon provider, in order.
    names: Vec<String>,
    /// The size set in grid units, rather than the image's.
    size: Option<Size>,
    /// Whether assistive technology doesn't see it. A picture that isn't decorative is named by its alt text.
    decorative: bool,
}

impl Picture {
    /// A builder for a picture showing `image`. `alt_text` is what assistive technology reads instead of it: what the
    /// picture shows, as far as it matters to the user.
    pub fn builder(image: impl Into<Image>, alt_text: &str) -> PictureBuilder {
        PictureBuilder::new(NodeBuilder::new().name(alt_text), image.into(), false)
    }
    /// A builder for a decorative picture showing `image`, which assistive technology doesn't see, because it adds
    /// nothing a user of one would miss.
    pub fn decorative_builder(image: impl Into<Image>) -> PictureBuilder {
        PictureBuilder::new(NodeBuilder::new(), image.into(), true)
    }
    /// `size` scaled to fit `space`, keeping its proportions; unless `grow`, never larger than `size`.
    fn fit(size: euclid::Size2D<f32, Physical>, space: PhysicalSize, grow: bool) -> PhysicalSize {
        if size.width <= 0.0 || size.height <= 0.0 {
            return PhysicalSize::zero();
        }
        let mut scale = (space.width as f32 / size.width).min(space.height as f32 / size.height);
        if !grow {
            scale = scale.min(1.0);
        }
        (size * scale).round().to_i32()
    }
    /// The picture's natural size in physical pixels at `scale`.
    fn natural_size(&self, theme: &Theme, scale: ScaleFactor) -> PhysicalSize {
        match self.size {
            Some(size) => (size * theme.grid()).cast_unit::<Logical>().to_physical(scale),
            None => {
                let size = self.image.size() * scale.get();
                PhysicalSize::new(size.width.round().max(1.0) as i32, size.height.round().max(1.0) as i32)
            }
        }
    }
}
impl Widget for Picture {
    fn measure(&mut self, available_space: PhysicalSizeLimit, context: &mut LayoutContext) -> PhysicalSize {
        let natural = self.natural_size(context.theme(), context.scale());
        let space = PhysicalSize::new(
            available_space.width.bound().unwrap_or(natural.width),
            available_space.height.bound().unwrap_or(natural.height),
        );
        Self::fit(natural.to_f32(), space, false)
    }
    fn draw(&mut self, context: &mut DrawContext) {
        let area = context.area().content_rect;
        if area.is_empty() {
            return;
        }
        let scale = context.scale();
        let renderer = context.renderer();
        let named = if self.names.is_empty() {
            None
        } else {
            let logical = (area.width().max(area.height()) as f32 / scale.get()).round() as u32;
            renderer.find_picture(&self.names, logical.max(1))
        };
        let image = named.as_ref().unwrap_or(&self.image);
        // As large as fits, keeping its proportions, in the middle.
        let size = Self::fit(image.size().cast_unit(), area.size, true);
        let rect = PhysicalRect::new(area.center() - size / 2, size);
        renderer.draw_image(image, rect);
    }
    fn accessibility(
        &self,
        node: &mut accessibility::accesskit::Node,
        _context: &mut accessibility::AccessibilityContext,
    ) {
        if self.decorative {
            node.set_hidden();
        } else {
            node.set_role(accessibility::accesskit::Role::Image);
        }
    }
}
impl WidgetId<Picture> {
    /// Shows another image, which may have another size; for a named picture, the fallback. Does nothing if the
    /// picture has been deleted.
    pub fn set_image(&self, gui: &mut Gui, image: impl Into<Image>) {
        let image = image.into();
        if gui.get_widget(*self).is_some_and(|picture| picture.image != image)
            && let Some(picture) = gui.get_widget_mut(*self)
        {
            picture.image = image;
            gui.request_layout(*self);
        }
    }
    /// Sets the names to look up in the GUI's [`IconProvider`] (see [`PictureBuilder::named`]); none shows the image.
    /// Does nothing if the picture has been deleted.
    pub fn set_names(&self, gui: &mut Gui, names: &[&str]) {
        if gui.get_widget(*self).is_some_and(|picture| picture.names != names)
            && let Some(picture) = gui.get_widget_mut(*self)
        {
            picture.names = names.iter().map(|name| name.to_string()).collect();
        }
    }
    /// Sets the picture's natural size in grid units, or with `None`, makes it the image's. Does nothing if the
    /// picture has been deleted.
    pub fn set_size(&self, gui: &mut Gui, size: Option<Size>) {
        if gui.get_widget(*self).is_some_and(|picture| picture.size != size)
            && let Some(picture) = gui.get_widget_mut(*self)
        {
            picture.size = size;
            gui.request_layout(*self);
        }
    }
}

/// Builds a [`Picture`]. Create one with [`Picture::builder`] or [`Picture::decorative_builder`].
///
/// ```no_run
/// # use frit::*;
/// # fn example(gui: &mut Gui, png: &[u8], svg: &[u8]) {
/// let photo = Bitmap::read(std::io::Cursor::new(png)).unwrap();
/// Picture::builder(photo, "The view from the summit").build(gui);
/// // A file's icon, from the user's icon theme where the host provides it.
/// let generic = Image::from_svg(svg).unwrap();
/// Picture::decorative_builder(generic)
///     .named(&["text-x-python", "text-x-generic"])
///     .size(Size::new(4, 4))
///     .build(gui);
/// # }
/// ```
#[must_use]
pub struct PictureBuilder {
    node: NodeBuilder,
    picture: Picture,
}

impl PictureBuilder {
    fn new(node: NodeBuilder, image: Image, decorative: bool) -> Self {
        PictureBuilder {
            node,
            picture: Picture {
                image,
                names: Vec::new(),
                size: None,
                decorative,
            },
        }
    }
    /// Shows the full-color image the GUI's [`IconProvider`] has for the first of `names`
    /// ([`IconProvider::picture`]), each falling back along its dashes before the next, as the freedesktop icon naming
    /// specification does: for `["text-x-python", "text-x-generic"]`, `text-x-python`, `text-x`, `text`, then
    /// `text-x-generic`. The picture's own image is the fallback, shown if there is no provider or it has none of
    /// them. It is looked up when the picture is drawn, at the size it is drawn, so it follows the icon theme and the
    /// scale. Its natural size is still the fallback's, so set one with [`size`](Self::size).
    pub fn named(mut self, names: &[&str]) -> Self {
        self.picture.names = names.iter().map(|name| name.to_string()).collect();
        self
    }
    /// Sets the picture's natural size in grid units, rather than the image's, such as a file browser's icon size. It
    /// still shrinks to fit, and the image keeps its proportions inside it.
    pub fn size(mut self, size: Size) -> Self {
        self.picture.size = Some(size);
        self
    }
    /// Creates the picture.
    pub fn build(self, gui: &mut Gui) -> WidgetId<Picture> {
        self.node.build_widget(gui, self.picture)
    }
}
impl Builder for PictureBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
