//! What a [`TextArea`] tells a screen reader of its text and does with one's
//! requests, by real keys, clicks and paints. In `text_area/`: texts told in
//! part, and what an update costs (`large.rs`); an area that looks otherwise
//! than it did (`look.rs`); random edits (`random.rs`); requests that come at a
//! bad moment (`requests.rs`); and the suggestion list (`suggestions.rs`).

use super::menu::{click_with, desktop, key, press};
use super::*;
use crate::widgets::text_field_core::TextEditState;
use crate::{Key, Modifiers, MouseButton, Point};

mod large;
mod look;
mod random;
mod requests;
mod suggestions;

const SANS: &[u8] = include_bytes!("../../../../demo/assets/LiberationSans-Regular.ttf");

/// A font whose letters differ in width, so that lines out of view are not
/// wrapped by the area.
fn sans() -> Arc<Font> {
    Arc::new(Font::from_slice(SANS).expect("font"))
}

/// An area that fills the window.
struct Page {
    screen: Screen,
    state: Rc<RefCell<TextEditState>>,
}

/// A line a client reads.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    text: String,
    bounds: Rect,
    /// Where on the window each of its characters starts, and the last ends.
    xs: Vec<f64>,
    /// The characters its words start at.
    words: Vec<usize>,
}

impl Page {
    fn new(area: TextArea) -> Self {
        let state = area.edit_state();
        Self {
            screen: Screen::of(Box::new(area)),
            state,
        }
    }

    /// With the focus and the caret at the start.
    fn focused(area: TextArea) -> Self {
        let mut page = Self::new(area);
        page.put_caret(0);
        let id = page.id();
        assert!(page.screen.act(id, AccessAction::Focus));
        page.screen.painted_frame();
        page
    }

    /// Put the caret at `at` as the owner of the text does.
    fn put_caret(&mut self, at: usize) {
        let mut state = self.state.borrow_mut();
        (state.cursor, state.anchor) = (at, at);
    }

    fn node(&self) -> AccessSnapshotNode {
        self.screen.role(AccessRole::MultilineTextInput)
    }

    fn id(&self) -> AccessNodeId {
        self.node().id
    }

    fn area(&mut self) -> &mut TextArea {
        let root = self.screen.app.root_mut().as_any_mut();
        root.and_then(|root| root.downcast_mut()).expect("the area")
    }

    fn told(&self) -> String {
        self.screen.tree.text(self.id()).expect("a text")
    }

    /// Where in the text what is told starts.
    fn told_from(&self) -> usize {
        let node = self.screen.app.root().access_node().expect("a node");
        node.text.expect("a text").lines[0].range().start
    }

    fn runs(&self) -> Vec<AccessTextRun> {
        self.screen.tree.full().expect("updated").runs
    }

