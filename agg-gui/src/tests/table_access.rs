//! `Table` for a screen reader: which rows are told of, how they are known
//! from one update to the next, where they are, and what can be asked of them
//! (`widgets/table/access.rs`). The fixture is `table_fixtures.rs`; the general
//! rules on names and focus are tested in `access/tests/`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use super::table_fixtures::*;
use crate::access::*;
use crate::geometry::Rect;
use crate::widget::Widget;
use crate::widgets::table::{RowMove, Table, TableBuilder, TableColumn, TableKeyboard, TableRows};
use crate::widgets::{AbsoluteLayout, FlexColumn};
use crate::{App, Size};

/// Rows in the view at 20 pixels each.
const PAGE: usize = 10;

struct Screen {
    t: TableHarness,
    tree: AccessTree,
}

impl Screen {
    /// Rows of 20 pixels whose cells say "r1c2".
    fn new(
        count: usize,
        columns: Vec<TableColumn>,
        configure: impl FnOnce(TableBuilder) -> TableBuilder,
    ) -> Self {
        let t = TableHarness::configured(uniform(count, 20.0), columns, |b| {
            configure(
                b.header_text(|col| format!("H{col}"))
                    .cell_text(|row, col| format!("r{row}c{col}")),
            )
        });
        let mut screen = Self {
            t,
            tree: AccessTree::new(),
        };
        screen.frame();
        screen
    }

    fn frame(&mut self) {
        self.t.layout();
        self.tree.update(&self.t.app, "Test");
    }

    fn all(&self) -> Vec<AccessSnapshotNode> {
        self.tree.full().expect("updated").nodes
    }

    fn of_role(&self, role: AccessRole) -> Vec<AccessSnapshotNode> {
        let is = |n: &AccessSnapshotNode| n.node.role == role;
        self.all().into_iter().filter(is).collect()
    }

    /// The table's rows but the header's.
    fn rows(&self) -> Vec<AccessSnapshotNode> {
        let mut rows = self.of_role(AccessRole::Row);
        rows.retain(|n| n.node.position.is_some());
        rows
    }

    fn find(&self, name: &str) -> Option<AccessSnapshotNode> {
        let named = |n: &AccessSnapshotNode| n.node.name.as_deref() == Some(name);
        self.all().into_iter().find(named)
    }

    fn named(&self, name: &str) -> AccessSnapshotNode {
        self.find(name).unwrap_or_else(|| panic!("no {name}"))
    }

    fn row(&self, row: usize) -> AccessSnapshotNode {
        let at = |n: &AccessSnapshotNode| n.node.position.map(|p| p.index) == Some(row);
        self.rows().into_iter().find(at).expect("told of")
    }

    fn act(&mut self, node: &AccessSnapshotNode, action: AccessAction) -> bool {
        let done = self.tree.perform(&mut self.t.app, node.id, &action);
        self.frame();
        done
    }

    fn focus(&self) -> AccessNodeId {
        self.tree.full().expect("updated").focus
    }
}

fn wide(widths: &[f64]) -> Vec<TableColumn> {
    widths.iter().map(|w| TableColumn::exact(*w)).collect()
}

/// The rows moved to, and whether the selection was to be extended there.
type Moves = Rc<RefCell<Vec<(usize, bool)>>>;

/// The app's current row, the moves it hears of, and the control for them.
fn keyboard(current: Option<usize>) -> (Rc<Cell<Option<usize>>>, Moves, TableKeyboard) {
    let current = Rc::new(Cell::new(current));
    let moves = Moves::default();
    let (shown, moved, sink) = (current.clone(), current.clone(), moves.clone());
    let keys = TableKeyboard::new(
        move || shown.get(),
        move |to: RowMove| {
            sink.borrow_mut().push((to.row, to.extend));
            moved.set(Some(to.row));
        },
    );
    (current, moves, keys)
}

// ── What is told ────────────────────────────────────────────────────────────

