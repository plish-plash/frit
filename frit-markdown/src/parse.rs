//! Markdown as blocks of [`Span`]s, which say what is shown and can be compared.

use std::ops::Range;

use frit::{HeadingLevel, Span, SpanStyle, TextAlign};
use pulldown_cmark::{Alignment, Event, LinkType, Options, Parser, Tag, TagEnd};

/// Text with links to addresses.
pub(crate) type Spans = Vec<Span<String>>;

/// The weight of strong text: that of the built-in themes' headings.
const STRONG: u16 = 600;
/// How many quotes and lists can be inside each other. What is deeper is shown at this depth: each is indented further,
/// which would leave no room for the text, and text from others can be nested thousands deep, which is more than laying
/// out, which goes through the tree recursively, can take.
const MAX_DEPTH: usize = 10;

/// How many columns apart the tab stops of code are.
const TAB_WIDTH: usize = 4;

/// A part of a text, one below the other.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Block {
    Paragraph(Spans),
    Heading(HeadingLevel, Spans),
    /// Lines of code, without the last line break.
    Code(String),
    List(List),
    Quote(Vec<Block>),
    Table(Table),
    /// A line between two parts.
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct List {
    /// The number of the first item, in an ordered list.
    pub start: Option<u64>,
    /// Whether there is space between the items: they are written with blank lines between them, or hold more than
    /// text and other lists.
    pub spaced: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    /// Whether the task that the item stands for is done, if it is one.
    pub done: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Table {
    /// The alignment of the text in each column.
    pub columns: Vec<TextAlign>,
    /// The rows, the first of which is the headings, each with as many cells as there are columns.
    pub rows: Vec<Vec<Spans>>,
}

/// The blocks of `text`, which may be only the start of a text that is still arriving.
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let (front_matter, text) = split_front_matter(text);
    let mut reader = Reader {
        open: vec![Open::new(Container::Text, 0)],
        inline: Inline::default(),
        code: None,
        html: None,
        table: None,
    };
    if let Some(front_matter) = front_matter {
        reader.add(Block::Code(expand_tabs(front_matter)));
    }
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(without_lone_marker(text), options) {
        reader.read(event);
    }
    reader.end_paragraph();
    reader.open.swap_remove(0).blocks
}

/// Splits the metadata between two lines of `---` that some files start with from the text after it. The parser has an
/// option for it, which also takes text between two rules further down for metadata.
fn split_front_matter(text: &str) -> (Option<&str>, &str) {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
        return (None, text);
    };
    let mut end = first.len();
    for line in lines {
        // A rule, and then text.
        if end == first.len() && matches!(line.trim(), "" | "---") {
            break;
        }
        if line.trim_end() == "---" {
            return (Some(text[first.len()..end].trim_end()), &text[end + line.len()..]);
        }
        end += line.len();
    }
    (None, text)
}

/// `text` without its last line, if that is only the start of something that will be known once more has arrived: a `-`
/// below a paragraph makes the paragraph a heading, until the text of what turns out to be a list follows it.
fn without_lone_marker(text: &str) -> &str {
    let start = text.rfind('\n').map_or(0, |end| end + 1);
    match text[start..].trim() {
        "-" | "--" | "*" | "**" | "+" | "`" | "``" => &text[..start],
        _ => text,
    }
}

/// What blocks can be in.
enum Container {
    /// The whole text.
    Text,
    Quote,
    List {
        start: Option<u64>,
        spaced: bool,
        items: Vec<Item>,
    },
    Item {
        done: Option<bool>,
    },
}

/// A container whose end hasn't been read.
struct Open {
    container: Container,
    /// How many quotes and lists it is in, with itself if it is one.
    depth: usize,
    blocks: Vec<Block>,
}

impl Open {
    fn new(container: Container, depth: usize) -> Self {
        Open {
            container,
            depth,
            blocks: Vec::new(),
        }
    }
    fn append(&mut self, mut blocks: Vec<Block>) {
        // What is passed out through many levels isn't copied at each.
        if self.blocks.is_empty() {
            self.blocks = blocks;
        } else {
            self.blocks.append(&mut blocks);
        }
    }
}

/// Makes blocks of the parser's events. It keeps what is open in a list rather than calling itself, however deep it is.
struct Reader {
    /// The containers around what is read, from the whole text in.
    open: Vec<Open>,
    /// The text of the paragraph, heading or cell that is read.
    inline: Inline,
    code: Option<String>,
    html: Option<String>,
    table: Option<Table>,
}

