//! From the lines a widget tells of ([`AccessText`]) to what a client is told:
//! runs, each a numbered piece of one line, at its place on the window.
//!
//! A client reads a text by its runs, asks for a selection by them, and is sent
//! those that changed. So a run keeps its id over an edit: the runs before and
//! after the edit are known by their text, and those between take over the old
//! ids in order. (Of a long text only a part is told; when that part moves, the
//! runs are known by their offsets.) Typing a letter then changes one run, or as many as it wraps
//! anew or moves.
//!
//! AccessKit panics on a run whose numbers do not add up, or a selection that
//! names no run. So a text that breaks the rules (`access/text.rs`) is refused
//! here, and a selection is made of these runs only.

use super::text::{AccessText, AccessTextLine, AccessTextSelection, LineContents, Part};
use super::walk::PlacedText;
use super::AccessNodeId;
use crate::geometry::{Point, Rect};
use crate::widget::paint_geometry::screen_aabb;
use crate::App;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// A piece of one line of a text, of at most 255 characters.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessTextRun {
    /// Its id, from the same numbers as the nodes'.
    pub id: AccessNodeId,
    /// What it says and how that is laid out.
    pub text: Rc<AccessRunText>,
    /// The run before it on the same line.
    pub previous_on_line: Option<AccessNodeId>,
    /// The run after it on the same line.
    pub next_on_line: Option<AccessNodeId>,
    /// Where it is, as [`AccessSnapshotNode::bounds`](super::AccessSnapshotNode::bounds)
    /// says it.
    pub bounds: Rect,
}

/// The characters of an [`AccessTextRun`]; every list but the last has one
/// entry for each.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessRunText {
    pub value: String,
    /// How many bytes of `value` each is.
    pub character_lengths: Vec<u8>,
    /// How far each starts from the run's left edge, in physical pixels.
    pub character_positions: Vec<f32>,
    /// How wide each is, in physical pixels.
    pub character_widths: Vec<f32>,
    /// The characters words start at.
    pub word_starts: Vec<u8>,
}

/// A place in a text as a client names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessTextPosition {
    pub run: AccessNodeId,
    /// The character of the run it is before; as many as the run has for its
    /// end.
    pub character: usize,
}

/// A text as a client is told of it, with its node.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessSnapshotText {
    /// Its runs in reading order; never none. The runs themselves are in
    /// [`AccessUpdate::runs`](super::AccessUpdate::runs).
    pub runs: Rc<[AccessNodeId]>,
    /// The end of the selection that stays, and the one the caret is at. A
    /// place where two runs meet is the start of the second.
    pub selection: Option<(AccessTextPosition, AccessTextPosition)>,
    /// See [`AccessText::partial`].
    pub partial: bool,
}

/// The runs of one text.
pub(super) struct TextRuns {
    /// What they were made of.
    source: Source,
    pub ids: Rc<[AccessNodeId]>,
    pub runs: Vec<Rc<AccessTextRun>>,
    /// The piece of a line each is.
    pieces: Vec<Piece>,
}

struct Source {
    lines: Rc<[AccessTextLine]>,
    secret: bool,
    partial: bool,
    place: Place,
}

/// How a widget's space, and its text's offset in it, lie on the window.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    to_screen: [f64; 6],
    offset: Point,
    /// Where the window puts a unit of root space.
    unit: Rect,
}

#[derive(Clone, Copy)]
struct Piece {
    line: usize,
    /// Its place in the line's parts.
    part: usize,
    /// Its offset in the widget's text.
    start: usize,
}

