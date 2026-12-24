//! Text laid out with parley, for widgets that show text.

use std::ops::Range;

use euclid::{Box2D, point2};
use frit_theme::TextBrush;
use parley::{
    Affinity, Alignment, AlignmentOptions, Cluster, Cursor, FontFeatures, FontStyle, FontWeight, Layout, LineHeight,
    LineMetrics, OverflowWrap, Selection, StyleProperty,
};

use crate::{ColorRole, Font, FontSystem, Physical, PhysicalSize, ScaleFactor, ToPhysical};

/// The horizontal alignment of text within its width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    /// At the start of the line: the left in left-to-right text.
    #[default]
    Start,
    /// Centered.
    Center,
    /// At the end of the line: the right in left-to-right text.
    End,
}

impl From<TextAlign> for Alignment {
    fn from(align: TextAlign) -> Self {
        match align {
            TextAlign::Start => Alignment::Start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => Alignment::End,
        }
    }
}

/// What a [`TextLayout`] does with text wider than the width it is laid out in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextOverflow {
    /// Breaks it into lines at that width, between words. A word wider than that, such as a path, starts a line of its
    /// own and is broken inside where it doesn't fit, so that all of it is shown.
    #[default]
    Wrap,
    /// Keeps it on one line, and shows as much of its start as fits followed by an ellipsis (…), for text whose width
    /// comes from outside, such as a tab's or a squeezed button's (see [`Shrink::Squeeze`](crate::Shrink::Squeeze)).
    /// Newlines still start new lines, so this is for text without them.
    Ellipsis,
}

/// How a span of rich text differs from the text around it (see [`set_rich_text`](crate::WidgetId::set_rich_text) on a label).
/// The default changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpanStyle {
    /// The weight, from 100 (thin) to 900 (black), instead of the font role's. A weight the theme's fonts lack is
    /// matched to the nearest one they have, or synthesized.
    pub weight: Option<u16>,
    /// Italic. A theme without italic fonts gets slanted glyphs.
    pub italic: bool,
    /// The color role the span is drawn in, instead of the text's color. Text in [`ColorRole::LINK`] is underlined.
    pub color: Option<ColorRole>,
    /// Code, such as a command or a name in a program: drawn in the theme's code fonts, at the size and weight of the
    /// text around it, with [`ColorRole::CODE_BACKGROUND`] behind it. For text that is all code, use
    /// [`FontRole::CODE`](crate::FontRole::CODE).
    pub code: bool,
    /// Text that was deleted or no longer applies, with a line through it. Don't rely on the line alone where it
    /// matters: assistive technology doesn't read it.
    pub strikethrough: bool,
}

impl SpanStyle {
    /// Text in `weight`.
    pub fn weight(weight: u16) -> Self {
        SpanStyle {
            weight: Some(weight),
            ..Default::default()
        }
    }
    /// Italic text.
    pub fn italic() -> Self {
        SpanStyle {
            italic: true,
            ..Default::default()
        }
    }
    /// Code inside other text.
    pub fn code() -> Self {
        SpanStyle {
            code: true,
            ..Default::default()
        }
    }
    /// Text with a line through it.
    pub fn strikethrough() -> Self {
        SpanStyle {
            strikethrough: true,
            ..Default::default()
        }
    }
    /// Text in the color of `role`.
    pub fn color(role: ColorRole) -> Self {
        SpanStyle {
            color: Some(role),
            ..Default::default()
        }
    }
}

/// The settings a layout was shaped with, to know when it must be shaped again.
#[derive(Clone, Copy, PartialEq)]
struct Shaped {
    font: Font,
    scale: ScaleFactor,
}

/// A line of a [`TextLayout`], as it was last laid out, relative to the top left corner of the text.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextLine {
    /// The box of the line: as wide as its text, without the spaces it ends in, and as high as the font's line height.
    /// Glyphs can reach outside it a little.
    pub rect: Box2D<f32, Physical>,
    /// How far down the line's baseline is, which its letters stand on.
    pub baseline: f32,
}

