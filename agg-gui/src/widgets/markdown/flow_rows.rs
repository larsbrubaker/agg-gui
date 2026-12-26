//! The rows of one paragraph, heading or list item of a `MarkdownView`:
//! `layout.rs` places its words and images from left to right in a
//! [`FlowRows`], which starts a new row when the next one has no room.
//!
//! A row breaks where the text has whitespace, or where one piece of text
//! follows another with none between them (`**bold**,`). A word wider than a
//! whole row runs past the view's edge, unless the view breaks long words
//! ([`MarkdownView::with_break_long_words`]): then it goes on over as many
//! rows as it needs, broken between characters
//! ([`broken_lines`]). Each row then holds a run of its own, with the link,
//! code shading and emphasis of the word, and a row that starts inside a word
//! says so ([`LayoutItem::Line`]'s `mid_word`), so selected and copied text has
//! no space there.

use std::ops::Range;
use std::rc::Rc;

use crate::text::{broken_lines, measure_advance_with, BreakLook, BreakOff, BrokenLine};

use super::alignment::MarkdownAlign;
use super::links::Link;
use super::matching::{self, Segment, MATCH_PAD};
use super::{InlineItem, LayoutItem, LineRun, LineStyle, MarkdownRunStyle, MarkdownView};

/// How the words of one inline text look.
#[derive(Clone, Copy)]
struct WordLook<'a> {
    line: LineStyle,
    link: &'a Option<Link>,
    code: bool,
    run: MarkdownRunStyle,
}

/// The rows of one flow, built from left to right and top to bottom.
pub(super) struct FlowRows<'a> {
    /// Where finished rows go.
    out: &'a mut Vec<LayoutItem>,
    style: LineStyle,
    indent: f64,
    quote: bool,
    /// The width a row's content has.
    avail: f64,
    /// The height of a row of text.
    line_h: f64,
    runs: Vec<LineRun>,
    /// How far the open row is filled.
    used: f64,
    /// Where its content ends: `used` minus an image's trailing gap.
    end: f64,
    height: f64,
    /// The open row starts inside a word.
    mid_word: bool,
    /// How many rows of the flow are in `out`.
    finished: usize,
    /// The widest finished row, its indent included.
    pub(super) widest: f64,
}

impl<'a> FlowRows<'a> {
    pub(super) fn new(
        out: &'a mut Vec<LayoutItem>,
        style: LineStyle,
        indent: f64,
        quote: bool,
        avail: f64,
        line_h: f64,
    ) -> Self {
        Self {
            out,
            style,
            indent,
            quote,
            avail,
            line_h,
            runs: Vec::new(),
            used: 0.0,
            end: 0.0,
            height: line_h,
            mid_word: false,
            finished: 0,
            widest: 0.0,
        }
    }

    /// Finish the open row and start the next, inside a word when `mid_word`.
    fn next_row(&mut self, mid_word: bool) {
        self.widest = self.widest.max(self.indent + self.end);
        for run in self.runs.iter_mut() {
            if let LineRun::Image {
                y_offset, height, ..
            } = run
            {
                *y_offset = (self.height - *height).max(0.0) * 0.5;
            }
        }
        self.out.push(LayoutItem::Line {
            runs: std::mem::take(&mut self.runs),
            style: self.style,
            indent: self.indent,
            quote: self.quote,
            continues: false,
            mid_word: self.mid_word,
            line_break: false,
            align: MarkdownAlign::Left,
            level: 0,
            y: 0.0,
            height: self.height,
        });
        self.used = 0.0;
        self.end = 0.0;
        self.height = self.line_h;
        self.mid_word = mid_word;
        self.finished += 1;
    }

    /// Finish the open row, an empty one too, at a line break in the text.
    pub(super) fn break_line(&mut self) {
        self.next_row(false);
        self.end_last_row_at_break(true);
    }

    fn end_last_row_at_break(&mut self, at_break: bool) {
        if let Some(LayoutItem::Line { line_break, .. }) = self.out.last_mut() {
            *line_break = at_break;
        }
    }

    /// Finish the last row.
    pub(super) fn finish(&mut self) {
        if !self.runs.is_empty() {
            self.next_row(false);
        } else if self.finished > 0 {
            // A break after the last word ends its row as the flow's end does.
            let blank =
                matches!(self.out.last(), Some(LayoutItem::Line { runs, .. }) if runs.is_empty());
            self.end_last_row_at_break(blank);
        }
    }