impl Reader {
    fn read(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => match &mut self.code {
                Some(code) => code.push_str(&text),
                None => self.inline.push(&text),
            },
            Event::Code(code) => self.inline.push_code(&code),
            Event::Html(text) => match &mut self.html {
                Some(html) => html.push_str(&text),
                None => self.inline.push_tag(&text),
            },
            Event::InlineHtml(tag) => self.inline.push_tag(&tag),
            Event::SoftBreak => self.inline.push(" "),
            Event::HardBreak => self.inline.break_line(),
            Event::Rule => {
                self.end_paragraph();
                self.add(Block::Rule);
            }
            Event::TaskListMarker(checked) => {
                if let Some(Container::Item { done }) = self.open.last_mut().map(|open| &mut open.container) {
                    *done = Some(checked);
                }
            }
            // Their options are off.
            Event::InlineMath(text) | Event::DisplayMath(text) | Event::FootnoteReference(text) => {
                self.inline.push(&text)
            }
        }
    }
    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Emphasis => self.inline.emphasis += 1,
            Tag::Strong => self.inline.strong += 1,
            Tag::Strikethrough => self.inline.strikethrough += 1,
            Tag::Link {
                link_type: LinkType::Email,
                dest_url,
                ..
            } => self.inline.start_link(format!("mailto:{dest_url}")),
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => self.inline.start_link(dest_url.to_string()),
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.rows.push(Vec::new());
                }
            }
            Tag::TableCell => {}
            // The others are blocks, which end the text of a list's item that isn't in a paragraph of its own.
            _ => {
                self.end_paragraph();
                self.start_block(tag);
            }
        }
    }
    fn start_block(&mut self, tag: Tag) {
        match tag {
            // The items of a list with space between them have their text in paragraphs.
            Tag::Paragraph => {
                if let [.., list, item] = &mut self.open[..]
                    && let (Container::List { spaced, .. }, Container::Item { .. }) =
                        (&mut list.container, &item.container)
                {
                    *spaced = true;
                }
            }
            Tag::CodeBlock(_) => self.code = Some(String::new()),
            Tag::HtmlBlock => self.html = Some(String::new()),
            Tag::BlockQuote(_) => self.open(Container::Quote),
            Tag::List(start) => self.open(Container::List {
                start,
                spaced: false,
                items: Vec::new(),
            }),
            Tag::Item => self.open(Container::Item { done: None }),
            Tag::Table(columns) => {
                let align = |alignment| match alignment {
                    Alignment::None | Alignment::Left => TextAlign::Start,
                    Alignment::Center => TextAlign::Center,
                    Alignment::Right => TextAlign::End,
                };
                self.table = Some(Table {
                    columns: columns.into_iter().map(align).collect(),
                    rows: Vec::new(),
                });
            }
            _ => {}
        }
    }
    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.inline.emphasis -= 1,
            TagEnd::Strong => self.inline.strong -= 1,
            TagEnd::Strikethrough => self.inline.strikethrough -= 1,
            TagEnd::Link | TagEnd::Image => self.inline.end_link(),
            TagEnd::Heading(level) => {
                let spans = self.inline.take();
                if !spans.is_empty() {
                    self.add(Block::Heading(heading_level(level), spans));
                }
            }
            TagEnd::CodeBlock => {
                if let Some(code) = self.code.take() {
                    self.add(Block::Code(expand_tabs(code.strip_suffix('\n').unwrap_or(&code))));
                }
            }
            TagEnd::HtmlBlock => {
                if let Some(html) = self.html.take() {
                    self.inline.push(plain_html(&html).trim());
                    self.end_paragraph();
                }
            }
            TagEnd::TableCell => {
                let spans = self.inline.take();
                if let Some(row) = self.table.as_mut().and_then(|table| table.rows.last_mut()) {
                    row.push(spans);
                }
            }
            TagEnd::Table => {
                if let Some(mut table) = self.table.take() {
                    let columns = table.columns.len();
                    table.rows.iter_mut().for_each(|row| row.resize(columns, Vec::new()));
                    self.add(Block::Table(table));
                }
            }
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item => {
                self.end_paragraph();
                self.close();
            }
            _ => self.end_paragraph(),
        }
    }
    /// Adds the text read so far as a paragraph, if there is any.
    fn end_paragraph(&mut self) {
        let spans = self.inline.take();
        if !spans.is_empty() {
            self.add(Block::Paragraph(spans));
        }
    }
    fn add(&mut self, block: Block) {
        if let Some(open) = self.open.last_mut() {
            open.blocks.push(block);
        }
    }
    fn open(&mut self, container: Container) {
        let around = self.open.last().map_or(0, |open| open.depth);
        let depth = match container {
            Container::Quote | Container::List { .. } => around + 1,
            Container::Text | Container::Item { .. } => around,
        };
        self.open.push(Open::new(container, depth));
    }
    /// Ends the innermost container, and adds it to the one around it.
    fn close(&mut self) {
        // The whole text stays open.
        if self.open.len() < 2 {
            return;
        }
        let (Some(open), Some(around)) = (self.open.pop(), self.open.last_mut()) else {
            return;
        };
        let Open {
            container,
            depth,
            blocks,
        } = open;
        let too_deep = depth > MAX_DEPTH;
        match container {
            Container::Text => {}
            Container::Quote if too_deep => around.append(blocks),
            Container::Quote if blocks.is_empty() => {}
            Container::Quote => around.blocks.push(Block::Quote(blocks)),
            Container::Item { done } => {
                if let Container::List { spaced, items, .. } = &mut around.container {
                    *spaced |= blocks
                        .iter()
                        .any(|block| !matches!(block, Block::Paragraph(_) | Block::List(_)));
                    items.push(Item { done, blocks });
                }
            }
            Container::List { items, .. } if too_deep => {
                around.append(items.into_iter().flat_map(|item| item.blocks).collect());
            }
            Container::List { start, spaced, items } => around.blocks.push(Block::List(List { start, spaced, items })),
        }
    }
}