    fn lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        for run in self.runs() {
            if run.previous_on_line.is_none() {
                let (x, y) = (run.bounds.x, run.bounds.y);
                lines.push(Line {
                    text: String::new(),
                    bounds: Rect::new(x, y, 0.0, run.bounds.height),
                    xs: vec![x],
                    words: Vec::new(),
                });
            }
            let line = lines.last_mut().expect("a first run");
            let before = line.text.chars().count();
            let starts = run.text.word_starts.iter();
            line.words
                .extend(starts.map(|&at| before + usize::from(at)));
            let ends = run.text.character_positions.iter();
            let ends = ends.zip(&run.text.character_widths);
            line.xs
                .extend(ends.map(|(at, width)| run.bounds.x + f64::from(at + width)));
            line.text += &run.text.value;
            line.bounds.width = run.bounds.x + run.bounds.width - line.bounds.x;
        }
        lines
    }

    fn texts(&self) -> Vec<String> {
        self.lines().into_iter().map(|line| line.text).collect()
    }

    /// The line and character a client is told the caret is at.
    fn caret(&self) -> (usize, usize) {
        let (_, caret) = self.node().text.expect("a text").selection.expect("one");
        let mut line = 0;
        let mut before = 0;
        for (at, run) in self.runs().iter().enumerate() {
            match run.previous_on_line {
                None => (line, before) = (line + usize::from(at > 0), 0),
                Some(_) => before += 255,
            }
            if run.id == caret.run {
                return (line, before + caret.character);
            }
        }
        panic!("the caret is in no run");
    }

    /// The selection told, as byte offsets in the text told.
    fn selection(&self) -> (usize, usize) {
        let (anchor, caret) = self.node().text.expect("a text").selection.expect("one");
        let runs = self.runs();
        let offset = |place: AccessTextPosition| {
            let mut offset = 0;
            for run in &runs {
                if run.id == place.run {
                    let into = run.text.character_lengths[..place.character].iter();
                    return offset + into.map(|&l| usize::from(l)).sum::<usize>();
                }
                offset += run.text.value.len();
            }
            panic!("a place in no run");
        };
        (offset(anchor), offset(caret))
    }

    fn key(&mut self, k: Key) {
        key(&mut self.screen, k);
    }

    fn chord(&mut self, k: Key, modifiers: Modifiers) {
        self.screen.app.on_key_down(k, modifiers);
        self.screen.painted_frame();
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.key(Key::Char(c));
        }
    }

    fn ask(&mut self, action: AccessAction) -> bool {
        let id = self.id();
        self.screen.act(id, action)
    }

    fn select(&mut self, anchor: usize, caret: usize) -> bool {
        self.ask(AccessAction::SetTextSelection { anchor, caret })
    }

    fn set(&mut self, text: &str) -> bool {
        self.ask(AccessAction::SetText(text.to_owned()))
    }

    fn text(&self) -> String {
        self.state.borrow().text.clone()
    }

    /// Draw a frame and return what a client is sent for it.
    fn next(&mut self) -> AccessUpdate {
        let mut pixels = crate::Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
        self.screen.app.layout(VIEW);
        self.screen.app.paint(&mut crate::GfxCtx::new(&mut pixels));
        self.screen.tree.update(&self.screen.app, "Test")
    }
}

fn area(text: &str) -> TextArea {
    TextArea::new(font()).with_text(text)
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    meta: false,
};

const LONG_WORDS: &str = "The quick brown fox jumps over the lazy dog, and then it sleeps in \
                          the warm sun until the evening.";

#[test]
fn an_area_is_a_text_input_of_many_lines() {
    let named = area("one\ntwo").with_access_name("Notes");
    let page = Page::new(named);
    let node = page.node();
    assert_eq!(node.node.name.as_deref(), Some("Notes"));
    assert_eq!(node.node.value, None);
    assert_eq!(page.texts(), ["one\n", "two"]);
    assert!(!node.node.read_only && !node.node.disabled && node.focusable);
    for action in [
        AccessActionKind::SetText,
        AccessActionKind::SetTextSelection,
        AccessActionKind::Focus,
    ] {
        assert!(node.node.actions.contains(&action), "{action:?}");
    }
}

#[test]
fn a_wrapped_line_is_told_as_the_rows_it_is_painted_in() {
    let page = Page::new(area(&format!("{LONG_WORDS}\nend")));
    let texts = page.texts();
    assert!(texts.len() >= 3, "{texts:?}");
    assert_eq!(texts.concat(), page.text());
    // The space a wrap hides ends its row, and the next starts with a word.
    for line in &texts[..texts.len() - 2] {
        assert!(line.ends_with(' ') && !line.starts_with(' '), "{texts:?}");
    }
    let lines = page.lines();
    for pair in lines.windows(2) {
        assert!((pair[1].bounds.y - pair[0].bounds.y - pair[0].bounds.height).abs() < 1e-6);
        assert!(pair[0].bounds.x + pair[0].bounds.width <= VIEW.width);
    }
    assert_eq!(lines[0].words[..4], [0, 4, 10, 16]);
}

