//! How a widget tells of the text it holds: [`AccessText`], its lines and
//! selection, and the helpers that make them ([`access_word_starts`],
//! [`AccessMask`]).
//!
//! A widget speaks in what it knows, visual lines and byte offsets. What a
//! client needs beyond that (runs with ids, places on the window) is made of it
//! in `access/runs.rs`.
//!
//! The rules a text keeps are in the docs of [`AccessText`], and checked there.

use crate::geometry::{Point, Rect};
use crate::widgets::text_caret_navigation::next_token;
use std::ops::Range;
use std::rc::Rc;

/// The longest text, in bytes, a widget should report whole. Of a longer one it
/// reports the lines around what is in view, up to this much, and says so with
/// [`with_partial`](AccessText::with_partial).
///
/// Chosen so that a frame stays well inside its 10 ms while a screen reader
/// listens. With 100 KB in lines of 80 characters, a typed letter costs about
/// 1 ms here and in AccessKit and scrolling 1 to 3 ms, and each question a
/// screen reader asks about the caret some 0.05 to 0.2 ms; all of it grows with
/// the text, and at 1 MB a typed letter takes over 10 ms. Making the lines is
/// the widget's own cost on top. `cost_of_a_text` in agg-gui-shell's
/// accessibility tests measures it.
pub const ACCESS_TEXT_LIMIT: usize = 100_000;

/// Most characters a run holds: AccessKit counts them, and its word starts, in
/// a `u8`.
pub(super) const MAX_RUN: usize = 255;

/// The text a widget holds and what of it is selected.
///
/// Asked for after every painted frame while a client listens, the blinks of a
/// caret included. So keep the lines, and make them again only when the text,
/// its wrapping, its font or its masking changed; an unchanged `Rc` costs
/// nothing here. For scrolling there is [`offset`](Self::offset).
///
/// One that breaks these rules is not reported:
/// - its lines join to exactly the text reported, without a gap or an overlap.
///   So a line holds the spaces a wrap hides, and its `'\n'` if it ends in one;
/// - an empty text is one empty line, and a text that ends in `'\n'` has an
///   empty last line. No other line is empty;
/// - one character is one place the caret can stop at: one code point.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessText {
    /// The visual lines, top to bottom.
    pub lines: Rc<[AccessTextLine]>,
    /// What is selected, or where the caret is.
    pub selection: Option<AccessTextSelection>,
    /// Added to the bounds of every line: where the text is scrolled to, so
    /// that scrolling leaves the lines as they are.
    pub offset: Point,
    /// The lines are only a part of the widget's text. A client can't replace
    /// the text then, as it would wipe out what it was not told of.
    pub partial: bool,
}

impl AccessText {
    pub fn new(lines: Rc<[AccessTextLine]>) -> Self {
        Self {
            lines,
            selection: None,
            offset: Point::new(0.0, 0.0),
            partial: false,
        }
    }

    /// Say where the selection was started and where the caret is, as byte
    /// offsets in the widget's text; the same offset twice is a caret alone.
    /// In a [`partial`](Self::partial) text an end outside the part counts as
    /// the nearer end of the part.
    pub fn with_selection(mut self, anchor: usize, caret: usize) -> Self {
        self.selection = Some(AccessTextSelection { anchor, caret });
        self
    }

    /// See [`offset`](Self::offset).
    pub fn with_offset(mut self, x: f64, y: f64) -> Self {
        self.offset = Point::new(x, y);
        self
    }

    /// See [`partial`](Self::partial).
    pub fn with_partial(mut self, partial: bool) -> Self {
        self.partial = partial;
        self
    }
}

/// A selection in a widget's text, as byte offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessTextSelection {
    /// The end that stays when the selection is extended.
    pub anchor: usize,
    /// The end the caret is at.
    pub caret: usize,
}

/// One visual line of a text. A clone shares its contents.
#[derive(Clone, Debug)]
pub struct AccessTextLine {
    start: usize,
    bounds: Rect,
    pub(super) contents: Rc<LineContents>,
}

/// What of a line does not depend on where it is.
#[derive(Debug, PartialEq)]
pub(super) struct LineContents {
    pub text: Box<str>,
    /// The x of every character boundary, from the line's left edge.
    pub boundaries: Vec<f64>,
    /// The characters words start at.
    pub word_starts: Vec<usize>,
    /// Where each run of it starts.
    pub parts: Vec<Part>,
    /// Every character is the mask.
    pub masked: bool,
    /// What makes the line useless; says nothing of its text.
    pub problem: Option<&'static str>,
}

/// The start of a run in its line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    pub byte: usize,
    pub character: usize,
}

