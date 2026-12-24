//! Markdown for [`frit`]: a widget that shows a text written in it, such as a message, an answer that arrives word by
//! word, a page of help or a file.
//!
//! ```no_run
//! use frit::*;
//! use frit_markdown::{Markdown, MarkdownExt};
//!
//! struct Notes {
//!     text: String,
//! }
//!
//! fn build_gui(gui: &mut Gui) -> NodeId {
//!     let markdown = Markdown::builder("").build(gui, |_, address| println!("open {address}"));
//!     markdown.follow(gui, |notes: &Notes| notes.text.clone());
//!     // The document lets the user select the text and copy it.
//!     let document = Document::builder("Notes").child(markdown).build(gui);
//!     ScrollArea::builder()
//!         .child(document)
//!         .vertical_scroll()
//!         .build(gui)
//!         .into()
//! }
//! ```
//!
//! # What it shows
//!
//! [CommonMark](https://commonmark.org) with the tables, strikethrough, task lists and bare web addresses of GitHub's
//! Markdown, all made of `frit`'s own widgets, so the theme draws it as it draws any other text. Where a text isn't
//! only text:
//!
//! - **HTML** is shown as it is written, since what looks like a tag in a message is often something else, such as the
//!   type in `Vec<T>`. But comments are left out, and `<br>` breaks the line.
//! - **Images** aren't loaded. Each is shown as a link to it, with the text that says what it shows.
//! - **Metadata** at the start of a file, between two lines of `---`, is shown as code.
//!
//! Code isn't colored, and footnotes and formulas aren't known. A link to a section of the same text (`#section`) goes
//! to the handler like any other, which can go there with [`reveal_section`](MarkdownExt::reveal_section).
//!
//! # Text from others
//!
//! Nothing in a text is loaded or run, and none of its links is opened unless the user does. The app decides what
//! opening one means, and gets the address as it is written: it can be relative, or have any scheme, so open only those
//! you mean to, such as `https:`.
//!
//! All of a text is built and laid out, seen or not, which is fine for a long page, but not for a book: 80 KB take
//! about 50 ms to show, and 4 ms for each change. Many texts, such as the messages of a conversation, go in a [`Feed`],
//! which builds only those near the view.

#![warn(missing_docs)]

mod parse;
mod section;
mod show;
#[cfg(test)]
mod tests;

use std::cell::RefCell;

use frit::*;

use crate::show::{Blocks, Links};

/// A text written in Markdown. See the [crate's docs](crate) for what it shows.
///
/// Put it in a [`Document`], alone or with others, for the user to select and copy the text, as is told there. The
/// marks of lists aren't part of what is copied, and the cells of a table are separated by tabs.
///
/// The text can be replaced at any time with [`set_text`](MarkdownExt::set_text), also by one that has only a little
/// more at its end, over and over: what stays the same isn't touched. Create one with [`Markdown::builder`].
pub struct Markdown {
    // In cells, so that setting the text that is shown already doesn't ask for a frame.
    text: RefCell<String>,
    blocks: RefCell<Blocks>,
    on_open: EventFn<String, Markdown>,
}

impl Markdown {
    /// A builder for `text`.
    pub fn builder(text: &str) -> MarkdownBuilder {
        MarkdownBuilder {
            node: NodeBuilder::new()
                .modify_style(|style| style.direction = Direction::Column)
                .metric_style(MetricStyle::new().gap(MetricRole::SPACING_RELATED)),
            text: text.to_string(),
        }
    }
}
impl Widget for Markdown {
    fn draw(&mut self, _context: &mut DrawContext) {}
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for frit::WidgetId<super::Markdown> {}
}