/// The runs of `text`, which is `secret` in a password field, taking ids over
/// from `old`, the same text as it was. New ids come from `next_id`. An `Err`
/// says why the text can't be told.
pub(super) fn runs_of(
    app: &App,
    text: &PlacedText,
    secret: bool,
    old: Option<&Rc<TextRuns>>,
    next_id: &mut u64,
) -> Result<Rc<TextRuns>, &'static str> {
    let AccessText {
        lines,
        offset,
        partial,
        ..
    } = &text.text;
    let m = &text.to_screen;
    let place = Place {
        to_screen: [m.sx, m.shy, m.shx, m.sy, m.tx, m.ty],
        offset: *offset,
        unit: app.access_window_rect(Rect::new(0.0, 0.0, 1.0, 1.0)),
    };
    // A text at rest, as in all but few frames.
    let same_lines = |old: &&Rc<TextRuns>| {
        let source = &old.source;
        Rc::ptr_eq(&source.lines, lines) && (source.secret, source.partial) == (secret, *partial)
    };
    if let Some(old) = old.filter(same_lines) {
        if old.source.place == place {
            return Ok(Rc::clone(old));
        }
    } else {
        check(lines, *partial, secret)?;
    }

    let mut pieces = Vec::with_capacity(lines.len());
    for (line, of) in lines.iter().enumerate() {
        for (part, at) in of.contents.parts.iter().enumerate() {
            pieces.push(Piece {
                line,
                part,
                start: of.range().start + at.byte,
            });
        }
    }
    let taken = old.map_or_else(Vec::new, |old| take_over(old, lines, &pieces));
    let taken = |at: usize| taken.get(at).copied().flatten().zip(old);
    let ids: Vec<AccessNodeId> = (0..pieces.len())
        .map(|at| match taken(at) {
            Some((was, old)) => old.ids[was],
            None => {
                *next_id += 1;
                AccessNodeId(*next_id - 1)
            }
        })
        .collect();

    // A physical pixel for each unit along the text.
    let scale = m.sx.hypot(m.shy) * place.unit.width;
    let runs = pieces.iter().enumerate().map(|(at, piece)| {
        let line = &lines[piece.line];
        let was = taken(at).map(|(was, old)| (old, was));
        // What was laid out from the same line stands.
        let kept = was.filter(|(old, was)| {
            let (source, from) = (&old.source, old.pieces[*was]);
            from.part == piece.part
                && Rc::ptr_eq(&source.lines[from.line].contents, &line.contents)
                && (source.secret, source.place.scale()) == (secret, place.scale())
        });
        let was = was.map(|(old, was)| &old.runs[was]);
        let text = match kept {
            Some((old, was)) => Rc::clone(&old.runs[was].text),
            None => {
                let text = run_text(&line.contents, piece.part, scale, secret);
                match was {
                    Some(run) if *run.text == text => Rc::clone(&run.text),
                    _ => Rc::new(text),
                }
            }
        };
        let bounds = piece_bounds(line, piece.part);
        let bounds = Rect {
            x: bounds.x + offset.x,
            y: bounds.y + offset.y,
            ..bounds
        };
        let run = AccessTextRun {
            id: ids[at],
            text,
            previous_on_line: (piece.part > 0).then(|| ids[at - 1]),
            next_on_line: (piece.part + 1 < line.contents.parts.len()).then(|| ids[at + 1]),
            bounds: app.access_window_rect(screen_aabb(m, bounds)),
        };
        match was {
            Some(was) if **was == run => Rc::clone(was),
            _ => Rc::new(run),
        }
    });
    Ok(Rc::new(TextRuns {
        runs: runs.collect(),
        source: Source {
            lines: Rc::clone(lines),
            secret,
            partial: *partial,
            place,
        },
        ids: ids.into(),
        pieces,
    }))
}

impl Place {
    /// What of it sizes the text.
    fn scale(&self) -> (f64, f64, f64) {
        (self.to_screen[0], self.to_screen[1], self.unit.width)
    }
}

