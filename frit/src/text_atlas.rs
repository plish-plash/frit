//! Text for a host's own drawing.

use euclid::{Box2D, Point2D};
use frit_wgpu::{Gpu, Texture, TextureConfig, TextureRect, wgpu};

use crate::{
    ColorRole, Physical, Rgba, TextLayout,
    glyph_atlas::{GlyphAtlas, WhenFull},
};

/// A rectangle of a text that a [`TextAtlas`] placed: a region of the atlas's texture, to be multiplied by a color.
/// Most are a glyph each. Others are solid: the background of code, and the lines under links and through deleted text.
/// Draw them all alike, in the order they are given, whatever they show.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextQuad {
    /// The rectangle to fill, in physical pixels. A glyph's has the size of [`uv`](Self::uv), so drawn there, each texel
    /// is a pixel, and the text is sharp. A solid one stretches a few white texels.
    pub rect: Box2D<i32, Physical>,
    /// The region of the texture to draw, in texels. Divide it by the texture's size once all the text of the frame is
    /// placed, or in the shader (`textureDimensions`), since the texture may grow until then.
    pub uv: TextureRect,
    /// The color to multiply the texture by: the text's color, or for a glyph with colors of its own (an emoji), white
    /// with the text's opacity. Its alpha isn't multiplied into the other channels.
    pub color: Rgba,
}

/// Text for a host's own drawing, without a [`Gui`](crate::Gui) or a widget: the glyphs of [`TextLayout`]s, in a
/// texture that frit fills, as quads that the host draws in its own render pass, in its own order among whatever else
/// it draws. A game writes names in its world with it, under its sprites or over them.
///
/// Text drawn this way is only drawn: assistive technology doesn't know of it, unless the host says what it is.
///
/// # Laying out
///
/// A [`TextLayout`] needs no `Gui`, and no GPU: only a [`FontSystem`](crate::FontSystem), which is a theme's
/// ([`Theme::font_system`](crate::Theme::font_system)) or has fonts the host chooses
/// ([`FontSystem::with_font_assets`](crate::FontSystem::with_font_assets)), and a [`Font`](crate::Font), which is a size,
/// a line height and a weight (`code` is for a theme's code fonts, which fonts chosen this way don't have). Lay the
/// text out at the scale factor it is drawn at, so that it is sharp. That is the slow part, so keep the layout while
/// the text stays the same.
///
/// ```
/// use frit::{Font, FontSystem, MemorySource, ScaleFactor, TextAlign, TextLayout};
///
/// # fn example(font_file: Vec<u8>) -> Result<(), Box<dyn std::error::Error>> {
/// let mut assets = MemorySource::new("game").with("title.ttf", font_file);
/// let fonts = FontSystem::with_font_assets(&mut assets, ["title.ttf"])?;
///
/// let mut text = TextLayout::new("Winter is coming");
/// text.set_align(TextAlign::Center);
/// let font = Font {
///     size: 32.0,
///     line_height: 40.0,
///     weight: 600,
///     code: false,
/// };
/// // In lines of up to 300 physical pixels.
/// let size = text.layout(&fonts, font, ScaleFactor::new(1.5), Some(300));
/// # Ok(())
/// # }
/// ```
///
/// # Drawing
///
/// In every frame, before the render pass, call [`begin_frame`](Self::begin_frame) once, then [`place`](Self::place) for
/// each text. In the pass, draw the quads with the [`texture`](Self::texture) bound. All the text of a frame is in that
/// one texture, so a host whose shader also samples another, for its sprites, can draw both in one call, in any order.
///
/// ```no_run
/// use frit::{
///     Rgba, TextLayout,
///     render::{Gpu, TextAtlas, TextQuad, euclid::point2, wgpu},
/// };
///
/// fn draw(gpu: Gpu, atlas: &mut TextAtlas, title: &TextLayout, pass: &mut wgpu::RenderPass) {
///     let mut quads: Vec<TextQuad> = Vec::new();
///     atlas.begin_frame();
///     atlas.place(gpu, title, point2(20.0, 20.0), |_| Rgba::WHITE, |quad| quads.push(quad));
///     // Upload the quads for a pipeline of the host's, made with `atlas.texture_config().bind_group_layout()`.
///     pass.set_bind_group(1, atlas.texture().bind_group(), &[]);
///     pass.draw(0..4, 0..quads.len() as u32);
/// }
/// ```
///
/// The texture is sRGB with straight alpha: a sample is linear, and its color isn't multiplied by its alpha. A glyph is
/// white, with how much of each texel it covers in alpha. So the shader multiplies the sample by the quad's color, and
/// a pipeline that blends premultiplied colors then multiplies the result's color by its alpha.
///
/// The host can move, scale and fade the quads as it likes, such as in an animation. The sampler filters linearly, and
/// each glyph has empty texels around it.
///
/// Use one atlas for all of a host's text. A [`Gui`](crate::Gui) keeps one of its own, in its
/// [`GuiResources`](crate::render::GuiResources).
pub struct TextAtlas {
    config: TextureConfig,
    atlas: GlyphAtlas,
}

impl TextAtlas {
    /// An empty atlas. Use it with the same device from then on.
    pub fn new(gpu: Gpu) -> Self {
        let config = TextureConfig::new(gpu, wgpu::FilterMode::Linear);
        let atlas = GlyphAtlas::new(gpu, &config, WhenFull::Skip);
        TextAtlas { config, atlas }
    }
    /// The layout of the texture's bind group, for the host's pipeline.
    pub fn texture_config(&self) -> &TextureConfig {
        &self.config
    }
    /// Starts a frame. The quads placed before this can no longer be drawn, since what they show may be replaced by
    /// other glyphs: call it once for each frame, and not between placing quads and submitting what draws them.
    pub fn begin_frame(&mut self) {
        self.atlas.begin_frame();
    }
    /// Passes the quads that draw `text` to `draw`, with the top left corner of its layout at `origin`, in physical
    /// pixels, and adds the glyphs that aren't in the texture yet to it. Lay the text out first
    /// ([`TextLayout::layout`]). Call this outside a render pass.
    ///
    /// `color` gives the color of the text (`None`), and that of each span with a
    /// [color role](crate::SpanStyle::color), which means what the host wants it to here. Spans of
    /// [code](crate::SpanStyle::code) are drawn on a rectangle in [`ColorRole::CODE_BACKGROUND`]: return another color
    /// for it than for the text, or [`Rgba::NONE`] to leave it out.
    ///
    /// Glyphs are placed at quarters of a pixel horizontally and whole pixels vertically, to be sharp. Text that moves
    /// slowly therefore moves in small steps; to move it smoothly, place it at the same `origin` in each frame and move
    /// the quads.
    ///
    /// The texture grows as needed, up to the largest the device can have. Glyphs beyond that are left out, with a
    /// warning in the log.
    pub fn place(
        &mut self,
        gpu: Gpu,
        text: &TextLayout,
        origin: Point2D<f32, Physical>,
        color: impl Fn(Option<ColorRole>) -> Rgba,
        mut draw: impl FnMut(TextQuad),
    ) {
        self.atlas.place(
            gpu,
            &self.config,
            text.parley(),
            text.text(),
            (origin.x, origin.y),
            None,
            color,
            |_, glyph| {
                draw(TextQuad {
                    rect: glyph.rect,
                    uv: glyph.uv,
                    color: glyph.color,
                })
            },
        );
    }
    /// The texture that the quads placed in this frame are regions of. It is another one after it has grown, so get it
    /// once all the text of the frame is placed.
    pub fn texture(&self) -> &Texture {
        self.atlas.texture()
    }
}
