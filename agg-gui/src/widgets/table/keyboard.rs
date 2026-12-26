//! Keyboard control for a [`Table`]: which key moves the current row where,
//! scrolling to it, and the outline that shows it.
//!
//! It is opt-in, with [`TableBuilder::keyboard`]. The app owns the current
//! row, because its rows can be sorted, filtered or replaced under it; the
//! table asks for the row each time it needs it and only says where it should
//! go. The step itself is [`grid::move_cell`](crate::grid::move_cell)'s.
//!
//! The focus is held by the table's body (`body.rs`), since that is the widget
//! a press on a row lands on and the `App` gives focus to the widget pressed.
//! `Table` and its body share a [`KeyboardState`]. A move scrolls twice: at
//! once, for an app that answers it with a new table, which takes over the
//! shared offset but nothing else; and in the next layout, when the app has
//! put its rows in their new order and the room the scroll bars take is known.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::config::TableRows;
use super::state::TableState;
use super::{Table, TableBuilder};
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers};
use crate::focus::FocusId;
use crate::geometry::{Rect, Size};
use crate::grid::{move_cell, CellPos, LineSizes, Motion, UniformLines};
use crate::layout_props::WidgetBase;
use crate::widgets::scrollbar::settle_scroll_offset;

/// Where a key asks the current row of a [`Table`] to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RowMove {
    /// The new current row.
    pub row: usize,
    /// Shift was held: a table that selects ranges extends its selection to
    /// `row` instead of starting anew there.
    pub extend: bool,
}

/// Keyboard control for a [`Table`]; give it to [`TableBuilder::keyboard`].
///
/// While the table has focus, Up and Down move the current row by one, Page
/// Up and Page Down by the height in view, and Home and End to the first and
/// last row. The table scrolls no further than it must to show the row, and
/// outlines it. Enter activates it. Every other key, and any key with Ctrl,
/// Alt or Command, is left to the app: Left and Right too, which a table may
/// use to open and close rows.
///
/// A press on a row gives the table focus, as Tab does. A press on its header
/// or scroll bars leaves focus where it is while that is the table. A press on
/// the empty space around the rows is not on them, and takes focus away.
///
/// An app that builds its table anew when the current row changes must give
/// each one the same [`scroll_offset_cell`](TableBuilder::scroll_offset_cell):
/// without it a new table starts at the top, wherever the current row is.
///
/// ```
/// use std::cell::Cell;
/// use std::rc::Rc;
/// use agg_gui::{Table, TableColumn, TableKeyboard, TableRows};
///
/// let current = Rc::new(Cell::new(Some(0)));
/// let (shown, moved, clicked) = (current.clone(), current.clone(), current.clone());
/// let table = Table::builder()
///     .columns(vec![TableColumn::remainder()])
///     .rows(TableRows::Homogeneous { count: 100, height: 20.0 })
///     .selection_pred(Box::new(move |row| shown.get() == Some(row)))
///     .sense_click(true)
///     .on_row_click(Box::new(move |row, _| clicked.set(Some(row))))
///     .keyboard(
///         TableKeyboard::new(move || current.get(), move |to| moved.set(Some(to.row)))
///             .on_activate(|row| println!("open row {row}")),
///     );
/// ```
pub struct TableKeyboard {
    current: Rc<dyn Fn() -> Option<usize>>,
    on_move: MoveHandler,
    on_activate: Option<Box<dyn FnMut(usize)>>,
    focus_id: Option<FocusId>,
    reveal: Rc<Cell<bool>>,
}

/// The app's answer to a move, shared by the body and the table: a screen
/// reader asks the latter.
type MoveHandler = Rc<RefCell<dyn FnMut(RowMove)>>;

impl TableKeyboard {
    /// `current` returns the current row, if there is one. `on_move` is
    /// called when a key or a screen reader moves it to another row; from the
    /// next layout on, `current` should return that one, at whatever index it
    /// then is.
    ///
    /// Both may change the table's rows, selection and scroll cells, and
    /// request focus.
    pub fn new(
        current: impl Fn() -> Option<usize> + 'static,
        on_move: impl FnMut(RowMove) + 'static,
    ) -> Self {
        Self {
            current: Rc::new(current),
            on_move: Rc::new(RefCell::new(on_move)),
            on_activate: None,
            focus_id: None,
            reveal: Rc::default(),
        }
    }

    /// Call `activate` with the current row when Enter is pressed. Without
    /// it, or with no current row, Enter is left to the app.
    pub fn on_activate(mut self, activate: impl FnMut(usize) + 'static) -> Self {
        self.on_activate = Some(Box::new(activate));
        self
    }

    /// Let [`request_focus`](crate::focus::request_focus) with `id` focus the
    /// table.
    pub fn focus_id(mut self, id: FocusId) -> Self {
        self.focus_id = Some(id);
        self
    }