#[test]
fn a_table_tells_its_header_its_rows_and_their_cells() {
    let screen = Screen::new(2, fitted_columns(), |b| {
        b.selection(Rc::new(RefCell::new(HashSet::from([1]))))
            .cell_text(|row, col| match (row, col) {
                (0, 1) => String::new(),
                // An icon says nothing.
                (1, 0) => "\u{F0D8}".to_owned(),
                _ => format!("r{row}c{col}"),
            })
    });
    let outline: Vec<_> = screen.all()[1..]
        .iter()
        .map(|n| {
            format!(
                "{:?} {}",
                n.node.role,
                n.node.name.as_deref().unwrap_or("-")
            )
        })
        .collect();
    assert_eq!(
        outline,
        [
            "Table -",
            "Row H0, H1, H2",
            "ColumnHeader H0",
            "ColumnHeader H1",
            "ColumnHeader H2",
            "Row r0c0, r0c2",
            "Cell r0c0",
            "Cell -",
            "Cell r0c2",
            "Row r1c1, r1c2",
            "Cell -",
            "Cell r1c1",
            "Cell r1c2",
        ]
    );
    let table = &screen.of_role(AccessRole::Table)[0];
    assert_eq!((table.item_count, table.children.len()), (Some(2), 3));
    assert!(!table.focusable, "it has no keyboard control");
    let row = screen.row(1);
    assert_eq!(row.node.position, Some(AccessPosition::new(1, 2)));
    assert_eq!((row.children.len(), row.item_count), (3, Some(3)));
    assert_eq!(row.node.selected, Some(true));
    assert_eq!(screen.row(0).node.selected, Some(false));
    let cell = screen.named("r1c2").node;
    assert_eq!(cell.position, Some(AccessPosition::new(2, 3)));
    assert_eq!(cell.description.as_deref(), Some("H2"));
    assert_eq!(cell.selected, None, "the row is");
}

/// The table alone, whatever its header says; its body, which takes the
/// keyboard, is part of it.
#[test]
fn without_cell_text_only_the_table_is_told() {
    let (_, _, keys) = keyboard(Some(1));
    let builder = |b: TableBuilder| b.keyboard(keys).header_text(|col| format!("H{col}"));
    let mut t = TableHarness::configured(uniform(5, 20.0), fitted_columns(), builder);
    let mut tree = AccessTree::new();
    let update = tree.update(&t.app, "Test");
    let roles: Vec<_> = update.nodes.iter().map(|n| n.node.role).collect();
    assert_eq!(roles, [AccessRole::Window, AccessRole::Table]);
    let table = &update.nodes[1];
    assert!(table.focusable);
    assert!(tree.perform(&mut t.app, table.id, &AccessAction::Focus));
    assert_eq!(t.app.focused_widget_type_name(), Some("TableBody"));
    assert_eq!(tree.update(&t.app, "Test").focus, table.id);
}

/// A column's state, such as how it is sorted, is said with its header and not
/// with each of its cells; the header stays the same one when it changes.
#[test]
fn a_header_says_its_state() {
    let sorted: Rc<Cell<(usize, &str)>> = Rc::new(Cell::new((1, "Sorted ascending")));
    let shown = sorted.clone();
    let mut screen = Screen::new(2, fitted_columns(), |b| {
        b.header_state(move |col| {
            let (by, how) = shown.get();
            if col == by { how } else { "" }.to_owned()
        })
    });
    let names = |screen: &Screen| -> Vec<String> {
        let headers = screen.of_role(AccessRole::ColumnHeader);
        headers.into_iter().filter_map(|n| n.node.name).collect()
    };
    assert_eq!(names(&screen), ["H0", "H1, Sorted ascending", "H2"]);
    // In the row it could be taken for that of the next column.
    assert!(screen.find("H0, H1, H2").is_some());
    let cell = screen.named("r0c1");
    assert_eq!(cell.node.description.as_deref(), Some("H1"));

    let (header, other) = (screen.named("H1, Sorted ascending"), screen.named("H0"));
    sorted.set((1, "Sorted descending"));
    let press = |screen: &mut Screen, node: &AccessSnapshotNode| {
        let app = &mut screen.t.app;
        screen.tree.perform(app, node.id, &AccessAction::Click)
    };
    assert!(press(&mut screen, &other));
    // It no longer is what the user was told, so what they asked is not done.
    assert!(!press(&mut screen, &header));
    screen.frame();
    let now = screen.named("H1, Sorted descending");
    assert_eq!(now.id, header.id);
    assert!(screen.act(&now, AccessAction::Click));

    sorted.set((2, "Sorted ascending"));
    screen.frame();
    assert_eq!(names(&screen), ["H0", "H1", "H2, Sorted ascending"]);
}