/// `code` with spaces up to the next tab stop in place of each tab, for which `frit` has no glyph.
fn expand_tabs(code: &str) -> String {
    let mut expanded = String::with_capacity(code.len());
    let mut column = 0;
    for c in code.chars() {
        match c {
            '\t' => {
                let width = TAB_WIDTH - column % TAB_WIDTH;
                expanded.extend(std::iter::repeat_n(' ', width));
                column += width;
            }
            _ => {
                expanded.push(c);
                column = if c == '\n' { 0 } else { column + 1 };
            }
        }
    }
    expanded
}

fn heading_level(level: pulldown_cmark::HeadingLevel) -> HeadingLevel {
    use pulldown_cmark::HeadingLevel as Level;
    match level {
        Level::H1 => HeadingLevel::H1,
        Level::H2 => HeadingLevel::H2,
        Level::H3 => HeadingLevel::H3,
        Level::H4 => HeadingLevel::H4,
        Level::H5 => HeadingLevel::H5,
        Level::H6 => HeadingLevel::H6,
    }
}

/// Text in one style.
struct Piece {
    text: String,
    style: SpanStyle,
    /// The index of the link it is in.
    link: Option<usize>,
}

/// The text of a paragraph, a heading or a cell, while it is read.
#[derive(Default)]
struct Inline {
    pieces: Vec<Piece>,
    /// Where each link leads.
    targets: Vec<String>,
    /// For each link and image that is open, where it leads, and how many bytes of text came before it.
    links: Vec<(String, usize)>,
    /// How many of each are open.
    emphasis: usize,
    strong: usize,
    strikethrough: usize,
    /// The bytes of text so far.
    length: usize,
    /// Whether the text is at the start of a line, where spaces are left out.
    line_start: bool,
}