#[test]
fn an_unwrapped_line_is_one_line_scrolled_aside_with_the_caret() {
    let mut page = Page::focused(area(&format!("{LONG_WORDS}\nend")).with_word_wrap(false));
    assert_eq!(page.texts(), [&format!("{LONG_WORDS}\n"), "end"]);
    let before = page.lines();
    let len = LONG_WORDS.len();
    assert!(page.select(len, len));
    let after = page.lines();
    let moved = before[0].bounds.x - after[0].bounds.x;
    assert!(moved > 100.0, "{moved}");
    assert!((before[1].bounds.x - after[1].bounds.x - moved).abs() < 1e-6);
    let caret = page.screen.app.ime_cursor_area().expect("a caret");
    assert!((caret.x - after[0].xs[len]).abs() < 0.01);
}

#[test]
fn an_empty_area_and_a_line_break_at_the_end_have_an_empty_line() {
    let mut page = Page::focused(area("").with_hint_text("Write here"));
    assert_eq!(page.texts(), [""]);
    assert_eq!(page.caret(), (0, 0));
    let node = page.node().node;
    assert_eq!(node.placeholder.as_deref(), Some("Write here"));
    assert_eq!((node.name, node.value), (None, None));
    page.type_text("a");
    page.key(Key::Enter);
    assert_eq!(page.texts(), ["a\n", ""]);
    assert_eq!(page.caret(), (1, 0));
    page.key(Key::Backspace);
    page.key(Key::Backspace);
    assert_eq!(page.texts(), [""]);
}

/// Wherever the caret goes, a client is told the place it is drawn at.
#[test]
fn every_character_is_told_where_the_caret_is_drawn() {
    let words = "AVAWA fi ffl office. Tä\u{308}st, \t two  spaces  \nend";
    // Among them rows so full that the wrap hides the spaces after them.
    let spaces: String = (36..56)
        .map(|n| format!("{}   b\n", "x".repeat(n)))
        .collect();
    let text = format!("{LONG_WORDS}\n{words}\n{spaces}x{}y", "W".repeat(90));
    for (font, wrap) in [(font(), true), (sans(), true), (sans(), false)] {
        for align in [TextHAlign::Left, TextHAlign::Center, TextHAlign::Right] {
            let area = TextArea::new(Arc::clone(&font))
                .with_text(text.as_str())
                .with_word_wrap(wrap)
                .with_content_h_align(align);
            let mut page = Page::focused(area);
            let mut wraps_in_a_word = 0;
            for (at, _) in text.char_indices() {
                assert!(page.select(at, at));
                let (line, character) = page.caret();
                let lines = page.lines();
                let told = &lines[line];
                let drawn = page.screen.app.ime_cursor_area().expect("a caret");
                // Where a wrap cuts a word, the caret is drawn at the end of
                // the row above, and told at the start of the next.
                let cut = character == 0
                    && line > 0
                    && !lines[line - 1].text.ends_with(char::is_whitespace);
                let (x, y) = match cut {
                    true => {
                        wraps_in_a_word += 1;
                        let above = &lines[line - 1];
                        (*above.xs.last().expect("one"), above.bounds.y)
                    }
                    false => (told.xs[character], told.bounds.y),
                };
                assert!(
                    (drawn.x - x).abs() < 0.02 && (drawn.y - y).abs() < 0.02,
                    "byte {at}, {align:?}: drawn at {drawn:?}, told {x}, {y}"
                );
            }
            assert_eq!(wraps_in_a_word > 0, wrap);
        }
    }
}

#[test]
fn a_typed_letter_changes_one_run() {
    let mut page = Page::focused(area("one\ntwo\nthree"));
    page.key(Key::ArrowDown);
    page.key(Key::End);
    page.screen
        .app
        .on_key_down(Key::Char('!'), Modifiers::default());
    let sent = page.next();
    let sent: Vec<_> = sent.runs.iter().map(|run| &run.text.value).collect();
    assert_eq!(sent, ["two!\n"]);
    assert_eq!(page.caret(), (1, 4));
}