#[test]
fn a_table_without_header_text_or_header_tells_its_rows() {
    let screen = |with_header: bool, height: f64| {
        let table = Table::builder()
            .columns(fitted_columns())
            .rows(uniform(2, 20.0))
            .header_height(height)
            .cell_text(|row, col| format!("r{row}c{col}"));
        let table = if with_header {
            table.header_text(|col| format!("H{col}"))
        } else {
            table
        };
        let mut app = App::new(Box::new(table.build(font())));
        app.layout(Size::new(W, BODY_H));
        AccessTree::new().update(&app, "Test").nodes
    };
    for (nodes, column) in [
        (screen(false, HEADER_H), None),
        (screen(true, 0.0), Some("H0")),
    ] {
        assert!(nodes
            .iter()
            .all(|n| n.node.role != AccessRole::ColumnHeader));
        let cell = nodes.iter().find(|n| n.node.role == AccessRole::Cell);
        assert_eq!(cell.unwrap().node.description.as_deref(), column);
    }
}

#[test]
fn a_huge_table_asks_for_the_text_of_the_rows_near_the_view() {
    const COUNT: usize = 100_000;
    let asked: Rc<RefCell<BTreeSet<usize>>> = Rc::default();
    let sink = Rc::clone(&asked);
    let (current, _, keys) = keyboard(None);
    let mut screen = Screen::new(COUNT, fitted_columns(), |b| {
        b.keyboard(keys).cell_text(move |row, col| {
            sink.borrow_mut().insert(row);
            format!("r{row}c{col}")
        })
    });
    let told = |s: &Screen| {
        let place = |n: &AccessSnapshotNode| n.node.position.unwrap().index;
        s.rows().iter().map(place).collect::<Vec<_>>()
    };
    assert_eq!(told(&screen), (0..2 * PAGE).collect::<Vec<_>>());
    assert_eq!(asked.take(), (0..2 * PAGE).collect());

    current.set(Some(7));
    screen.t.scroll_to_offset(50_000.0 * 20.0);
    asked.take();
    screen.frame();
    let around = 50_000 - PAGE..50_000 + 2 * PAGE;
    let expected: Vec<_> = std::iter::once(7).chain(around).collect();
    assert_eq!(told(&screen), expected, "the current one too, in its place");
    let row = screen.row(50_000);
    assert_eq!(row.node.position, Some(AccessPosition::new(50_000, COUNT)));
    assert_eq!(screen.of_role(AccessRole::Table)[0].item_count, Some(COUNT));
    assert!(screen.act(&row, AccessAction::Click));
    assert_eq!(asked.take(), expected.into_iter().collect());
}

/// The current row can be one that is gone.
#[test]
fn a_current_row_past_the_last_is_not_told() {
    let (_, _, keys) = keyboard(Some(9));
    let screen = Screen::new(3, fitted_columns(), |b| b.keyboard(keys));
    assert_eq!(screen.rows().len(), 3);
}

#[test]
fn a_table_is_named_and_keeps_its_place_in_a_layout() {
    let table = |named: bool| {
        let table = Table::builder()
            .columns(fitted_columns())
            .rows(uniform(2, 20.0))
            .build(font())
            .margin(crate::layout_props::Insets::all(7.0));
        let table = match named {
            true => Widget::with_tooltip(table.with_access_name("Files"), "All files"),
            false => table,
        };
        let column = FlexColumn::new().add_flex(Box::new(table), 1.0);
        let mut app = App::new(Box::new(column));
        app.layout(Size::new(W, BODY_H));
        let bounds = app.root().children()[0].bounds();
        (AccessTree::new().update(&app, "Test").nodes, bounds)
    };
    for named in [true, false] {
        let (nodes, bounds) = table(named);
        assert_eq!(nodes[1].node.name.as_deref(), named.then_some("Files"));
        assert_eq!(bounds, Rect::new(7.0, 7.0, 286.0, 186.0));
    }
}