/// Text shaped in a theme's fonts and broken into lines: what a [`Label`](crate::Label) shows, for custom widgets
/// that show text. Lay it out with [`layout`](Self::layout) when the widget is measured and laid out, and draw it
/// with [`GuiRenderer::draw_text`](crate::render::GuiRenderer::draw_text). A host draws it without a widget with a
/// [`TextAtlas`](crate::render::TextAtlas).
///
/// A tab reaches to the next tab stop: every 4 characters in code, and every 8 spaces in other text, from the start of
/// the line, however it is wrapped or aligned.
///
/// Sizes are physical pixels: the font's logical sizes are scaled when the text is shaped.
pub struct TextLayout {
    text: String,
    spans: Vec<(Range<usize>, SpanStyle)>,
    align: TextAlign,
    overflow: TextOverflow,
    layout: Layout<TextBrush>,
    /// `None` when the text must be shaped again.
    shaped: Option<Shaped>,
    /// The font system the text was last shaped with, to shorten it in [`break_lines`](Self::break_lines).
    font_system: Option<FontSystem>,
    /// The width the lines were last broken at.
    width: Option<Option<i32>>,
    /// With [`TextOverflow::Ellipsis`], the width of the whole text on one line and of an ellipsis alone, found
    /// when it is shaped.
    natural_width: f32,
    ellipsis_width: f32,
    /// With [`TextOverflow::Ellipsis`], the shortened text and the width it was shortened for, kept while the whole
    /// text is shown, since a squeezed label is measured at its whole width and then its shortened one in each pass.
    shortened: Option<(i32, Layout<TextBrush>)>,
    /// Whether [`shortened`](Self::shortened) is what is shown.
    shows_shortened: bool,
}