#[test]
fn enter_and_backspace_split_and_join_lines() {
    let mut page = Page::focused(area("one two\nthree"));
    let ids = page.node().text.expect("a text").runs;
    assert!(page.select(4, 4));
    page.key(Key::Enter);
    assert_eq!(page.texts(), ["one \n", "two\n", "three"]);
    assert_eq!(page.caret(), (1, 0));
    page.key(Key::Backspace);
    assert_eq!(page.texts(), ["one two\n", "three"]);
    let last = page.node().text.expect("a text").runs;
    assert_eq!(last.last(), ids.last(), "the line below is the same one");
    // The line break in front of the first line makes spaces no word.
    assert!(page.set("  a b") && page.select(0, 0));
    assert_eq!(page.lines()[0].words, [0, 2, 4]);
    page.key(Key::Enter);
    assert_eq!(page.lines()[1].words, [2, 4]);
}

#[test]
fn the_caret_and_selection_are_told_as_keys_and_mouse_move_them() {
    let _desktop = desktop();
    let mut page = Page::focused(area("one two\nthree"));
    page.key(Key::Home);
    page.chord(Key::ArrowRight, SHIFT);
    page.chord(Key::ArrowDown, SHIFT);
    assert_eq!(page.selection(), (0, 9));
    page.key(Key::ArrowLeft);
    let (anchor, caret) = page.selection();
    assert_eq!((anchor, caret), (8, 8));
    let line = page.lines()[0].clone();
    let at = Point::new(line.xs[4] + 1.0, line.bounds.y + 5.0);
    press(&mut page.screen, at);
    assert_eq!(page.selection(), (4, 4));
    let state = page.state.borrow();
    assert_eq!((state.anchor, state.cursor), (4, 4));
}

#[test]
fn a_client_selects_and_the_keys_go_on_from_there() {
    let mut page = Page::focused(area("one two\nthree"));
    assert!(page.select(7, 4));
    assert_eq!(page.selection(), (7, 4));
    page.type_text("2");
    assert_eq!(page.text(), "one 2\nthree");
    assert_eq!(page.texts(), ["one 2\n", "three"]);
    // Through the runs, as a shell asks.
    let id = page.id();
    let run = page.runs()[1].id;
    let place = |character| AccessTextPosition { run, character };
    let Screen { app, tree } = &mut page.screen;
    assert!(tree.select_text(app, id, place(0), place(5)));
    page.screen.frame();
    page.key(Key::Delete);
    assert_eq!(page.texts(), ["one 2\n", ""]);
}

#[test]
fn selecting_far_away_scrolls_there_as_a_key_does() {
    let text = "a line\n".repeat(200);
    let mut page = Page::focused(area(&text));
    let end = text.len();
    assert!(page.select(end, end));
    let by_client = page.area().scroll_offset();
    let bounds = page.lines().last().expect("one").bounds;
    assert!(bounds.y > 0.0 && bounds.y + bounds.height <= VIEW.height);
    let mut other = Page::focused(area(&text));
    other.chord(
        Key::End,
        Modifiers {
            ctrl: true,
            ..SHIFT
        },
    );
    assert_eq!(other.area().scroll_offset(), by_client);
}

#[test]
fn setting_the_text_is_one_paste_over_all_of_it() {
    let (told, mut tell) = log::<String>();
    let mut page = Page::focused(area("old text").on_change(move |t| tell(t.to_owned())));
    page.type_text("x");
    let epoch = page.state.borrow().epoch;
    assert!(page.set("new\r\ntext\rend"));
    assert_eq!(page.texts(), ["new\n", "text\n", "end"]);
    assert_eq!(page.caret(), (2, 3));
    assert_eq!(told.borrow().len(), 2, "the letter's and one more");
    assert_eq!(told.borrow()[1], "new\ntext\nend");
    assert!(page.state.borrow().epoch > epoch);
    page.area().undo();
    page.screen.frame();
    assert_eq!(page.text(), told.borrow()[0], "one step");
    assert_eq!(page.told(), page.text());
    assert!(page.set(""));
    assert_eq!(page.texts(), [""]);
}