/// A container that places its children by their position puts it where
/// `with_origin` says, as it does other widgets.
#[test]
fn a_table_is_placed_by_its_origin() {
    let table = Table::builder()
        .columns(fitted_columns())
        .rows(uniform(2, 20.0))
        .build(font())
        .with_origin(30.0, 20.0);
    let mut layout = AbsoluteLayout::new().add(Box::new(table));
    layout.layout(Size::new(W, BODY_H));
    let at = layout.children()[0].bounds();
    assert_eq!((at.x, at.y), (30.0, 20.0));
}

// ── Where it is ─────────────────────────────────────────────────────────────

/// Compared with where the painters draw: they put a text at each cell's
/// corner.
#[test]
fn parts_are_where_they_are_painted() {
    const WIDTHS: [f64; 4] = [80.0, 120.0, 200.0, 150.0];
    for (frozen, right) in [
        (0, 0.0),
        (0, 160.0),
        (1, 0.0),
        (1, 40.0),
        (1, 160.0),
        (2, 90.0),
    ] {
        let mut screen = Screen::new(50, wide(&WIDTHS), |b| b.frozen_columns(frozen));
        screen.t.scroll_to_offset(110.0);
        screen.t.scroll_right(right);
        screen.frame();
        let context = format!("{frozen} frozen, {right} right");
        let painted = screen.t.paint();
        let texts = screen.t.record().text_clips;
        let at = |name: &str| texts.iter().find(|c| c.0 == name).map(|c| c.1 .0);
        let frozen_w: f64 = WIDTHS[..frozen].iter().sum();
        for (col, width) in WIDTHS.into_iter().enumerate() {
            let header = screen.named(&format!("H{col}")).bounds;
            let cell = screen.named(&format!("r7c{col}")).bounds;
            assert_eq!((header.x, header.width), (cell.x, cell.width), "{context}");
            assert_eq!((header.y, header.height), (0.0, HEADER_H));
            // Row 7 starts at 140 of the content.
            assert_eq!((cell.y, cell.height), (HEADER_H + 30.0, 20.0), "{context}");
            let Some(x) = at(&format!("H{col}")) else {
                assert!(
                    cell.x + cell.width <= 0.0,
                    "{context}: {col} is out of sight"
                );
                assert_eq!(cell.width, width);
                continue;
            };
            assert!(painted.iter().any(|c| (c.row, c.col) == (7, col)));
            let from = if col < frozen || frozen == 0 {
                x
            } else {
                x.max(frozen_w)
            };
            assert_eq!(
                (cell.x, cell.x + cell.width),
                (from, x + width),
                "{context}"
            );
        }
        let row = screen.row(7).bounds;
        assert_eq!((row.x, row.width, row.height), (0.0, W, 20.0), "{context}");
        // Above the view, as anything scrolled out of it.
        assert_eq!(screen.row(0).bounds.y, HEADER_H - 110.0);
    }
    let narrow = Screen::new(3, wide(&[80.0, 60.0]), |b| b);
    assert_eq!(
        narrow.row(0).bounds.width,
        140.0,
        "as far as the columns go"
    );
}

// ── Actions ─────────────────────────────────────────────────────────────────

#[test]
fn a_click_does_what_the_mouse_does() {
    let mut screen = Screen::new(5, fitted_columns(), |b| b);
    let (row, cell) = (screen.row(2), screen.named("r1c2"));
    use AccessActionKind::*;
    assert_eq!(row.node.actions, [ScrollIntoView, Click]);
    assert_eq!(cell.node.actions, [ScrollIntoView, Click]);
    assert!(screen.act(&row, AccessAction::Click));
    assert!(screen.act(&cell, AccessAction::Click));
    assert_eq!(*screen.t.clicks.borrow(), [(2, 1), (1, 2)]);

    let header = screen.named("H2");
    assert_eq!(header.node.actions, [Click, ScrollIntoView]);
    assert!(screen.act(&header, AccessAction::Click));
    let middle = (2, 70.0, HEADER_H / 2.0);
    assert_eq!(*screen.t.header_clicks.borrow(), [middle]);

    let mut deaf = Screen::new(5, fitted_columns(), |b| b.sense_click(false));
    for node in [deaf.row(2), deaf.named("r1c2")] {
        assert_eq!(node.node.actions, [ScrollIntoView]);
        assert!(!deaf.act(&node, AccessAction::Click));
    }
    assert!(deaf.t.clicks.borrow().is_empty());
}