impl TextLayout {
    /// Plain text, aligned to the start of the line. Lines are separated by newlines.
    pub fn new(text: &str) -> Self {
        TextLayout {
            text: text.to_string(),
            spans: Vec::new(),
            align: TextAlign::Start,
            overflow: TextOverflow::Wrap,
            layout: Layout::new(),
            shaped: None,
            font_system: None,
            width: None,
            natural_width: 0.0,
            ellipsis_width: 0.0,
            shortened: None,
            shows_shortened: false,
        }
    }
    /// The text, without its spans' styles.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Whether the text is `text`, as plain text with no spans.
    pub(crate) fn is_plain_text(&self, text: &str) -> bool {
        self.spans.is_empty() && self.text == text
    }
    /// Whether the text is that of `spans`, in their styles.
    pub(crate) fn is_rich_text(&self, spans: &[(&str, SpanStyle)]) -> bool {
        let shown = self
            .spans
            .iter()
            .map(|(range, style)| (&self.text[range.clone()], *style));
        // Without spans, there may still be plain text.
        shown.eq(spans.iter().copied()) && !(spans.is_empty() && !self.text.is_empty())
    }
    /// Replaces the text with plain text.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
        self.spans.clear();
        self.shaped = None;
    }
    /// Replaces the text with spans that each have a style of their own.
    pub fn set_rich_text<'s>(&mut self, spans: impl IntoIterator<Item = (&'s str, SpanStyle)>) {
        self.text.clear();
        self.spans.clear();
        for (text, style) in spans {
            let start = self.text.len();
            self.text.push_str(text);
            self.spans.push((start..self.text.len(), style));
        }
        self.shaped = None;
    }
    /// Sets the alignment of the lines.
    pub fn set_align(&mut self, align: TextAlign) {
        self.align = align;
        self.width = None;
        self.shortened = None;
    }
    /// Sets what happens to text wider than the width it is laid out in. The default is [`TextOverflow::Wrap`].
    pub fn set_overflow(&mut self, overflow: TextOverflow) {
        self.overflow = overflow;
        self.shaped = None;
    }
    /// Whether the text is shown shortened, ending in an ellipsis, after the last layout (see
    /// [`TextOverflow::Ellipsis`]).
    pub fn is_shortened(&self) -> bool {
        self.shows_shortened
    }
    /// Shapes the text again on the next [`layout`](Self::layout), for a widget whose theme changed.
    pub fn invalidate(&mut self) {
        self.shaped = None;
    }
    /// Shapes the text in `font` at `scale` if it hasn't been, breaks it into lines no wider than `max_width` physical
    /// pixels (`None` for no limit, so that only newlines break lines), and aligns them within that width (or the
    /// widest line). Returns the size of the text, rounded up: the widest line by the height of the lines.
    ///
    /// With [`TextOverflow::Ellipsis`], text wider than `max_width` is shortened to fit instead (see
    /// [`break_lines`](Self::break_lines)).
    pub fn layout(
        &mut self,
        font_system: &FontSystem,
        font: Font,
        scale: ScaleFactor,
        max_width: Option<i32>,
    ) -> PhysicalSize {
        let shaped = Shaped { font, scale };
        if self.shaped != Some(shaped) {
            build(font_system, shaped, &self.text, &self.spans, &mut self.layout);
            self.shaped = Some(shaped);
            self.font_system = Some(font_system.clone());
            self.width = None;
            self.shortened = None;
            self.shows_shortened = false;
            if self.overflow == TextOverflow::Ellipsis {
                self.layout.break_all_lines(None);
                self.natural_width = self.layout.width();
                let mut ellipsis = Layout::new();
                build(font_system, shaped, ELLIPSIS, &[], &mut ellipsis);
                ellipsis.break_all_lines(None);
                self.ellipsis_width = ellipsis.width();
            }
        }
        self.break_lines(max_width)
    }
    /// Breaks the text into lines no wider than `max_width` again, in the font and scale of the last
    /// [`layout`](Self::layout), such as at a widget's final width. Does nothing before the text is laid out. Returns
    /// the size of the text.
    ///
    /// With [`TextOverflow::Ellipsis`], text wider than `max_width` is shortened instead: as much of its start as fits
    /// with an ellipsis after it, or the ellipsis alone if nothing fits. The size returned is then at least
    /// `max_width` wide, all the width the text was offered, though what is drawn may be a little narrower.
    pub fn break_lines(&mut self, max_width: Option<i32>) -> PhysicalSize {
        if self.shaped.is_none() {
            return self.size();
        }
        let shorten = self.overflow == TextOverflow::Ellipsis
            && max_width.is_some_and(|width| self.natural_width.ceil() as i32 > width);
        match max_width {
            Some(width) if shorten => {
                if self.shortened.as_ref().is_none_or(|(shortened, _)| *shortened != width) {
                    let layout = self.shorten(width);
                    self.shortened = Some((width, layout));
                }
                self.shows_shortened = true;
                let size = self.size();
                PhysicalSize::new(size.width.max(width), size.height)
            }
            _ => {
                self.shows_shortened = false;
                if self.width != Some(max_width) {
                    self.layout
                        .set_alignment(self.align.into(), AlignmentOptions::default());
                    self.layout.break_all_lines(max_width.map(|width| width as f32));
                    self.width = Some(max_width);
                }
                self.size()
            }
        }
    }
    /// The longest start of the text that fits in `width` with an ellipsis after it, laid out and aligned in `width`.
    /// The text must have been shaped, and broken into lines at no width or at one it fits in.
    fn shorten(&self, width: i32) -> Layout<TextBrush> {
        let (Some(shaped), Some(font_system)) = (self.shaped, &self.font_system) else {
            return Layout::new();
        };
        // The cut is found from the advances of the clusters of the text as shaped whole, which is one shaping. The
        // shortened text is shaped again, and may come out a little wider where the cut changes shaping (kerning
        // across it, or Arabic joining), so a character at a time is taken off while it doesn't fit.
        let room = width as f32 - self.ellipsis_width;
        let mut end = 0;
        let mut used = 0.0;
        let mut cluster = Cluster::from_byte_index(&self.layout, 0);
        while let Some(current) = cluster {
            if current.is_hard_line_break() {
                break;
            }
            used += current.advance();
            if used > room {
                break;
            }
            end = current.text_range().end;
            cluster = current.next_logical();
        }
        let mut layout = Layout::new();
        loop {
            let start = self.text[..end].trim_end();
            let text = format!("{start}{ELLIPSIS}");
            let spans: Vec<(Range<usize>, SpanStyle)> = self
                .spans
                .iter()
                .filter(|(range, _)| range.start < start.len())
                .map(|(range, style)| (range.start..range.end.min(start.len()), *style))
                .collect();
            build(font_system, shaped, &text, &spans, &mut layout);
            layout.break_all_lines(None);
            if layout.width().ceil() as i32 <= width || start.is_empty() {
                break;
            }
            end = start.char_indices().next_back().map_or(0, |(index, _)| index);
        }
        layout.set_alignment(self.align.into(), AlignmentOptions::default());
        layout.break_all_lines(Some(width as f32));
        layout
    }
    /// What is shown: the text, or the shortened text.
    fn shown(&self) -> &Layout<TextBrush> {
        match &self.shortened {
            Some((_, shortened)) if self.shows_shortened => shortened,
            _ => &self.layout,
        }
    }
    /// The size of the text as shown at the last [`layout`](Self::layout), rounded up.
    pub fn size(&self) -> PhysicalSize {
        let layout = self.shown();
        PhysicalSize::new(layout.width().ceil() as i32, layout.height().ceil() as i32)
    }
    /// The lines of the text as shown at the last [`layout`](Self::layout), from the top.
    pub fn lines(&self) -> impl Iterator<Item = TextLine> {
        let layout = self.shown();
        layout.lines().map(|line| {
            let metrics = line.metrics();
            let (left, right) = line_extent(metrics, layout.is_rtl());
            TextLine {
                rect: Box2D::new(
                    point2(left, metrics.block_min_coord),
                    point2(right, metrics.block_max_coord),
                ),
                baseline: metrics.baseline,
            }
        })
    }
    /// Where the text in `range`, in bytes, is shown at the last [`layout`](Self::layout): the parts of the lines it is
    /// on, from the top, as high as the lines, without the spaces that lines end in. A line of text in both directions
    /// can have several. Empty for text that takes no room, and for text cut off by an ellipsis.
    pub fn range_rects(&self, range: Range<usize>) -> Vec<Box2D<f32, Physical>> {
        let layout = self.shown();
        let anchor = Cursor::from_byte_index(layout, range.start, Affinity::Downstream);
        let focus = Cursor::from_byte_index(layout, range.end, Affinity::Upstream);
        let lines: Vec<TextLine> = self.lines().collect();
        (Selection::new(anchor, focus).geometry(layout).into_iter())
            .filter_map(|(rect, line)| {
                let line = lines.get(line)?.rect;
                let min = (rect.x0 as f32).max(line.min.x);
                let max = (rect.x1 as f32).min(line.max.x);
                (max > min).then(|| Box2D::new(point2(min, line.min.y), point2(max, line.max.y)))
            })
            .collect()
    }
    /// The height of a line in the font the text was last laid out in, in physical pixels.
    pub fn line_height(&self) -> i32 {
        self.shaped.map_or(0, |shaped| {
            shaped.font.line_height.to_physical(shaped.scale).ceil() as i32
        })
    }
    /// The parley layout, to draw.
    pub(crate) fn parley(&self) -> &Layout<TextBrush> {
        self.shown()
    }
}