#[test]
fn set_text_goes_through_the_filter() {
    let short = |_: &str, result: &str| result.len() <= 5 && !result.contains('!');
    let mut page = Page::focused(area("abc").with_text_filter(short));
    assert!(page.select(1, 2));
    assert!(!page.set("!"));
    assert_eq!((page.text().as_str(), page.selection()), ("abc", (1, 2)));
    assert!(!page.area().can_undo());
    assert!(page.set("1234567"));
    assert_eq!(page.told(), "12345");
}

#[test]
fn a_read_only_area_is_read_and_selected_but_not_changed() {
    let mut page = Page::new(area("one two").with_read_only(true));
    let node = page.node().node;
    assert!(node.read_only);
    assert!(!node.actions.contains(&AccessActionKind::SetText));
    assert!(!page.set("three"));
    assert!(page.select(0, 3));
    assert_eq!(
        (page.told().as_str(), page.selection()),
        ("one two", (0, 3))
    );
}

#[test]
fn a_disabled_area_is_only_read() {
    let mut page = Page::new(area("one two").with_enabled(false));
    let node = page.node();
    assert!(node.node.disabled && node.node.actions.is_empty() && !node.focusable);
    assert_eq!(page.told(), "one two");
    let before = page.selection();
    assert!(!page.set("three") && !page.select(0, 3));
    assert_eq!(
        (page.told().as_str(), page.selection()),
        ("one two", before)
    );
}

#[test]
fn a_composition_is_read_and_ends_when_the_text_is_set() {
    let mut page = Page::focused(area("one two"));
    assert!(page.select(4, 7));
    assert!(page.screen.app.on_ime_preedit("ni", Some((2, 2))));
    page.screen.painted_frame();
    assert_eq!((page.told().as_str(), page.selection()), ("one ni", (6, 6)));
    assert!(!page.select(0, 0), "it would lose its caret");
    assert_eq!(page.selection(), (6, 6));
    assert!(page.set("three"));
    assert_eq!(page.told(), "three");
    page.area().undo();
    page.screen.frame();
    assert_eq!(page.told(), "one two", "what was composed was never there");
    assert!(page.screen.app.on_ime_preedit("ni", Some((2, 2))));
    assert!(page.screen.app.on_text_input("你"));
    page.screen.frame();
    assert_eq!(page.told(), page.text());
    assert!(page.told().contains('你'));
    assert!(page.select(0, 3));
}

#[test]
fn the_open_menu_is_in_the_area_and_takes_the_requests() {
    let _desktop = desktop();
    let mut page = Page::focused(area("one two"));
    let at = Point::new(200.0, 300.0);
    click_with(&mut page.screen, at, MouseButton::Right);
    assert_eq!(page.told(), "one two");
    let outline = page.screen.outline();
    assert_eq!(outline[..2], ["MultilineTextInput -", "Menu -"]);
    assert!(!page.set("three") && !page.select(0, 1));
    assert!(page.screen.click("Select All"));
    assert_eq!(page.screen.outline(), ["MultilineTextInput -"]);
    assert_eq!(page.selection(), (0, 7));
    assert_eq!(page.screen.focused(), "-");
}