/// Whether `lines` keep the rules of `access/text.rs`. The answer never holds
/// any of the text, which may be a secret shown by mistake.
pub(super) fn check(
    lines: &[AccessTextLine],
    partial: bool,
    secret: bool,
) -> Result<(), &'static str> {
    let Some(last) = lines.last() else {
        return Err("a text has no line");
    };
    if let Some(problem) = lines.iter().find_map(|line| line.contents.problem) {
        return Err(problem);
    }
    let finite = |b: Rect| [b.x, b.y, b.width, b.height].iter().all(|v| v.is_finite());
    if !lines.iter().all(|line| finite(line.bounds())) {
        return Err("a line's bounds are not numbers");
    }
    if secret && !lines.iter().all(|line| line.contents.masked) {
        return Err("a password is not masked");
    }
    for pair in lines.windows(2) {
        if pair[0].range().end != pair[1].range().start {
            return Err("a line does not start where the one before it ends");
        }
        if pair[0].text().is_empty() {
            return Err("a line that is not the last is empty");
        }
    }
    if !partial && lines[0].range().start != 0 {
        return Err("the first line does not start the text");
    }
    if !partial && last.text().ends_with('\n') {
        return Err("no empty line follows the last line break");
    }
    let before = lines.len().checked_sub(2).map(|at| &lines[at]);
    if last.text().is_empty() && before.is_some_and(|line| !line.text().ends_with('\n')) {
        return Err("an empty last line follows no line break");
    }
    Ok(())
}

/// For each of the new `pieces`, the old run whose id it takes over. The order
/// stays the same, and no old run is taken twice.
fn take_over(old: &TextRuns, lines: &[AccessTextLine], pieces: &[Piece]) -> Vec<Option<usize>> {
    let same = |was: usize, now: usize| {
        let piece = pieces[now];
        old.runs[was].text.value == part_text(&lines[piece.line].contents, piece.part)
    };
    let (olds, news) = (old.runs.len(), pieces.len());
    if let Some(ahead) = moved_part(old, pieces, same) {
        let was = |now| usize::try_from(now as isize + ahead).ok();
        return (0..news)
            .map(|now| was(now).filter(|&was| was < olds))
            .collect();
    }
    let least = olds.min(news);
    let before = (0..least).take_while(|&at| same(at, at)).count();
    let after = (1..=least - before)
        .take_while(|back| same(olds - back, news - back))
        .count();
    (0..news)
        .map(|now| {
            if now >= news - after {
                Some(now + olds - news)
            } else {
                (now < olds - after).then_some(now)
            }
        })
        .collect()
}

/// How many places further on in `old` the runs of `pieces` are when both are
/// parts of one unchanged text, as after scrolling a long one: where they
/// overlap, the same runs are at the same offsets. `None` when they are not.
fn moved_part(
    old: &TextRuns,
    pieces: &[Piece],
    same: impl Fn(usize, usize) -> bool,
) -> Option<isize> {
    let find = |pieces: &[Piece], start| pieces.binary_search_by_key(&start, |p| p.start).ok();
    let (first, old_first) = (pieces.first()?.start, old.pieces.first()?.start);
    if first == old_first {
        return None;
    }
    let (was, now) = match find(&old.pieces, first) {
        Some(was) => (was, 0),
        None => (0, find(pieces, old_first)?),
    };
    let overlap = (old.pieces.len() - was).min(pieces.len() - now);
    (0..overlap)
        .all(|at| same(was + at, now + at))
        .then_some(was as isize - now as isize)
}

/// The bytes and characters of `line` that its part `part` is.
fn part_range(line: &LineContents, part: usize) -> (Range<usize>, Range<usize>) {
    let from = line.parts[part];
    let to = line.parts.get(part + 1).copied().unwrap_or(Part {
        byte: line.text.len(),
        character: line.boundaries.len() - 1,
    });
    (from.byte..to.byte, from.character..to.character)
}

fn part_text(line: &LineContents, part: usize) -> &str {
    &line.text[part_range(line, part).0]
}

fn run_text(line: &LineContents, part: usize, scale: f64, secret: bool) -> AccessRunText {
    let (bytes, characters) = part_range(line, part);
    let value = line.text[bytes].to_owned();
    let boundaries = &line.boundaries[characters.start..=characters.end];
    let left = boundaries[0];
    let word = |at: usize| line.word_starts.partition_point(|&start| start < at);
    // How long its words are is part of a secret.
    let words = match secret {
        true => &[],
        false => &line.word_starts[word(characters.start)..word(characters.end)],
    };
    AccessRunText {
        character_lengths: value.chars().map(|c| c.len_utf8() as u8).collect(),
        character_positions: boundaries[..characters.len()]
            .iter()
            .map(|x| ((x - left) * scale) as f32)
            .collect(),
        character_widths: boundaries
            .windows(2)
            .map(|pair| ((pair[1] - pair[0]).max(0.0) * scale) as f32)
            .collect(),
        word_starts: words
            .iter()
            .map(|start| (start - characters.start) as u8)
            .collect(),
        value,
    }
}