    /// Place an image `width` by `height`.
    pub(super) fn push_image(
        &mut self,
        (url, alt, link): (&str, &str, &Option<Link>),
        cache_idx: usize,
        (width, height): (f64, f64),
    ) {
        if self.used > 0.0 && self.used + width > self.avail {
            self.next_row(false);
        }
        self.runs.push(LineRun::Image {
            url: url.to_string(),
            alt: alt.to_string(),
            link: link.clone(),
            cache_idx,
            x: self.used,
            y_offset: (self.height - height).max(0.0) * 0.5,
            width,
            height,
        });
        self.end = self.used + width;
        self.used += width + 4.0;
        self.height = self.height.max(height);
    }

    /// Append a segment, merging it into the previous run when they look the
    /// same. A run that starts a match box never merges into the box before
    /// it, and nothing merges after a box's end, so each box keeps its own
    /// padding.
    fn push_segment(&mut self, seg: Segment, look: WordLook<'_>, seg_width: f64) {
        let x = self.used;
        self.used += seg_width;
        self.end = self.used;
        let new_lead = if seg.starts_match { MATCH_PAD } else { 0.0 };
        let new_trail = if seg.ends_match { MATCH_PAD } else { 0.0 };
        if let Some(LineRun::Text {
            text,
            width,
            link,
            code,
            style,
            highlight,
            trail,
            ..
        }) = self.runs.last_mut()
        {
            let box_edge = seg.highlight && (new_lead > 0.0 || *trail > 0.0);
            if link == look.link
                && *code == look.code
                && *style == look.run
                && *highlight == seg.highlight
                && !box_edge
            {
                text.push_str(&seg.text);
                *width += seg_width;
                *trail = new_trail;
                return;
            }
        }
        self.runs.push(LineRun::Text {
            text: seg.text,
            link: look.link.clone(),
            code: look.code,
            style: look.run,
            highlight: seg.highlight,
            lead: new_lead,
            trail: new_trail,
            x,
            width: seg_width,
        });
    }

    /// Whether the open row holds nothing but its list item's marker.
    fn holds_only_a_marker(&self) -> bool {
        match self.runs.as_slice() {
            [LineRun::Text { text, .. }] => self.indent > 0.0 && is_list_marker(text),
            _ => false,
        }
    }
}