impl AccessTextLine {
    /// The line that is `range` (in bytes) of the widget's `text`.
    ///
    /// `bounds` is in the widget's space (Y-up), before
    /// [`AccessText::offset`]. `boundaries` holds the x of every character
    /// boundary, both ends included, measured from the line's left edge: one
    /// more than the line has characters, its `'\n'` and hidden spaces among
    /// them. `word_starts` may be those of the whole text
    /// ([`access_word_starts`]); the line takes its own.
    ///
    /// For a masked text, pass the [masked](AccessMask::text) one here and the
    /// range in it, with no word starts.
    pub fn new(
        text: &str,
        range: Range<usize>,
        bounds: Rect,
        boundaries: Vec<f64>,
        word_starts: &[usize],
    ) -> Self {
        let start = range.start;
        let line = text.get(range);
        let mut problem = line
            .is_none()
            .then_some("a line's range is not in the text");
        let line = line.unwrap_or_default();
        let first_word = word_starts.partition_point(|&at| at < start);
        let mut words = word_starts[first_word..].iter().peekable();
        let mut parts = vec![Part {
            byte: 0,
            character: 0,
        }];
        let mut characters = 0;
        let mut masked = true;
        let mut own_words = Vec::new();
        for (byte, c) in line.char_indices() {
            if characters > 0 && characters % MAX_RUN == 0 {
                parts.push(Part {
                    byte,
                    character: characters,
                });
            }
            while words.next_if(|&&at| at < start + byte).is_some() {}
            if words.next_if(|&&at| at == start + byte).is_some() {
                own_words.push(characters);
            }
            masked &= c == AccessMask::CHARACTER;
            if c == '\n' && byte + 1 != line.len() {
                problem = Some("a line goes on after its line break");
            }
            characters += 1;
        }
        if boundaries.len() != characters + 1 {
            problem = Some("a line has not one boundary more than characters");
        } else if !boundaries.iter().all(|x| x.is_finite()) {
            problem = Some("a character boundary is not a number");
        }
        Self {
            start,
            bounds,
            contents: Rc::new(LineContents {
                text: line.into(),
                boundaries,
                word_starts: own_words,
                parts,
                masked,
                problem,
            }),
        }
    }

    /// This line at another place of the text and the widget: what an edit
    /// makes of the lines below it. Its text and what was measured of it are
    /// shared.
    pub fn moved_to(&self, start: usize, bounds: Rect) -> Self {
        Self {
            start,
            bounds,
            contents: Rc::clone(&self.contents),
        }
    }

    pub fn text(&self) -> &str {
        &self.contents.text
    }

    /// Where the line is in the widget's text, in bytes.
    pub fn range(&self) -> Range<usize> {
        self.start..self.start + self.contents.text.len()
    }

    /// Where the line is in the widget, before [`AccessText::offset`].
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
}

impl PartialEq for AccessTextLine {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start
            && self.bounds == other.bounds
            && (Rc::ptr_eq(&self.contents, &other.contents) || self.contents == other.contents)
    }
}

/// Where words start in `part` of `text`, as byte offsets in `text`: wherever
/// Ctrl+Right (Option+Right on a Mac) stops, so a screen reader's word commands
/// and the editor's agree.
///
/// The rule looks at what is before the part, so a word a wrap broke, or one
/// that a part cuts, does not start again. Reads `text` from the start of the
/// paragraph the part begins in. A `part` that is not one of `text` holds no
/// words.
pub fn access_word_starts(text: &str, part: Range<usize>) -> Vec<usize> {
    if text.get(part.clone()).is_none() {
        return Vec::new();
    }
    // Every line break is a stop, so the stops can be counted from any.
    let from = text[..part.start].rfind('\n').unwrap_or(0);
    let characters: Vec<char> = text[from..part.end].chars().collect();
    let mut starts = Vec::new();
    let (mut character, mut byte) = (0, from);
    while character < characters.len() {
        if byte >= part.start {
            starts.push(byte);
        }
        let next = next_token(&characters, character);
        let passed = &characters[character..next];
        byte += passed.iter().map(|c| c.len_utf8()).sum::<usize>();
        character = next;
    }
    starts
}

/// A secret as it is reported: every character a bullet. A password field
/// builds its lines of [`text`](Self::text), and takes each offset between its
/// own text and that one through here, both ways.
///
/// ```
/// use agg_gui::AccessMask;
///
/// let secret = "añ1";
/// assert_eq!(AccessMask::text(secret), "•••");
/// // The caret after the "ñ" is after the second bullet, and back.
/// let reported = AccessMask::offset(secret, 3);
/// assert_eq!(reported, "••".len());
/// assert_eq!(AccessMask::own_offset(secret, reported), 3);
/// ```
pub struct AccessMask;

impl AccessMask {
    /// What stands for each character.
    pub const CHARACTER: char = '•';

    /// `secret` masked, line breaks too.
    pub fn text(secret: &str) -> String {
        secret.chars().map(|_| Self::CHARACTER).collect()
    }

    /// Where the byte offset `own` of `secret` is in the masked text. Inside a
    /// character it counts as before it, past the end as the end.
    pub fn offset(secret: &str, own: usize) -> usize {
        let before = secret
            .char_indices()
            .take_while(|(at, c)| at + c.len_utf8() <= own)
            .count();
        before * Self::CHARACTER.len_utf8()
    }

    /// Which byte offset of `secret` the offset `masked` of its masked text
    /// stands for; always a character boundary of `secret`, the end for an
    /// offset past it.
    pub fn own_offset(secret: &str, masked: usize) -> usize {
        secret
            .char_indices()
            .nth(masked / Self::CHARACTER.len_utf8())
            .map_or(secret.len(), |(at, _)| at)
    }
}