    /// Let the app ask for the current row to be scrolled into view, as after
    /// a key: for a row it moves itself, say when Left goes to a parent. Set
    /// `reveal` to true and call
    /// [`request_layout`](crate::animation::request_layout). The next layout
    /// scrolls no further than it must to show the row, and sets it to false.
    /// The table sets it too, for its own keys.
    pub fn reveal_cell(mut self, reveal: Rc<Cell<bool>>) -> Self {
        self.reveal = reveal;
        self
    }
}

impl TableBuilder {
    /// Let the table take focus and move the current row with the keyboard;
    /// see [`TableKeyboard`]. Without it the table takes no focus and ignores
    /// keys.
    pub fn keyboard(mut self, keyboard: TableKeyboard) -> Self {
        self.state.keyboard = Some(KeyboardState {
            current: Rc::clone(&keyboard.current),
            on_move: Rc::clone(&keyboard.on_move),
            focused: Rc::default(),
            reveal: Rc::clone(&keyboard.reveal),
        });
        self.keyboard = Some(BodyKeyboard {
            base: WidgetBase::new(),
            keyboard,
        });
        self
    }
}

/// What `Table` and its body share about the keyboard.
#[derive(Clone)]
pub(crate) struct KeyboardState {
    current: Rc<dyn Fn() -> Option<usize>>,
    on_move: MoveHandler,
    pub(super) focused: Rc<Cell<bool>>,
    /// The next layout scrolls to the current row.
    reveal: Rc<Cell<bool>>,
}

/// The body's own part: the app's callbacks, and the base that carries the
/// focus stamp by which the `App` knows a rebuilt body from this one.
pub(super) struct BodyKeyboard {
    pub(super) base: WidgetBase,
    keyboard: TableKeyboard,
}

impl BodyKeyboard {
    pub(super) fn focus_id(&self) -> Option<FocusId> {
        self.keyboard.focus_id
    }

    /// Handle `event` when it is about focus or a key; `None` for the rest.
    /// Nothing of `state` is borrowed while the app's callbacks run.
    pub(super) fn on_event(&mut self, event: &Event, state: &TableState) -> Option<EventResult> {
        let shared = state.keyboard.as_ref()?;
        match event {
            Event::FocusGained => shared.focused.set(true),
            Event::FocusLost => shared.focused.set(false),
            Event::KeyDown { key, modifiers } => {
                return Some(self.on_key(key, *modifiers, state, shared));
            }
            _ => return None,
        }
        Some(EventResult::Consumed)
    }

    fn on_key(
        &mut self,
        key: &Key,
        modifiers: Modifiers,
        state: &TableState,
        shared: &KeyboardState,
    ) -> EventResult {
        if modifiers.ctrl || modifiers.alt || modifiers.meta {
            return EventResult::Ignored;
        }
        let motion = motion_for(key);
        if motion.is_none() && *key != Key::Enter {
            return EventResult::Ignored;
        }
        // The app may have changed its rows since the last layout, for the
        // key before this one.
        state.update_rows();
        if *key == Key::Enter {
            let current = (shared.current)().filter(|row| *row < state.rows.borrow().count());
            return match (&mut self.keyboard.on_activate, current) {
                (Some(activate), Some(row)) => {
                    activate(row);
                    EventResult::Consumed
                }
                _ => EventResult::Ignored,
            };
        }
        let Some(motion) = motion else {
            return EventResult::Ignored;
        };
        let current = (shared.current)();
        let page = state.viewport_cell.get().height;
        let to = next_row(&state.rows.borrow(), current, motion, page);
        // At either end, or without rows, the key is still the table's: it
        // would be a surprise if holding Down went on to move something else.
        if let Some(row) = to {
            shared.go_to(state, current, row, modifiers.shift);
        }
        EventResult::Consumed
    }
}

fn motion_for(key: &Key) -> Option<Motion> {
    Some(match key {
        Key::ArrowUp => Motion::Up,
        Key::ArrowDown => Motion::Down,
        Key::PageUp => Motion::PageUp,
        Key::PageDown => Motion::PageDown,
        Key::Home => Motion::FirstRow,
        Key::End => Motion::LastRow,
        _ => return None,
    })
}

/// The row `motion` leads to. With no current row the table is entered from
/// the side the key comes from. `None` when no row has a height.
fn next_row(rows: &TableRows, current: Option<usize>, motion: Motion, page: f64) -> Option<usize> {
    let motion = match (current, motion) {
        (None, Motion::Up | Motion::PageUp) => Motion::LastRow,
        (None, Motion::Down | Motion::PageDown) => Motion::FirstRow,
        (_, motion) => motion,
    };
    // Whole rows move, whatever the columns.
    let column = UniformLines {
        count: 1,
        size: 1.0,
    };
    let from = CellPos::new(current.unwrap_or(0), 0);
    move_cell(from, motion, rows, &column, page).map(|to| to.row)
}