/// The left and the right of a line's text, without the spaces it ends in, which are on its left in right-to-left text.
pub(crate) fn line_extent(metrics: &LineMetrics, is_rtl: bool) -> (f32, f32) {
    let spaces_before = if is_rtl { metrics.hanging_advance } else { 0.0 };
    let left = metrics.inline_min_coord + metrics.offset + spaces_before;
    (left, left + metrics.advance - metrics.hanging_advance)
}

/// How many spaces apart the tab stops of text are, and those of code.
const TAB_WIDTH: f32 = 8.0;
const CODE_TAB_WIDTH: f32 = 4.0;

/// What shortened text ends in.
const ELLIPSIS: &str = "…";

/// The styles that choose the font of text, or of code, in `weight`. Code has no ligatures, whatever its font has, so
/// that it shows the characters it is made of (`!=` rather than `≠`).
pub(crate) fn typeface(font_system: &FontSystem, code: bool, weight: u16) -> [StyleProperty<'static, TextBrush>; 3] {
    if code {
        // Fontique only synthesizes a bold more than 200 above the weight of the font it has, so semibold code would be
        // drawn regular in a theme whose code font has one weight, as the built-in themes' has. A semibold font is
        // still found for this weight, unless there is a bold one too.
        let weight = if weight == 600 { 601 } else { weight };
        [
            StyleProperty::FontFamily(font_system.code_family().clone()),
            StyleProperty::FontFeatures(FontFeatures::from(r#""liga" 0, "clig" 0, "calt" 0"#)),
            StyleProperty::FontWeight(FontWeight::new(weight as f32)),
        ]
    } else {
        [
            StyleProperty::FontFamily(font_system.family().clone()),
            StyleProperty::FontFeatures(FontFeatures::empty()),
            StyleProperty::FontWeight(FontWeight::new(weight as f32)),
        ]
    }
}

/// Shapes `text`, with `spans` styled, in the font and scale of `shaped`, into `layout`, with its tabs reaching to tab
/// stops.
fn build(
    font_system: &FontSystem,
    shaped: Shaped,
    text: &str,
    spans: &[(Range<usize>, SpanStyle)],
    layout: &mut Layout<TextBrush>,
) {
    shape(font_system, shaped, text, spans, &[], layout);
    if text.contains('\t') {
        // Parley has no tab stops (https://github.com/linebender/parley/pull/934 would add them), so the text is shaped
        // to learn where each tab starts, and again with space after each.
        layout.break_all_lines(None);
        let tabs = tab_spacing(font_system, shaped, text, spans, layout);
        shape(font_system, shaped, text, spans, &tabs, layout);
    }
}

/// The space to add after each tab of `text`, in logical pixels, for the next character to be at a tab stop. `layout`
/// is the text without that space, in lines that only newlines break.
fn tab_spacing(
    font_system: &FontSystem,
    shaped: Shaped,
    text: &str,
    spans: &[(Range<usize>, SpanStyle)],
    layout: &Layout<TextBrush>,
) -> Vec<(Range<usize>, f32)> {
    let space = |code: bool| {
        let font = Font { code, ..shaped.font };
        let mut layout = Layout::new();
        shape(font_system, Shaped { font, ..shaped }, " ", &[], &[], &mut layout);
        layout.break_all_lines(None);
        Cluster::from_byte_index(&layout, 0).map_or(0.0, |space| space.advance())
    };
    let spaces = [space(false), space(true)];
    let mut tabs = Vec::new();
    // How far the text goes along its line.
    let mut x = 0.0;
    let mut cluster = Cluster::from_byte_index(layout, 0);
    while let Some(current) = cluster {
        let range = current.text_range();
        if current.is_hard_line_break() {
            x = 0.0;
        } else if text.get(range.clone()) == Some("\t") {
            // The spans are in order, one after the other.
            let span = spans.get(spans.partition_point(|(span, _)| span.end <= range.start));
            let code = shaped.font.code || span.is_some_and(|(_, style)| style.code);
            let space = spaces[usize::from(code)];
            let interval = space * if code { CODE_TAB_WIDTH } else { TAB_WIDTH };
            let mut stop = ((x / interval).floor() + 1.0) * interval;
            // One too close to be seen as a gap, or that the text has just reached, is skipped.
            if stop - x < space / 2.0 {
                stop += interval;
            }
            tabs.push((range, (stop - x - current.advance()) / shaped.scale.get()));
            x = stop;
        } else {
            x += current.advance();
        }
        cluster = current.next_logical();
    }
    tabs
}

/// Shapes `text` as [`build`] does, with space added after each of `tabs`, in logical pixels.
fn shape(
    font_system: &FontSystem,
    shaped: Shaped,
    text: &str,
    spans: &[(Range<usize>, SpanStyle)],
    tabs: &[(Range<usize>, f32)],
    layout: &mut Layout<TextBrush>,
) {
    let Shaped { font, scale } = shaped;
    let (mut fonts, mut layouts) = font_system.contexts();
    let mut builder = layouts.ranged_builder(&mut fonts, text, scale.get(), true);
    for property in typeface(font_system, font.code, font.weight) {
        builder.push_default(property);
    }
    builder.push_default(StyleProperty::FontSize(font.size));
    builder.push_default(StyleProperty::LineHeight(LineHeight::Absolute(font.line_height)));
    builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::BreakWord));
    builder.push_default(StyleProperty::Locale(font_system.locale()));
    for (range, style) in spans {
        if let Some(weight) = style.weight {
            builder.push(StyleProperty::FontWeight(FontWeight::new(weight as f32)), range.clone());
        }
        if style.italic {
            builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
        }
        if style.code {
            for property in typeface(font_system, true, style.weight.unwrap_or(font.weight)) {
                builder.push(property, range.clone());
            }
            // Every line is as high as the text's own font makes it. The code font's line, with its letters at the same
            // height, would reach a little past that, and make the lines with code higher than the others.
            builder.push(StyleProperty::LineHeight(LineHeight::Absolute(0.0)), range.clone());
        }
        if style.strikethrough {
            builder.push(StyleProperty::Strikethrough(true), range.clone());
        }
        // A link isn't told by its color alone.
        if style.color == Some(ColorRole::LINK) {
            builder.push(StyleProperty::Underline(true), range.clone());
        }
        let brush = TextBrush {
            color: style.color,
            code: style.code,
        };
        builder.push(StyleProperty::Brush(brush), range.clone());
    }
    for (tab, space) in tabs {
        // In a cursive script such as Arabic, parley adds none, and the tab stays as wide as the glyph it lacks.
        builder.push(StyleProperty::LetterSpacing(*space), tab.clone());
    }
    builder.build_into(layout, text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Theme;

    const FONT: Font = Font {
        size: 16.0,
        line_height: 20.0,
        weight: 400,
        code: false,
    };

    fn lines(text: &str, align: TextAlign, width: Option<i32>) -> (PhysicalSize, Vec<TextLine>) {
        let mut layout = TextLayout::new(text);
        layout.set_align(align);
        let size = layout.layout(Theme::light().font_system(), FONT, ScaleFactor::new(1.5), width);
        (size, layout.lines().collect())
    }

    #[test]
    fn lines_are_below_each_other() {
        let (size, lines) = lines("one two three four five six", TextAlign::Start, Some(100));
        assert!(lines.len() > 1);
        for (index, line) in lines.iter().enumerate() {
            assert_eq!(line.rect.min, point2(0.0, 30.0 * index as f32));
            assert_eq!(line.rect.height(), 30.0);
            assert!(line.rect.width() <= 100.0);
            assert!(line.baseline > line.rect.min.y && line.baseline < line.rect.max.y);
        }
        assert_eq!(size.height, 30 * lines.len() as i32);
    }

    #[test]
    fn lines_are_aligned() {
        // The space a line ends in doesn't count.
        let text = "wide words \ni";
        let (_, centered) = lines(text, TextAlign::Center, Some(300));
        let (_, at_end) = lines(text, TextAlign::End, Some(300));
        for (centered, at_end) in centered.iter().zip(&at_end) {
            let middle = (centered.rect.min.x + centered.rect.max.x) / 2.0;
            assert!((middle - 150.0).abs() < 0.01, "{centered:?}");
            assert!((at_end.rect.max.x - 300.0).abs() < 0.01, "{at_end:?}");
        }
    }

    /// The width of `spans`, on one line in `font`.
    fn width(font: Font, spans: &[(&str, SpanStyle)]) -> f32 {
        let mut layout = TextLayout::new("");
        layout.set_rich_text(spans.iter().copied());
        layout.layout(Theme::light().font_system(), font, ScaleFactor::new(1.0), None);
        layout.lines().next().unwrap().rect.width()
    }

    #[test]
    fn code_is_monospace() {
        let code_font = Font { code: true, ..FONT };
        let plain = SpanStyle::default();
        assert_ne!(width(FONT, &[("iiii", plain)]), width(FONT, &[("MMMM", plain)]));
        let code = width(code_font, &[("iiii", plain)]);
        assert_eq!(code, width(code_font, &[("MMMM", plain)]));
        // A span of code is as large as the text around it.
        assert_eq!(code, width(FONT, &[("iiii", SpanStyle::code())]));
        let mixed = width(FONT, &[("one ", plain), ("iiii", SpanStyle::code()), ("x", plain)]);
        let around = width(FONT, &[("one ", plain), ("x", plain)]);
        assert!((mixed - around - code).abs() < 0.5, "{mixed} {around} {code}");
    }

    /// Where the character at each byte in `indices` starts along its line, in spaces of `font`.
    fn columns(font: Font, spans: &[(&str, SpanStyle)], scale: f32, indices: &[usize]) -> Vec<f32> {
        let space = width(font, &[("i i", SpanStyle::default())]) - 2.0 * width(font, &[("i", SpanStyle::default())]);
        let mut layout = TextLayout::new("");
        layout.set_rich_text(spans.iter().copied());
        layout.layout(Theme::light().font_system(), font, ScaleFactor::new(scale), None);
        let x = |index: &usize| {
            let cursor = Cursor::from_byte_index(layout.parley(), *index, Affinity::Downstream);
            cursor.geometry(layout.parley(), 1.0).x0 as f32
        };
        let columns = indices.iter().map(|index| x(index) / (space * scale));
        columns.map(|column| (column * 10.0).round() / 10.0).collect()
    }

    #[test]
    fn tabs_reach_tab_stops() {
        let code_font = Font { code: true, ..FONT };
        let plain = SpanStyle::default();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            // From the start of each line, and to the next stop from one.
            let text = "\ta\tb\nabc\td\nabcd\te\t\tf";
            let indices: Vec<usize> = ["a\tb", "b\n", "d\n", "e\t", "f"]
                .map(|found| text.rfind(found).unwrap())
                .to_vec();
            assert_eq!(
                columns(code_font, &[(text, plain)], scale, &indices),
                [4.0, 8.0, 4.0, 8.0, 16.0]
            );
            assert_eq!(columns(FONT, &[("\ta\tb", plain)], scale, &[1, 3]), [8.0, 16.0]);
        }
        // A span of code has the stops of code.
        let spans = [("i ", plain), ("\ta", SpanStyle::code())];
        let code_space = width(code_font, &[("aaaa", plain)]) / 4.0;
        let mut layout = TextLayout::new("");
        layout.set_rich_text(spans);
        layout.layout(Theme::light().font_system(), FONT, ScaleFactor::new(1.0), None);
        assert!((layout.range_rects(3..4)[0].min.x - 4.0 * code_space).abs() < 0.1);
    }

    #[test]
    fn wrapping_keeps_the_width_of_tabs() {
        let mut layout = TextLayout::new("one two three four\tfive");
        let mut five = |width| {
            layout.layout(Theme::light().font_system(), FONT, ScaleFactor::new(1.0), width);
            (layout.range_rects(13..18)[0].max.x, layout.range_rects(19..23)[0])
        };
        let (four_end, on_one_line) = five(None);
        let gap = on_one_line.min.x - four_end;
        assert!(gap > 0.0);
        let (four_end, wrapped) = five(Some(110));
        assert!(wrapped.min.y > 0.0);
        assert!((wrapped.min.x - four_end - gap).abs() < 0.1);
        // Text that is shortened has its tabs too.
        layout.set_overflow(TextOverflow::Ellipsis);
        layout.set_text("a\tbcdefghijklmnop");
        layout.layout(Theme::light().font_system(), FONT, ScaleFactor::new(1.0), Some(100));
        assert!(layout.is_shortened());
        assert!(layout.range_rects(2..3)[0].min.x > 20.0);
    }

    #[test]
    fn code_leaves_lines_as_high_as_they_are() {
        let plain = SpanStyle::default();
        let code = SpanStyle::code();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for size in [12.0, 14.0, 16.0, 20.0] {
                let font = Font {
                    size,
                    line_height: size + 6.0,
                    ..FONT
                };
                // With code in a line, alone in one, and in none.
                let spans = [("run ", plain), ("cargo\ndoc", code), ("\nplain", plain)];
                let lay_out = |spans: &[(&str, SpanStyle)]| {
                    let mut layout = TextLayout::new("");
                    layout.set_rich_text(spans.iter().copied());
                    layout.layout(Theme::light().font_system(), font, ScaleFactor::new(scale), None);
                    let lines = layout
                        .lines()
                        .map(|line| (line.rect.min.y, line.rect.max.y, line.baseline));
                    lines.collect::<Vec<_>>()
                };
                let without = lay_out(&spans.map(|(text, _)| (text, plain)));
                assert_eq!(lay_out(&spans), without, "{size} at {scale}");
            }
        }
    }

    #[test]
    fn ranges_are_found_on_each_line() {
        let mut layout = TextLayout::new("one two three");
        layout.layout(Theme::light().font_system(), FONT, ScaleFactor::new(1.0), Some(70));
        let lines: Vec<TextLine> = layout.lines().collect();
        assert_eq!(lines.len(), 2);
        let rects = layout.range_rects(4..13);
        assert_eq!(rects.len(), 2);
        assert!(rects[0].min.x > 0.0);
        // Up to the last letter, without the space after it.
        assert_eq!(rects[0].max, lines[0].rect.max);
        assert_eq!(rects[1], lines[1].rect);
        assert_eq!(layout.range_rects(4..4), []);
    }

    #[test]
    fn code_in_a_heading_is_bold() {
        let is_bold = |font: Font| {
            let mut layout = TextLayout::new("");
            layout.set_rich_text([("code", SpanStyle::code())]);
            layout.layout(Theme::light().font_system(), font, ScaleFactor::new(1.0), None);
            let line = layout.parley().lines().next().unwrap();
            line.runs().all(|run| run.synthesis().embolden())
        };
        assert!(is_bold(Font { weight: 600, ..FONT }));
        assert!(!is_bold(FONT));
    }

    #[test]
    fn shortened_text_has_one_line() {
        let mut layout = TextLayout::new("a text that doesn't fit");
        layout.set_overflow(TextOverflow::Ellipsis);
        layout.layout(Theme::light().font_system(), FONT, ScaleFactor::new(1.0), Some(60));
        let lines: Vec<_> = layout.lines().collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].rect.max.x <= 60.0);
    }
}
