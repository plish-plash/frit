//! Text described to assistive technology as AccessKit's text runs, which screen readers read by character, word and
//! line, and place the selection in.

use std::ops::Range;

use frit_theme::TextBrush;
use parley::{Affinity, Cursor, Layout};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    PhysicalPoint, PhysicalRect, PhysicalSize,
    accessibility::{
        AccessibilityContext,
        accesskit::{Node as AccessNode, Role},
    },
};

/// A line of text as it is shown, or the part of one that is in a range.
pub(crate) struct TextRun {
    /// The bytes of the text in the run. The runs cover the range in order, and a line ending with a newline includes
    /// it.
    pub range: Range<usize>,
    /// The line the run is on.
    pub line: usize,
    value: String,
    /// The length in bytes of each character (grapheme), including the newline.
    lengths: Vec<u8>,
    /// Where each character starts and how wide it is, relative to the start of the run.
    positions: Vec<f32>,
    widths: Vec<f32>,
    /// The characters that start words.
    word_starts: Vec<u8>,
    /// The run's rectangle, relative to the text's top left corner.
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl TextRun {
    /// The node for the run, of text whose top left corner is at `origin` in layout coordinates.
    pub fn access_node(&self, origin: (f32, f32), context: &AccessibilityContext) -> AccessNode {
        let mut node = AccessNode::new(Role::TextRun);
        let bounds = PhysicalRect::new(
            PhysicalPoint::new(
                (origin.0 + self.left).floor() as i32,
                (origin.1 + self.top).floor() as i32,
            ),
            PhysicalSize::new(self.width.ceil() as i32, self.height.ceil() as i32),
        );
        node.set_bounds(context.bounds(bounds));
        node.set_value(self.value.as_str());
        node.set_character_lengths(self.lengths.clone());
        node.set_character_positions(self.positions.clone());
        node.set_character_widths(self.widths.clone());
        node.set_word_starts(self.word_starts.clone());
        node
    }
    /// Ends the run with a newline that isn't in the text, for the last line of a paragraph with others after it.
    pub fn end_paragraph(&mut self) {
        self.value.push('\n');
        self.lengths.push(1);
        self.positions.push(self.width);
        self.widths.push(0.0);
    }
    /// The byte of the text where the character at `character` starts, or the end of the run.
    pub fn index_of(&self, character: usize) -> usize {
        let bytes: usize = self.lengths.iter().take(character).map(|length| *length as usize).sum();
        (self.range.start + bytes).min(self.range.end)
    }
}

/// The part of `text`, laid out as `layout`, that is in `range`, as runs in order, one for each line it is on.
pub(crate) fn text_runs(layout: &Layout<TextBrush>, text: &str, range: Range<usize>) -> Vec<TextRun> {
    let whole = range == (0..text.len());
    let mut runs = Vec::new();
    for (index, line) in layout.lines().enumerate() {
        let line_range = line.text_range();
        let part = line_range.start.max(range.start)..line_range.end.min(range.end);
        // An empty line is a run of its own, but a line with none of the range in it isn't.
        if part.start > part.end || (part.is_empty() && !whole) {
            continue;
        }
        let metrics = line.metrics();
        let line_end = metrics.offset + metrics.advance;
        let x_at = |index: usize| {
            Cursor::from_byte_index(layout, index, Affinity::Downstream)
                .geometry(layout, 0.0)
                .x0 as f32
        };
        let left = if part.start == line_range.start {
            metrics.offset
        } else {
            x_at(part.start)
        };
        let right = if part.end == line_range.end {
            line_end
        } else {
            x_at(part.end)
        };
        let (left, right) = (left.min(right), left.max(right));
        let value = text[part.clone()].to_string();
        let mut lengths = Vec::new();
        let mut positions = Vec::new();
        let mut word_starts = Vec::new();
        let mut offset = part.start;
        // The start of a line starts a word without saying so.
        let mut previous_space = text[line_range.start..part.start].ends_with(char::is_whitespace);
        for (character, grapheme) in value.graphemes(true).enumerate() {
            let is_space = grapheme.chars().all(char::is_whitespace);
            if !is_space
                && previous_space
                && let Ok(character) = u8::try_from(character)
            {
                word_starts.push(character);
            }
            previous_space = is_space;
            lengths.push(grapheme.len().min(u8::MAX as usize) as u8);
            let x = if grapheme.contains('\n') { right } else { x_at(offset) };
            positions.push(x - left);
            offset += grapheme.len();
        }
        let widths = (0..positions.len())
            .map(|i| {
                let next = positions.get(i + 1).copied().unwrap_or(right - left);
                (next - positions[i]).max(0.0)
            })
            .collect();
        runs.push(TextRun {
            range: part,
            line: index,
            value,
            lengths,
            positions,
            widths,
            word_starts,
            left,
            top: metrics.block_min_coord,
            width: right - left,
            height: metrics.block_max_coord - metrics.block_min_coord,
        });
    }
    runs
}

/// The run and the character in it where the byte `index` of the text is: the last run that starts at or before it,
/// so that where a line wraps or after a newline, it is the start of the next run.
pub(crate) fn position_in_runs<'r>(
    runs: impl DoubleEndedIterator<Item = &'r TextRun> + ExactSizeIterator,
    index: usize,
) -> Option<(usize, usize)> {
    let (run_index, run) = (runs.enumerate())
        .rev()
        .find(|(_, run)| run.range.start <= index && index <= run.range.end)?;
    let mut bytes = run.range.start;
    let mut character = 0;
    for length in &run.lengths {
        if bytes >= index {
            break;
        }
        bytes += *length as usize;
        character += 1;
    }
    Some((run_index, character))
}