/// Whether `text` is the marker a list item starts with: `•` or `12.`.
pub(super) fn is_list_marker(text: &str) -> bool {
    let text = text.trim();
    text == "•"
        || text
            .strip_suffix('.')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

impl MarkdownView {
    /// Show a word too wide for a row, such as a long path or address, whole:
    /// it goes on over as many rows as it needs, broken between characters,
    /// as [`Label::with_break_long_words`](crate::Label::with_break_long_words)
    /// breaks a label's. Links and inline code keep their look, their click
    /// area and their text when copied. Off by default, where such a word is
    /// cut off at the view's edge. Rows still break at spaces first. Code
    /// blocks and tables scroll sideways instead and are not affected. The
    /// label's option also lists what neither shows.
    pub fn with_break_long_words(mut self, on: bool) -> Self {
        self.set_break_long_words(on);
        self
    }

    /// Setter form of [`with_break_long_words`](Self::with_break_long_words).
    pub fn set_break_long_words(&mut self, on: bool) {
        if self.break_long_words != on {
            self.break_long_words = on;
            crate::animation::request_layout();
        }
    }

    /// Place the words of an [`InlineItem::Text`] in `rows`.
    pub(super) fn push_flow_text(&self, item: &InlineItem, rows: &mut FlowRows<'_>) {
        let InlineItem::Text {
            text,
            link,
            code,
            style,
            glue,
        } = item
        else {
            return;
        };
        let look = WordLook {
            line: rows.style,
            link,
            code: *code,
            run: *style,
        };
        // Markdig never inline-parses code, so it is never matched.
        let ranges = match self.active_matching_text() {
            Some(needle) if !*code => matching::match_ranges(text, needle),
            _ => Vec::new(),
        };
        for (wi, (offset, word)) in matching::words_with_offsets(text).into_iter().enumerate() {
            // A glued item's first word follows the previous item with no
            // space.
            let glued = *glue && wi == 0;
            let spaced = rows.used > 0.0 && !glued;
            let mut segs = Self::word_segments(word, offset, &ranges, spaced);
            let mut width = self.segments_width(&segs, look);
            if rows.used > 0.0 && rows.used + width > rows.avail {
                let alone = Self::word_segments(word, offset, &ranges, false);
                let alone_width = self.segments_width(&alone, look);
                let breaks = self.break_long_words && alone_width > rows.avail;
                // A word that has to be broken anyway goes on right after the
                // text it belongs to: its list marker, or what it is glued to.
                if !(breaks && (glued || rows.holds_only_a_marker())) {
                    rows.next_row(self.break_long_words && glued);
                    segs = alone;
                    width = alone_width;
                }
            }
            if self.break_long_words && rows.used + width > rows.avail {
                self.push_broken_word(segs, look, rows);
                continue;
            }
            for seg in segs {
                let width = self.segment_width(&seg, look);
                rows.push_segment(seg, look, width);
            }
        }
    }

    /// Place a word that has no room in a row of its own, filling each row
    /// before the next.
    fn push_broken_word(&self, segs: Vec<Segment>, look: WordLook<'_>, rows: &mut FlowRows<'_>) {
        for seg in segs {
            let width = self.segment_width(&seg, look);
            if rows.used + width <= rows.avail {
                rows.push_segment(seg, look, width);
                continue;
            }
            // What fits after the text already in the row, up to the first
            // character sequence (an emoji) that the next row may hold whole.
            let mut rest = 0;
            if rows.used > 0.0 {
                let room = rows.avail - rows.used;
                let head = &self.break_segment(&seg, look, room, BreakOff::FirstLine)[0];
                let piece = piece_of(&seg, head.range.clone());
                let width = self.padded_width(&piece, look, head.width);
                if !piece.text.trim().is_empty() && width <= room {
                    rows.push_segment(piece, look, width);
                    rest = head.range.end;
                }
            }
            // The word's leading space, when it moves to a new row whole.
            let text = &seg.text[rest..];
            let space = text.len() - text.trim_start().len();
            let tail = piece_of(&seg, rest + space..seg.text.len());
            let lines = self.break_segment(&tail, look, rows.avail, BreakOff::EveryLine);
            for line in lines.iter() {
                if rows.used > 0.0 {
                    rows.next_row(line.range.start > 0 || space == 0);
                }
                let piece = piece_of(&tail, line.range.clone());
                let width = self.padded_width(&piece, look, line.width);
                rows.push_segment(piece, look, width);
            }
        }
    }

    /// Where `seg` breaks into pieces no wider than `room`, padding included.
    fn break_segment(
        &self,
        seg: &Segment,
        look: WordLook<'_>,
        room: f64,
        break_off: BreakOff,
    ) -> Rc<[BrokenLine]> {
        let room = (room - self.padded_width(seg, look, 0.0)).max(0.0);
        let face = self.run_face(look.code, look.run);
        let drawn = BreakLook {
            font: &face,
            size: look.line.font_size(self.font_size),
            left_to_right: look.code && self.left_to_right_code,
        };
        broken_lines(drawn, &seg.text, room, break_off)
    }

    /// Width of one word segment: its text plus code or match-box padding.
    fn segment_width(&self, seg: &Segment, look: WordLook<'_>) -> f64 {
        let font_size = look.line.font_size(self.font_size);
        let face = self.run_face(look.code, look.run);
        let hints = self.text_hints(&seg.text, look.code);
        let advance = measure_advance_with(&face, &seg.text, font_size, &hints);
        self.padded_width(seg, look, advance)
    }

    /// The width of a segment whose text has `advance`.
    fn padded_width(&self, seg: &Segment, look: WordLook<'_>, advance: f64) -> f64 {
        let mut width = advance;
        if look.code {
            width += self.font_size * 0.75;
        }
        if seg.starts_match {
            width += MATCH_PAD;
        }
        if seg.ends_match {
            width += MATCH_PAD;
        }
        width
    }

    fn segments_width(&self, segs: &[Segment], look: WordLook<'_>) -> f64 {
        segs.iter().map(|seg| self.segment_width(seg, look)).sum()
    }
}

/// The part of `seg` over `range` of its text; only its ends have its box's
/// ends.
fn piece_of(seg: &Segment, range: Range<usize>) -> Segment {
    Segment {
        text: seg.text[range.clone()].to_string(),
        highlight: seg.highlight,
        starts_match: seg.starts_match && range.start == 0,
        ends_match: seg.ends_match && range.end == seg.text.len(),
    }
}