#[test]
fn scrolling_moves_the_lines_and_measures_none_again() {
    let mut page =
        Page::focused(TextArea::new(sans()).with_text(format!("{LONG_WORDS}\n").repeat(60)));
    let before = page.lines();
    let runs = page.runs();
    page.screen.app.on_mouse_wheel(200.0, 300.0, -2.0);
    let sent = page.next();
    assert!(sent.nodes.is_empty(), "{:?}", sent.nodes);
    let after = page.lines();
    let moved = after[0].bounds.y - before[0].bounds.y;
    assert!(moved < -50.0, "{moved}");
    for (was, now) in before.iter().zip(&after) {
        assert_eq!((&was.text, &was.xs), (&now.text, &now.xs));
        assert!((now.bounds.y - was.bounds.y - moved).abs() < 1e-6);
    }
    for (was, now) in runs.iter().zip(page.runs()) {
        assert!(Rc::ptr_eq(&was.text, &now.text));
    }
}

/// Whether a word starts with a row depends on the row before it.
#[test]
fn a_word_cut_by_the_wrap_goes_on_until_a_word_ends_before_it() {
    let mut page = Page::focused(area(&"x".repeat(120)));
    let texts = page.texts();
    let cut = texts[0].len();
    assert_eq!(page.lines()[1].words, [0; 0], "it goes on");
    assert!(page.select(cut - 1, cut));
    page.type_text(".");
    assert_eq!(page.texts()[1..], texts[1..]);
    assert_eq!(page.lines()[1].words, [0]);
    page.key(Key::Backspace);
    page.type_text("x");
    assert_eq!(page.lines()[1].words, [0; 0]);
}

/// Lines keep what was measured of them wherever an edit moves them: only the
/// rows it touched are made anew, and scrolling and moving the caret make none.
#[test]
fn an_edit_measures_only_the_rows_it_touched() {
    let paragraph = format!("{LONG_WORDS}\n");
    let mut page = Page::focused(TextArea::new(sans()).with_text(paragraph.repeat(40)));
    let lines = |page: &Page| {
        let node = page.screen.app.root().access_node().expect("a node");
        node.text.expect("a text").lines
    };
    let anew = |old: &[AccessTextLine], new: &[AccessTextLine]| {
        let is_old = |line: &&AccessTextLine| {
            let mut old = old.iter();
            !old.any(|old| std::ptr::eq(old.text(), line.text()))
        };
        new.iter().filter(is_old).count()
    };
    let before = lines(&page);
    let place = paragraph.len() * 2 + 5;
    assert!(page.select(place, place));
    page.screen.app.on_mouse_wheel(200.0, 300.0, -5.0);
    page.screen.painted_frame();
    assert!(Rc::ptr_eq(&before, &lines(&page)));
    page.type_text("i");
    let letter = lines(&page);
    assert_eq!(anew(&before, &letter), 1);
    page.key(Key::Enter);
    let split = lines(&page);
    assert!((1..=4).contains(&anew(&letter, &split)));
    assert_eq!(split.len(), letter.len() + 1);
    // Written from outside, at the start: all of the lines below move. The
    // first, now after a line break, has its words looked at again.
    page.state.borrow_mut().text.insert_str(0, "new\n");
    page.state.borrow_mut().note_text_change();
    page.screen.frame();
    assert_eq!(anew(&split, &lines(&page)), 2);
}

#[test]
fn a_blink_of_the_caret_sends_nothing() {
    let mut page = Page::focused(area(LONG_WORDS));
    page.next();
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let sent = page.next();
        assert!(sent.nodes.is_empty() && sent.runs.is_empty());
        assert!(!sent.focus_changed);
    }
}