impl KeyboardState {
    /// The current row when it should be outlined: while the body has focus.
    pub(super) fn outlined(&self) -> Option<usize> {
        self.focused.get().then(|| (self.current)()).flatten()
    }

    /// Make `row` the current one instead of `current`, and scroll to it.
    fn go_to(&self, state: &TableState, current: Option<usize>, row: usize, extend: bool) {
        self.reveal.set(true);
        crate::animation::request_layout();
        if current != Some(row) {
            (self.on_move.borrow_mut())(RowMove { row, extend });
        }
        // At once as well: an app may build the table anew for the row it now
        // has, and only the offset outlives this one.
        scroll_to_current(state, self);
    }
}

/// The current row, when the table has one.
pub(super) fn current_row(state: &TableState) -> Option<usize> {
    let keyboard = state.keyboard.as_ref()?;
    (keyboard.current)().filter(|row| *row < state.rows.borrow().count())
}

/// Move the current row to `row` as a key does; whether the table has one to
/// move.
pub(super) fn move_to_row(state: &TableState, row: usize) -> bool {
    let Some(keyboard) = &state.keyboard else {
        return false;
    };
    keyboard.go_to(state, (keyboard.current)(), row, false);
    true
}

impl Table {
    /// After a key moved the current row, scroll as little as shows it. Runs
    /// once the scroll view is laid out in `area`, so the rows are in their
    /// new order and the room the bars take is known, and lays it out again
    /// when it has to scroll.
    pub(super) fn reveal_current_row(&mut self, area: Size) {
        let Some(keyboard) = self.state.keyboard.as_ref() else {
            return;
        };
        if keyboard.reveal.take() && scroll_to_current(&self.state, keyboard) {
            self.children[0].layout(area);
        }
    }
}

/// Set the scroll offset that shows the current row, by the rows and the view
/// known now; whether that moved it. Nothing is borrowed while the app is
/// asked for the row.
fn scroll_to_current(state: &TableState, keyboard: &KeyboardState) -> bool {
    (keyboard.current)().is_some_and(|row| state.show_row(row))
}

impl TableState {
    /// Set the scroll offset that shows `row`, by the rows and the view known
    /// now; whether that moved it.
    pub(super) fn show_row(&self, row: usize) -> bool {
        let view = self.viewport_cell.get().height;
        let before = self.scroll_offset.get();
        let after = {
            let rows = self.rows.borrow();
            // Not laid out yet, or the rows are to change at the next layout.
            if view <= 0.0 || row >= rows.count() {
                return false;
            }
            let top = rows.start(row);
            let content = rows.total_height().max(1.0);
            least_scroll(top, top + rows.size(row), content, view, before.round())
        };
        self.scroll_offset.set(after);
        after != before
    }
}

/// The offset nearest to `offset` at which all of `top..end` is in a view of
/// height `view`, or its top when it is taller.
///
/// A `ScrollView` scrolls by whole pixels and also puts its content on one,
/// so with row heights that are not whole the content is painted up to half a
/// pixel from its offset. What counts is where the row is painted.
fn least_scroll(top: f64, end: f64, content: f64, view: f64, offset: f64) -> f64 {
    const SLACK: f64 = 1e-6;
    let above = view - content;
    // The content position painted at the top of the view.
    let painted = |offset: f64| (above + offset).round() - above;
    let shows_top = |offset: f64| painted(offset) <= top + SLACK;
    let shows_end = |offset: f64| painted(offset) + view >= end - SLACK;
    if shows_top(offset) && shows_end(offset) {
        return offset;
    }
    let max = settle_scroll_offset(f64::INFINITY, content - view);
    // Each search starts a pixel or two off, for the rounding.
    let mut to_top = (top + 1.0).floor();
    while to_top > 0.0 && !shows_top(to_top) {
        to_top -= 1.0;
    }
    if !shows_top(offset) {
        return to_top.min(max);
    }
    let mut to_end = (end - view - 1.0).ceil().max(0.0);
    while to_end < max && !shows_end(to_end) {
        to_end += 1.0;
    }
    to_end.min(to_top).min(max)
}

/// Outline the current row just inside its edges, with `radius` corners.
pub(super) fn outline_row(ctx: &mut dyn DrawCtx, row: Rect, radius: f64) {
    const WIDTH: f64 = 1.0;
    let (w, h) = (row.width - WIDTH, row.height - WIDTH);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let (x, y) = (row.x + WIDTH * 0.5, row.y + WIDTH * 0.5);
    ctx.set_stroke_color(ctx.visuals().accent);
    ctx.set_line_width(WIDTH);
    ctx.begin_path();
    if radius > 0.0 {
        ctx.rounded_rect(x, y, w, h, (radius - WIDTH * 0.5).max(0.0));
    } else {
        ctx.rect(x, y, w, h);
    }
    ctx.stroke();
}