/// Where a platform clicks a thing: in the middle of what shows of it.
#[test]
fn a_click_on_a_row_is_in_the_column_seen_in_its_middle() {
    let widths = [80.0, 120.0, 200.0, 150.0];
    for (columns, frozen, right, col) in [
        (&widths[..], 0, 0.0, 1),
        (&widths, 0, 160.0, 2),
        (&widths, 1, 160.0, 2),
        (&widths, 2, 250.0, 1),
        // Narrower than the view: the middle of the row, not of the view.
        (&[40.0, 60.0], 0, 0.0, 1),
        (&[80.0, 60.0], 0, 0.0, 0),
    ] {
        let widths = if frozen == 2 {
            &[80.0, 140.0, 200.0, 150.0]
        } else {
            columns
        };
        let mut screen = Screen::new(5, wide(widths), |b| b.frozen_columns(frozen));
        screen.t.scroll_right(right);
        screen.frame();
        let row = screen.row(2);
        assert!(screen.act(&row, AccessAction::Click));
        assert_eq!(*screen.t.clicks.borrow(), [(2, col)], "{frozen}, {right}");
    }
}

#[test]
fn only_what_works_is_offered() {
    let table = Table::builder()
        .columns(fitted_columns())
        .rows(uniform(2, 20.0))
        .frozen_columns(1)
        .sense_click(true)
        .header_text(|col| format!("H{col}"))
        .cell_text(|row, col| format!("r{row}c{col}"))
        .build(font());
    let mut app = App::new(Box::new(table));
    app.layout(Size::new(W, BODY_H));
    let nodes = AccessTree::new().update(&app, "Test").nodes;
    let actions = |name: &str| {
        let node = nodes.iter().find(|n| n.node.name.as_deref() == Some(name));
        node.unwrap().node.actions.clone()
    };
    use AccessActionKind::*;
    // No callbacks for clicks, and a frozen header needs no scrolling.
    assert_eq!(actions("H0"), []);
    assert_eq!(actions("H1"), [ScrollIntoView]);
    assert_eq!(actions("r0c0"), [ScrollIntoView]);
    assert_eq!(actions("r0c0, r0c1, r0c2"), [ScrollIntoView]);
}

#[test]
fn moving_to_a_row_makes_it_the_current_one() {
    let (current, moves, keys) = keyboard(Some(3));
    let mut screen = Screen::new(100, fitted_columns(), |b| b.keyboard(keys));
    assert!(screen.of_role(AccessRole::Table)[0].focusable);
    assert!(!screen.named("r3c0").focusable, "rows are moved to");
    // The current one first: that is only the focus.
    let row = screen.row(3);
    assert!(screen.act(&row, AccessAction::Focus));
    assert_eq!(screen.t.app.focused_widget_type_name(), Some("TableBody"));
    assert_eq!(screen.focus(), row.id);
    assert!(moves.borrow().is_empty());

    let below = screen.row(15);
    assert!(below.node.actions.contains(&AccessActionKind::Focus));
    assert!(screen.act(&below, AccessAction::Focus));
    assert_eq!(*moves.borrow(), [(15, false)]);
    assert_eq!(current.get(), Some(15));
    assert_eq!(screen.focus(), below.id, "the same row as before");
    assert_eq!(screen.t.offset.get(), 120.0, "in view, no further");
    // A key goes on from there.
    let keys = &mut screen.t.app;
    keys.on_key_down(crate::Key::ArrowDown, Default::default());
    screen.frame();
    assert_eq!(screen.focus(), screen.row(16).id);
}