/// Where part `part` of `line` is in the widget.
fn piece_bounds(line: &AccessTextLine, part: usize) -> Rect {
    let whole = line.bounds();
    let contents = &line.contents;
    if contents.parts.len() == 1 {
        return whole;
    }
    let characters = part_range(contents, part).1;
    let left = contents.boundaries[characters.start];
    let right = contents.boundaries[characters.end];
    Rect::new(
        whole.x + left,
        whole.y,
        (right - left).max(0.0),
        whole.height,
    )
}

impl TextRuns {
    /// The first byte offset told of and the one after the last.
    fn range(&self) -> Range<usize> {
        let lines = &self.source.lines;
        let start = lines.first().map_or(0, |line| line.range().start);
        start..lines.last().map_or(start, |line| line.range().end)
    }

    /// The whole text told.
    pub fn text(&self) -> String {
        self.source.lines.iter().map(AccessTextLine::text).collect()
    }

    pub fn run(&self, id: AccessNodeId) -> Option<&AccessTextRun> {
        let at = self.ids.iter().position(|&run| run == id)?;
        Some(&self.runs[at])
    }

    /// The place of the byte `offset` of the widget's text; `None` outside the
    /// text told, or inside a character.
    pub fn position(&self, offset: usize) -> Option<AccessTextPosition> {
        let range = self.range();
        if offset < range.start || offset > range.end {
            return None;
        }
        let at = self.pieces.partition_point(|piece| piece.start <= offset);
        let at = at.checked_sub(1)?;
        let text = &self.runs[at].text;
        let into = offset - self.pieces[at].start;
        let before = text.value.get(..into)?;
        Some(AccessTextPosition {
            run: self.ids[at],
            character: before.chars().count(),
        })
    }

    /// The byte offset `position` stands for, if it is one of this text.
    pub fn offset(&self, position: AccessTextPosition) -> Option<usize> {
        let at = self.ids.iter().position(|&run| run == position.run)?;
        let lengths = &self.runs[at].text.character_lengths;
        let before = lengths.get(..position.character)?;
        Some(self.pieces[at].start + before.iter().map(|&l| usize::from(l)).sum::<usize>())
    }

    /// `selection` in runs; `None` when it is not in the text.
    pub fn selection(
        &self,
        selection: AccessTextSelection,
        partial: bool,
    ) -> Option<(AccessTextPosition, AccessTextPosition)> {
        let place = |offset: usize| {
            let range = self.range();
            let offset = match partial {
                true => offset.clamp(range.start, range.end),
                false => offset,
            };
            self.position(offset)
        };
        Some((place(selection.anchor)?, place(selection.caret)?))
    }

    /// The runs that are not as `told` has them, added to `out`.
    pub fn changes(&self, told: Option<&Rc<TextRuns>>, out: &mut Vec<AccessTextRun>) {
        let Some(told) = told else {
            out.extend(self.runs.iter().map(|run| AccessTextRun::clone(run)));
            return;
        };
        if std::ptr::eq(self, Rc::as_ptr(told)) {
            return;
        }
        // Mostly the runs are where they were in the list, or all moved on by
        // as many; the rest is looked up.
        let mut by_id: Option<HashMap<AccessNodeId, usize>> = None;
        let mut next = 0;
        for run in &self.runs {
            let was = match told.ids.get(next) {
                Some(&id) if id == run.id => Some(next),
                _ => by_id
                    .get_or_insert_with(|| told.ids.iter().copied().zip(0..).collect())
                    .get(&run.id)
                    .copied(),
            };
            if let Some(was) = was {
                next = was + 1;
                if Rc::ptr_eq(&told.runs[was], run) || told.runs[was] == *run {
                    continue;
                }
            }
            out.push(AccessTextRun::clone(run));
        }
    }
}