impl Inline {
    fn style(&self) -> SpanStyle {
        SpanStyle {
            weight: (self.strong > 0).then_some(STRONG),
            italic: self.emphasis > 0,
            strikethrough: self.strikethrough > 0,
            ..Default::default()
        }
    }
    fn push(&mut self, text: &str) {
        let text = if self.line_start { text.trim_start() } else { text };
        self.push_styled(text, self.style());
    }
    fn push_code(&mut self, code: &str) {
        self.push_styled(
            code,
            SpanStyle {
                code: true,
                ..self.style()
            },
        );
    }
    fn push_styled(&mut self, text: &str, style: SpanStyle) {
        // See `expand_tabs`.
        let text = &text.replace('\t', " ");
        if text.is_empty() {
            return;
        }
        self.line_start = false;
        self.length += text.len();
        // A link in a link, such as an image that is one, is part of the outer one.
        let link = (!self.links.is_empty()).then(|| self.targets.len() - 1);
        match self.pieces.last_mut() {
            // The parser splits text at every character that could have meant something.
            Some(last) if last.style == style && last.link == link => last.text.push_str(text),
            _ => self.pieces.push(Piece {
                text: text.to_string(),
                style,
                link,
            }),
        }
    }
    /// HTML isn't shown as what it stands for, but as it is written: what looks like a tag is often something else,
    /// such as the type in `Vec<T>`. But a comment isn't there to be read, and `<br>` is how cells have several lines.
    fn push_tag(&mut self, tag: &str) {
        if is_line_break(tag) {
            self.break_line();
        } else if !tag.starts_with("<!--") {
            self.push(tag);
        }
    }
    fn break_line(&mut self) {
        self.trim_end();
        self.push_styled("\n", self.style());
        self.line_start = true;
    }
    /// Removes the space at the end, but not from code.
    fn trim_end(&mut self) {
        while let Some(last) = self.pieces.last_mut().filter(|last| !last.style.code) {
            last.text.truncate(last.text.trim_end().len());
            if !last.text.is_empty() {
                break;
            }
            self.pieces.pop();
        }
    }
    fn start_link(&mut self, target: String) {
        if self.links.is_empty() {
            self.targets.push(target.clone());
        }
        self.links.push((target, self.length));
    }
    fn end_link(&mut self) {
        // One without text, such as an image that doesn't say what it shows, shows where it leads.
        if let Some((target, length)) = self.links.last()
            && *length == self.length
        {
            self.push(&target.clone());
        }
        self.links.pop();
    }
    /// The text, which starts again empty.
    fn take(&mut self) -> Spans {
        self.trim_end();
        let Inline { pieces, targets, .. } = std::mem::take(self);
        let mut spans = Spans::new();
        let mut pieces = pieces.into_iter().peekable();
        while let Some(piece) = pieces.next() {
            match piece.link {
                Some(link) => {
                    let mut parts = vec![(piece.text, piece.style)];
                    while let Some(next) = pieces.next_if(|next| next.link == Some(link)) {
                        parts.push((next.text, next.style));
                    }
                    spans.push(Span::rich_link(parts, targets[link].clone()));
                }
                None if piece.style.code => spans.push(Span::styled(piece.text, piece.style)),
                None => push_with_addresses(&mut spans, &piece.text, piece.style),
            }
        }
        spans
    }
}

/// Adds `text` to `spans`, with the web addresses in it as links.
fn push_with_addresses(spans: &mut Spans, mut text: &str, style: SpanStyle) {
    while let Some(range) = find_address(text) {
        let address = &text[range.clone()];
        if range.start > 0 {
            spans.push(Span::styled(&text[..range.start], style));
        }
        spans.push(Span::rich_link([(address, style)], address.to_string()));
        text = &text[range.end..];
    }
    if !text.is_empty() {
        spans.push(Span::styled(text, style));
    }
}

/// Where the first web address in `text` is. It ends at a space or a quote, and without the punctuation of the sentence
/// it is in.
fn find_address(text: &str) -> Option<Range<usize>> {
    let mut from = 0;
    while let Some(found) = text[from..].find("http") {
        let start = from + found;
        from = start + "http".len();
        let rest = &text[start..];
        let Some(scheme) = ["https://", "http://"]
            .into_iter()
            .find(|scheme| rest.starts_with(scheme))
        else {
            continue;
        };
        if text[..start].ends_with(char::is_alphanumeric) {
            continue;
        }
        // A closing bracket is part of the address if the opening one is.
        let (mut round, mut square) = (0, 0);
        let end = rest.find(|c: char| {
            match c {
                '(' => round += 1,
                ')' => round -= 1,
                '[' => square += 1,
                ']' => square -= 1,
                _ => {}
            }
            round < 0 || square < 0 || c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '`')
        });
        let address =
            rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', ',', ':', ';', '!', '?', '\'', '*', '_', '~']);
        if address.len() > scheme.len() {
            return Some(start..start + address.len());
        }
    }
    None
}

/// Whether `tag` is `<br>`, in any of the ways to write it.
fn is_line_break(tag: &str) -> bool {
    let name = tag.strip_prefix('<').and_then(|tag| tag.strip_suffix('>'));
    name.is_some_and(|name| name.trim_end_matches('/').trim().eq_ignore_ascii_case("br"))
}

/// A block of HTML as it is shown: as it is written, but for comments and `<br>` (see [`Inline::push_tag`]).
fn plain_html(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            // One that hasn't ended goes on to the end.
            rest = comment.find("-->").map_or("", |end| &comment[end + "-->".len()..]);
            continue;
        }
        let end = rest.find('>').map_or(rest.len(), |end| end + 1);
        let tag = &rest[..end];
        text.push_str(if is_line_break(tag) { "\n" } else { tag });
        rest = &rest[end..];
    }
    text.push_str(rest);
    text
}