/// The methods of a [`Markdown`]'s [`WidgetId`]. Nothing else can implement it, so a release can add to it.
pub trait MarkdownExt: sealed::Sealed {
    /// The text, as it is written. Empty if the widget has been deleted.
    fn text(&self, gui: &Gui) -> String;
    /// Shows `text` instead. What is the same in both keeps its widgets, and so what the user selected in it, and a
    /// link's focus. Does nothing if it is the text already, or if the widget has been deleted.
    fn set_text(&self, gui: &mut Gui, text: &str);
    /// Scrolls to the section named `name`, so that its heading is at the top of the scroll area around the text, or as
    /// near to it as the text after it lets it be, and returns whether there is one. That is what opening a link to a
    /// section (`#installing`, or `guide.md#installing` for one of another file) means: `name` is what follows the `#`,
    /// as it is written in the link. It works right after the text was set too, before it is shown.
    ///
    /// Sections have the names that GitHub gives them: the text of the heading in lowercase, without punctuation and
    /// with a `-` for each space, and with `-1`, `-2` and so on after it if headings before it have the same one.
    ///
    /// ```no_run
    /// # use frit::*;
    /// # use frit_markdown::{Markdown, MarkdownExt};
    /// # fn example(gui: &mut Gui, text: &str) {
    /// let markdown = Markdown::builder(text).build(gui, |mut context, address| {
    ///     let markdown = context.widget();
    ///     if let Some(name) = address.strip_prefix('#') {
    ///         markdown.reveal_section(context.gui(), name);
    ///     }
    /// });
    /// # }
    /// ```
    fn reveal_section(&self, gui: &mut Gui, name: &str) -> bool;
    /// Shows the text that `text` makes of the app's state, from now on: see [`Gui::follow_state`].
    fn follow<A: 'static, S: AsRef<str>>(&self, gui: &mut Gui, text: impl Fn(&A) -> S + 'static);
}

impl MarkdownExt for WidgetId<Markdown> {
    fn text(&self, gui: &Gui) -> String {
        (gui.get_widget(*self)).map_or_else(String::new, |markdown| markdown.text.borrow().clone())
    }
    fn set_text(&self, gui: &mut Gui, text: &str) {
        let Some(markdown) = gui.get_widget(*self) else {
            return;
        };
        if *markdown.text.borrow() == text {
            return;
        }
        markdown.text.replace(text.to_string());
        let mut blocks = markdown.blocks.take();
        let links = Links {
            markdown: *self,
            open: markdown.on_open.clone(),
        };
        blocks.update(gui, (*self).into(), parse::parse(text), &links);
        if let Some(markdown) = gui.get_widget(*self) {
            markdown.blocks.replace(blocks);
        }
    }
    fn reveal_section(&self, gui: &mut Gui, name: &str) -> bool {
        let heading = (gui.get_widget(*self)).and_then(|markdown| {
            let headings = markdown.blocks.borrow().headings();
            let texts = headings.iter().map(|heading| heading.text(gui));
            section::find(texts, name).map(|index| headings[index])
        });
        if let Some(heading) = heading {
            gui.reveal_at_top(heading);
        }
        heading.is_some()
    }
    fn follow<A: 'static, S: AsRef<str>>(&self, gui: &mut Gui, text: impl Fn(&A) -> S + 'static) {
        let id = *self;
        gui.follow_state(id, move |gui, state| id.set_text(gui, text(state).as_ref()));
    }
}

/// Builds a [`Markdown`]. Create one with [`Markdown::builder`].
#[must_use]
pub struct MarkdownBuilder {
    node: NodeBuilder,
    text: String,
}

impl MarkdownBuilder {
    /// Creates the widget. `on_open` is called with the address of a link when the user opens it, as it is written in
    /// the text, but for an email address, which gets its `mailto:`.
    pub fn build<F>(self, gui: &mut Gui, on_open: F) -> WidgetId<Markdown>
    where
        F: Fn(EventContext<Markdown>, String) + 'static,
    {
        let markdown = Markdown {
            text: RefCell::default(),
            blocks: RefCell::default(),
            on_open: EventFn::new(on_open),
        };
        let markdown = self.node.build_widget(gui, markdown);
        markdown.set_text(gui, &self.text);
        markdown
    }
}
impl Builder for MarkdownBuilder {
    fn node_builder(&mut self) -> &mut NodeBuilder {
        &mut self.node
    }
}