/// The area guesses the rows of lines far from its view. A client is told the
/// real ones, and the area neither learns them nor scrolls otherwise for it.
#[test]
fn lines_out_of_view_are_told_as_they_will_wrap() {
    let line = "Illicit fillings will still fill in little, WWWWW MMMMM or WWW. ";
    let text = format!("{}\n", line.repeat(4)).repeat(80);
    let make = || {
        let area = TextArea::new(sans()).with_text(text.as_str());
        area.edit_state().borrow_mut().cursor = 0;
        area.edit_state().borrow_mut().anchor = 0;
        area
    };
    let mut heard = Page::focused(make());
    let mut alone = App::new(Box::new(make()));
    alone.layout(VIEW);
    let height = |app: &App| {
        let area = app
            .root()
            .as_any()
            .and_then(|a| a.downcast_ref::<TextArea>());
        let area = area.expect("the area");
        (area.content_height(), area.scroll_offset())
    };
    assert_eq!(height(&heard.screen.app), height(&alone));
    let told = heard.texts();
    assert_eq!(told.concat(), text);
    let guessed = height(&alone).0;
    for _ in 0..60 {
        heard.screen.app.on_mouse_wheel(200.0, 300.0, -6.0);
        heard.screen.painted_frame();
        alone.on_mouse_wheel(200.0, 300.0, -6.0);
        alone.layout(VIEW);
        assert_eq!(height(&heard.screen.app), height(&alone));
        assert_eq!(heard.texts(), told, "the rows it comes to are those told");
    }
    let real = height(&alone).0;
    assert_ne!(guessed, real, "it did guess");
    // At the end, the last line is told where it is painted.
    let bottom = heard.lines().last().expect("one").bounds;
    assert!(
        (bottom.y + bottom.height - (VIEW.height - 8.0)).abs() <= 1.0,
        "{bottom:?}"
    );
}

#[test]
fn a_text_changed_by_its_owner_is_told_from_the_next_frame_on() {
    let mut page = Page::focused(area("one two\nthree"));
    let (told, selection) = (page.told(), page.selection());
    {
        let mut state = page.state.borrow_mut();
        state.text = "é".to_owned();
        (state.cursor, state.anchor) = (2, 0);
        state.note_text_change();
    }
    // Not laid out yet: what is told holds together, and is not to be changed.
    let Page { screen, .. } = &mut page;
    screen.tree.update(&screen.app, "Test");
    assert_eq!((page.told(), page.selection()), (told, selection));
    let id = page.id();
    for action in [
        AccessAction::SetTextSelection {
            anchor: 9,
            caret: 1,
        },
        AccessAction::SetText("no".to_owned()),
    ] {
        let Screen { app, tree } = &mut page.screen;
        assert!(!tree.perform(app, id, &action));
    }
    assert_eq!(page.text(), "é");
    page.screen.frame();
    assert_eq!((page.told().as_str(), page.selection()), ("é", (0, 2)));
    // A caret put where none can be is told at the nearest place before it.
    page.state.borrow_mut().cursor = 1;
    page.screen.frame();
    assert_eq!(page.selection(), (0, 0));
    page.state.borrow_mut().cursor = 99;
    page.screen.tree.update(&page.screen.app, "Test");
    assert_eq!(page.selection(), (0, 2));
}

#[test]
fn two_areas_on_one_text_tell_the_same() {
    let first = area("one\ntwo");
    let second = TextArea::new(font()).with_edit_state(first.edit_state());
    let state = first.edit_state();
    let mut screen = Screen::column(vec![
        Box::new(
            SizedBox::new()
                .with_height(200.0)
                .with_child(Box::new(first.with_access_name("first"))),
        ),
        Box::new(
            SizedBox::new()
                .with_height(200.0)
                .with_child(Box::new(second.with_access_name("second"))),
        ),
    ]);
    let id = screen.named("first").id;
    let second = screen.named("second").id;
    assert!(screen.act(id, AccessAction::SetText("three".to_owned())));
    screen.frame();
    assert_eq!(state.borrow().text, "three");
    assert_eq!(screen.tree.text(second).as_deref(), Some("three"));
    let caret = AccessAction::SetTextSelection {
        anchor: 1,
        caret: 2,
    };
    assert!(screen.act(second, caret));
    screen.frame();
    let selection = |id| {
        let node = screen.tree.node(id).expect("reported");
        let (anchor, caret) = node.text.as_ref()?.selection?;
        Some((anchor.character, caret.character))
    };
    assert_eq!(selection(id), Some((1, 2)));
    assert_eq!(selection(second), Some((1, 2)));
}