/// The app may answer a move with other rows than it had.
#[test]
fn a_move_that_changes_the_rows_ends_on_the_row_moved_to() {
    let names: Rc<RefCell<Vec<&str>>> = Rc::new(RefCell::new(vec!["Ann", "Bob", "Cid", "Dan"]));
    let current = Rc::new(Cell::new(None));
    let (list, shown, moved) = (names.clone(), current.clone(), current.clone());
    let keys = TableKeyboard::new(
        move || shown.get(),
        move |to: RowMove| {
            // Cid becomes the first of two.
            let row = list.borrow()[to.row];
            *list.borrow_mut() = vec![row, "Eve"];
            moved.set(Some(0));
        },
    );
    let mut screen = named_rows_with(&names, true, |b| b.keyboard(keys));
    let cid = screen.row(2);
    assert!(screen.act(&cid, AccessAction::Focus));
    assert_eq!((current.get(), screen.rows().len()), (Some(0), 2));
    assert_eq!(screen.row(0).id, cid.id);
    assert_eq!(screen.focus(), cid.id);
    assert!(screen.act(&cid, AccessAction::Click));
    assert_eq!(*screen.t.clicks.borrow(), [(0, 1)]);
}

#[test]
fn a_row_is_scrolled_into_view_by_as_little_as_it_takes() {
    let mut screen = Screen::new(100, fitted_columns(), |b| b);
    let row = screen.row(15);
    assert!(screen.act(&row, AccessAction::ScrollIntoView));
    assert_eq!(screen.t.offset.get(), 120.0);
    assert_eq!(screen.row(15).id, row.id);
    assert!(screen.find("r25c0").is_some(), "the next ones follow");
    assert!(screen.act(&row, AccessAction::ScrollIntoView));
    assert_eq!(screen.t.offset.get(), 120.0);
    assert!(screen.t.clicks.borrow().is_empty());
    // Out of reach once it is no longer told of.
    screen.t.scroll_to_offset(1000.0);
    screen.frame();
    assert!(!screen.act(&row, AccessAction::Click));
}

#[test]
fn a_cell_is_scrolled_sideways_out_from_under_the_frozen_columns() {
    // 650 pixels in a view of 300, of which the first 80 are frozen.
    let columns = [80.0, 120.0, 100.0, 200.0, 150.0];
    let mut screen = Screen::new(100, wide(&columns), |b| b.frozen_columns(1));
    let mut show = |name: &str| {
        let node = screen.named(name);
        assert!(screen.act(&node, AccessAction::ScrollIntoView), "{name}");
        let at = screen.named(name).bounds;
        (at.x, at.x + at.width, screen.t.offset.get())
    };
    assert_eq!(show("r3c3"), (100.0, 300.0, 0.0), "from the right");
    assert_eq!(show("r3c2"), (80.0, 180.0, 0.0), "partly covered");
    assert_eq!(show("r3c4"), (150.0, 300.0, 0.0));
    assert_eq!(show("r3c0"), (0.0, 80.0, 0.0), "frozen");
    assert_eq!(show("r3c4").0, 150.0, "which moved nothing");
    assert_eq!(
        show("r15c1"),
        (80.0, 200.0, 120.0),
        "wholly covered, and below"
    );
    assert_eq!(show("H4"), (150.0, 300.0, 120.0), "by its header");
    // One too wide for the room beside them is shown from its left end.
    let mut screen = Screen::new(100, wide(&[80.0, 250.0, 200.0]), |b| b.frozen_columns(1));
    for right in [0.0, 100.0] {
        screen.t.scroll_right(right);
        screen.frame();
        let node = screen.named("r3c1");
        assert!(screen.act(&node, AccessAction::ScrollIntoView));
        let at = screen.named("r3c1").bounds;
        assert_eq!((at.x, at.width), (80.0, 250.0), "from {right}");
    }
    // Without frozen columns only the view's edges count.
    let mut screen = Screen::new(100, wide(&columns), |b| b);
    screen.t.scroll_right(100.0);
    screen.frame();
    let node = screen.named("r3c1");
    assert!(screen.act(&node, AccessAction::ScrollIntoView));
    assert_eq!(screen.named("r3c1").bounds.x, 0.0);
}

// ── Which row is which ──────────────────────────────────────────────────────

/// A table whose text and rows come from `names`, by the app's ids if
/// `with_ids`: a name's first letter.
fn named_rows(names: &Rc<RefCell<Vec<&'static str>>>, with_ids: bool) -> Screen {
    named_rows_with(names, with_ids, |b| b)
}

fn named_rows_with(
    names: &Rc<RefCell<Vec<&'static str>>>,
    with_ids: bool,
    configure: impl FnOnce(TableBuilder) -> TableBuilder,
) -> Screen {
    let (text, rows, ids) = (names.clone(), names.clone(), names.clone());
    Screen::new(0, fitted_columns(), move |b| {
        let b = configure(b)
            .rows_provider(Box::new(move || TableRows::Homogeneous {
                count: rows.borrow().len(),
                height: 20.0,
            }))
            .cell_text(move |row, col| format!("{}{col}", text.borrow()[row]));
        match with_ids {
            true => b.row_id(move |row| u64::from(ids.borrow()[row].as_bytes()[0])),
            false => b,
        }
    })
}

#[test]
fn after_a_sort_an_old_action_does_not_hit_another_row() {
    for with_ids in [false, true] {
        let names = Rc::new(RefCell::new(vec!["Ann", "Bob", "Cid"]));
        let mut screen = named_rows(&names, with_ids);
        let (bob, cell) = (screen.row(1), screen.named("Bob2"));
        *names.borrow_mut() = vec!["Cid", "Ann", "Bob"];
        // Before the next layout, and before the client hears of it.
        assert_eq!(screen.act(&bob, AccessAction::Click), with_ids);
        assert_eq!(
            screen.find("Bob0, Bob1, Bob2").map(|n| n.id == bob.id),
            Some(with_ids)
        );
        let kept = screen.rows().iter().any(|n| n.id == bob.id);
        assert_eq!(kept, with_ids, "nor is the row there now taken for it");
        assert_eq!(screen.act(&cell, AccessAction::Click), with_ids);
        let clicks: &[_] = if with_ids { &[(2, 1), (2, 2)] } else { &[] };
        assert_eq!(*screen.t.clicks.borrow(), clicks);
    }
}

#[test]
fn rows_that_are_gone_are_neither_read_nor_acted_on() {
    let names = Rc::new(RefCell::new(vec!["Ann", "Bob", "Cid"]));
    let mut screen = named_rows(&names, true);
    let (ann, cid) = (screen.row(0), screen.row(2));
    names.borrow_mut().truncate(1);
    assert!(!screen.act(&cid, AccessAction::Click));
    assert!(screen.act(&ann, AccessAction::Click));
    assert_eq!(*screen.t.clicks.borrow(), [(0, 1)]);
}

/// Neither the key nor the cell's own text can tell these rows apart; the
/// row's other cells do.
#[test]
fn after_a_sort_a_cell_like_the_one_told_is_not_clicked_in_another_row() {
    let names = Rc::new(RefCell::new(vec!["Ann", "Bob"]));
    let text = Rc::clone(&names);
    let mut screen = Screen::new(2, fitted_columns(), move |b| {
        b.cell_text(move |row, col| match col {
            0 => String::new(),
            1 => "open".to_owned(),
            _ => text.borrow()[row].to_owned(),
        })
    });
    let row = screen.row(0);
    let cell = screen.tree.node(row.children[1]).expect("told").clone();
    assert_eq!(cell.node.name.as_deref(), Some("open"));
    names.borrow_mut().reverse();
    assert!(!screen.act(&cell, AccessAction::Click), "it is Bob's now");
    assert!(screen.t.clicks.borrow().is_empty());
    // Told of it, the client can.
    assert!(screen.act(&cell, AccessAction::Click));
    assert_eq!(*screen.t.clicks.borrow(), [(0, 1)]);
}

#[test]
fn rows_with_the_same_id_are_not_acted_on() {
    let names = Rc::new(RefCell::new(vec!["Ann", "Abe", "Bob"]));
    let mut screen = named_rows(&names, true);
    for (row, done) in [(0, false), (1, false), (2, true)] {
        let node = screen.row(row);
        assert_eq!(screen.act(&node, AccessAction::Click), done, "{row}");
    }
}
