//! The tree view for a screen reader: which rows are told of, how they are
//! known from one update to the next, and what can be asked of them.

use super::*;
use crate::widgets::tree_view::TreeNode;
use crate::{Key, Modifiers, MouseButton, Point};

const ROW: f64 = 20.0;
/// Rows in the viewport.
const PAGE: usize = (VIEW.height / ROW) as usize;

/// "Docs" (open) holding "a.txt" and "b.txt", and "Src" (closed) holding
/// "main.rs".
fn files() -> TreeView {
    let mut tree = TreeView::new(font()).with_row_height(ROW);
    let docs = tree.add_root("Docs", NodeIcon::Folder);
    tree.expand(docs);
    tree.add_child(docs, "a.txt", NodeIcon::File);
    tree.add_child(docs, "b.txt", NodeIcon::File);
    let src = tree.add_root("Src", NodeIcon::Folder);
    tree.add_child(src, "main.rs", NodeIcon::File);
    tree
}

/// "Root" (open) holding "item 0" and on, `n` rows in all.
fn long(n: usize) -> TreeView {
    let mut tree = TreeView::new(font()).with_row_height(ROW);
    let root = tree.add_root("Root", NodeIcon::Folder);
    tree.expand(root);
    for i in 0..n - 1 {
        tree.add_child(root, format!("item {i}"), NodeIcon::File);
    }
    tree
}

/// The tree filling the window.
fn screen_of(tree: TreeView) -> Screen {
    Screen::of(Box::new(tree))
}

fn tree_view(screen: &mut Screen) -> &mut TreeView {
    let any = screen.app.root_mut().as_any_mut().expect("a widget");
    any.downcast_mut().expect("the tree")
}

fn events(screen: &mut Screen) -> Vec<TreeViewEvent> {
    tree_view(screen).take_events()
}

fn rows(screen: &Screen) -> Vec<AccessSnapshotNode> {
    let row = |n: &AccessSnapshotNode| n.node.role == AccessRole::TreeItem;
    screen.all().into_iter().filter(row).collect()
}

fn names(screen: &Screen) -> Vec<String> {
    let name = |n: AccessSnapshotNode| n.node.name.unwrap_or_default();
    rows(screen).into_iter().map(name).collect()
}

fn focus(screen: &Screen) -> AccessNodeId {
    screen.tree.full().expect("updated").focus
}

fn key(screen: &mut Screen, key: Key) {
    screen.app.on_key_down(key, Modifiers::default());
    screen.frame();
}

fn selection(cursor: usize) -> TreeViewEvent {
    let cursor = Some(cursor);
    TreeViewEvent::SelectionChanged { cursor }
}

#[test]
fn rows_say_their_depth_place_and_state() {
    let mut tree = files();
    tree.select_single(2);
    let screen = screen_of(tree);
    assert_eq!(
        screen.outline(),
        [
            "Tree -",
            "TreeItem Docs",
            "TreeItem a.txt",
            "TreeItem b.txt",
            "TreeItem Src"
        ],
        "each once, though a row is widgets too"
    );
    assert_eq!(screen.role(AccessRole::Tree).item_count, Some(4));
    let told = |name: &str| screen.named(name).node;
    assert_eq!(
        (told("Docs").level, told("a.txt").level),
        (Some(1), Some(2))
    );
    assert_eq!(told("Docs").expanded, Some(true));
    assert_eq!(told("Src").expanded, Some(false));
    assert_eq!(told("a.txt").expanded, None);
    assert_eq!(told("a.txt").selected, Some(false));
    assert_eq!(told("b.txt").selected, Some(true));
    assert_eq!(told("Src").position, Some(AccessPosition::new(3, 4)));
    use AccessActionKind::*;
    assert_eq!(told("a.txt").actions, [Click, ScrollIntoView, Focus]);
    assert!(told("Docs").actions.contains(&Collapse) && !told("Docs").actions.contains(&Expand));
    assert!(told("Src").actions.contains(&Expand) && !told("Src").actions.contains(&Collapse));
    let at = screen.named("b.txt").bounds;
    assert_eq!((at.x, at.y, at.height), (0.0, 2.0 * ROW, ROW));
}

#[test]
fn a_row_says_its_secondary_text_and_a_tip_that_adds_something() {
    let mut tree = files();
    tree.set_node_secondary_text(0, Some("8 MB".into()));
    tree.set_node_tooltip(0, Some("/home/Docs".into()));
    tree.set_node_tooltip(1, Some("a.txt".into()));
    tree.set_node_tooltip(2, Some("A draft".into()));
    let screen = screen_of(tree);
    let more = |name: &str| screen.named(name).node.description;
    assert_eq!(more("Docs").as_deref(), Some("8 MB, /home/Docs"));
    assert_eq!(more("a.txt"), None, "its name again");
    assert_eq!(more("b.txt").as_deref(), Some("A draft"));
    assert_eq!(more("Src"), None);
}

#[test]
fn a_huge_tree_tells_of_a_few_rows_and_counts_them_all() {
    let mut screen = screen_of(long(100_000));
    assert_eq!(rows(&screen).len(), 2 * PAGE, "the first and the next page");
    assert_eq!(screen.role(AccessRole::Tree).item_count, Some(100_000));
    tree_view(&mut screen).set_scroll_offset(50_000.0 * ROW);
    screen.frame();
    let middle = rows(&screen);
    assert_eq!(middle.len(), 3 * PAGE, "a page before and one after");
    let first = middle[0].node.position.expect("a place");
    assert_eq!(first, AccessPosition::new(50_000 - PAGE, 100_000));
    // The cursor's row is told of wherever it is, in its place.
    tree_view(&mut screen).set_cursor_node(Some(7));
    screen.frame();
    assert_eq!(rows(&screen).len(), 3 * PAGE + 1);
    assert_eq!(names(&screen)[0], "item 6");
    tree_view(&mut screen).set_cursor_node(Some(99_999));
    screen.frame();
    assert_eq!(
        names(&screen).last().map(String::as_str),
        Some("item 99998")
    );
}

#[test]
fn scrolling_moves_the_rows_told_and_keeps_those_that_stay() {
    let mut screen = screen_of(long(1000));
    let stays = screen.named("item 40").id;
    assert!(screen.find("item 70").is_none());
    // A reader at the edge asks for the row it stands on.
    assert!(screen.act(stays, AccessAction::ScrollIntoView));
    assert_eq!(screen.named("item 40").id, stays);
    assert!(screen.find("item 70").is_some());
    let window = screen.role(AccessRole::Window).bounds;
    assert!(window.contains(screen.named("item 40").bounds.center()));
    assert!(events(&mut screen).is_empty(), "it only scrolls");
    assert!(names(&screen).contains(&"Root".into()), "a page back");
    tree_view(&mut screen).set_scroll_offset(500.0 * ROW);
    screen.frame();
    assert!(screen.find("item 40").is_none());
    assert!(!screen.act(stays, AccessAction::Click), "no longer told of");
}

/// `files` without "a.txt" and with a folder "Art" on top, so that every row
/// has another index and place.
fn other_files() -> Vec<TreeNode> {
    let mut tree = files();
    tree.remove_node(1);
    let art = tree.add_root("Art", NodeIcon::Folder);
    tree.nodes[art].order = 0;
    tree.nodes[0].order = 1;
    tree.nodes
}

#[test]
fn a_row_is_the_same_when_the_app_builds_the_tree_anew() {
    let mut screen = screen_of(files());
    let ids = |s: &Screen| ["Docs", "b.txt", "Src"].map(|name| s.named(name).id);
    let before = ids(&screen);
    let a = screen.named("a.txt").id;
    tree_view(&mut screen).nodes = other_files();
    screen.frame();
    assert_eq!(names(&screen), ["Art", "Docs", "b.txt", "Src"]);
    assert_eq!(ids(&screen), before);
    assert!(!screen.act(a, AccessAction::Click));
    assert!(screen.act(before[2], AccessAction::Expand));
    assert_eq!(events(&mut screen), [TreeViewEvent::Expanded(2)]);
}

#[test]
fn an_action_before_the_next_layout_is_for_the_row_named_or_refused() {
    let mut acted = Vec::new();
    for name in ["Docs", "a.txt", "b.txt", "Src"] {
        let mut screen = screen_of(files());
        let id = screen.named(name).id;
        tree_view(&mut screen).nodes = other_files();
        let click = AccessAction::Click;
        let done = screen.tree.perform(&mut screen.app, id, &click);
        let tree = tree_view(&mut screen);
        let selected = tree.selected_nodes();
        let selected: Vec<_> = selected.iter().map(|&i| &tree.nodes[i].label).collect();
        match done {
            true => {
                assert_eq!(selected, [name]);
                acted.push(name);
            }
            false => assert!(selected.is_empty(), "{name}"),
        }
    }
    assert!(acted.contains(&"b.txt"), "{acted:?}");
    assert!(!acted.contains(&"a.txt"), "it is gone");
}

#[test]
fn rows_with_one_label_are_told_apart() {
    // Two folders "src", each with two files "mod.rs".
    let mut tree = TreeView::new(font()).with_row_height(ROW);
    for _ in 0..2 {
        let src = tree.add_root("src", NodeIcon::Folder);
        tree.expand(src);
        tree.add_child(src, "mod.rs", NodeIcon::File);
        tree.add_child(src, "mod.rs", NodeIcon::File);
    }
    let mut screen = screen_of(tree);
    let ids: std::collections::HashSet<_> = rows(&screen).iter().map(|n| n.id).collect();
    assert_eq!(ids.len(), 6);
    let last = rows(&screen)[5].id;
    assert!(screen.act(last, AccessAction::Click));
    assert_eq!(tree_view(&mut screen).selected_nodes(), [5]);
}

/// An open folder "Box" for each of `cubes` children "Cube", each holding a
/// "Part", and a "Ball" at the end.
fn cubes(cubes: usize) -> Vec<TreeNode> {
    let mut tree = TreeView::new(font());
    let parent = tree.add_root("Box", NodeIcon::Folder);
    tree.expand(parent);
    for _ in 0..cubes {
        let cube = tree.add_child(parent, "Cube", NodeIcon::Folder);
        tree.expand(cube);
        tree.add_child(cube, "Part", NodeIcon::File);
    }
    tree.add_child(parent, "Ball", NodeIcon::File);
    tree.nodes
}

#[test]
fn a_namesake_coming_or_going_makes_the_others_new_rows() {
    // Nobody can say which "Cube" is left, or which came.
    for (before, after, laid_out) in [
        (2, 1, false),
        (2, 1, true),
        (1, 2, false),
        (1, 2, true),
        (3, 2, true),
    ] {
        let case = format!("{before} {after} {laid_out}");
        let mut tree = TreeView::new(font()).with_row_height(ROW);
        tree.nodes = cubes(before);
        let mut screen = screen_of(tree);
        let (same, namesakes): (Vec<_>, Vec<_>) = rows(&screen)
            .into_iter()
            .partition(|n| matches!(n.node.name.as_deref(), Some("Box" | "Ball")));
        assert_eq!(namesakes.len(), 2 * before);
        tree_view(&mut screen).nodes = cubes(after);
        if laid_out {
            screen.frame();
        }
        for row in namesakes {
            assert!(!screen.act(row.id, AccessAction::Click), "{case}");
        }
        assert!(events(&mut screen).is_empty(), "{case}");
        for row in same.iter().filter(|_| laid_out) {
            assert!(screen.act(row.id, AccessAction::Click), "{case}");
        }
    }
}

#[test]
fn a_click_is_one_press_of_the_mouse() {
    let mut tree = files();
    tree.drag_enabled = true;
    let mut screen = screen_of(tree);
    assert!(screen.click("a.txt"));
    assert_eq!(events(&mut screen), [selection(1)]);
    assert!(screen.click("Docs"));
    assert_eq!(events(&mut screen), [selection(0)]);
    assert_eq!(screen.named("Docs").node.expanded, Some(true));
    assert!(screen.click("Docs"));
    assert_eq!(events(&mut screen), [], "it is selected already");
    let docs = screen.named("Docs").id;
    assert!(screen.act(docs, AccessAction::Focus));
    key(&mut screen, Key::Enter);
    let opened = [TreeViewEvent::Collapsed(0), TreeViewEvent::Activated(0)];
    assert_eq!(events(&mut screen), opened, "Enter is what activates");
    key(&mut screen, Key::Enter);
    events(&mut screen);
    // One of several selected is selected alone.
    tree_view(&mut screen).nodes[1].is_selected = true;
    assert!(screen.click("Docs"));
    assert_eq!(events(&mut screen), [selection(0)]);
    // No drag was begun: a move far off drags nothing, and a press works.
    screen.app.on_mouse_move(100.0, 200.0);
    screen.frame();
    assert_eq!(names(&screen).len(), 4);
    let at = screen.named("b.txt").bounds.center();
    let none = Modifiers::default();
    screen
        .app
        .on_mouse_down(at.x, at.y, MouseButton::Left, none);
    screen.app.on_mouse_up(at.x, at.y, MouseButton::Left, none);
    assert_eq!(events(&mut screen), [selection(2)]);
}

#[test]
fn a_click_opens_a_folder_where_a_press_does() {
    let mut tree = files();
    tree.toggle_on_row_click = true;
    let mut screen = screen_of(tree);
    assert!(screen.click("Src"));
    let opened = [TreeViewEvent::Expanded(3), selection(3)];
    assert_eq!(events(&mut screen), opened);
    assert!(screen.find("main.rs").is_some());
    assert!(screen.click("Src"));
    assert_eq!(events(&mut screen), [TreeViewEvent::Collapsed(3)]);
}

#[test]
fn expanding_and_collapsing_tell_the_app() {
    let mut screen = screen_of(files());
    let (docs, src) = (screen.named("Docs").id, screen.named("Src").id);
    assert!(!screen.act(src, AccessAction::Collapse), "it is closed");
    assert!(screen.act(src, AccessAction::Expand));
    assert_eq!(events(&mut screen), [TreeViewEvent::Expanded(3)]);
    assert_eq!(names(&screen).len(), 5);
    assert_eq!(screen.role(AccessRole::Tree).item_count, Some(5));
    // The cursor stays, unless its row is hidden.
    assert!(screen.click("a.txt"));
    events(&mut screen);
    assert!(screen.act(src, AccessAction::Collapse));
    assert_eq!(events(&mut screen), [TreeViewEvent::Collapsed(3)]);
    assert!(screen.act(docs, AccessAction::Collapse));
    let collapsed = [TreeViewEvent::Collapsed(0), selection(0)];
    assert_eq!(events(&mut screen), collapsed);
    assert_eq!(names(&screen), ["Docs", "Src"]);
}

#[test]
fn the_focus_is_the_cursors_row_and_moves_it_as_the_arrows_do() {
    let mut screen = screen_of(long(1000));
    let tree = screen.role(AccessRole::Tree).id;
    assert!(screen.act(tree, AccessAction::Focus));
    assert_eq!(focus(&screen), tree, "no cursor yet");
    let far = screen.named("item 40").id;
    assert!(screen.act(far, AccessAction::Focus));
    assert_eq!(focus(&screen), far);
    assert_eq!(events(&mut screen), [selection(41)]);
    assert_eq!(screen.named("item 40").node.selected, Some(true));
    let window = screen.role(AccessRole::Window).bounds;
    assert!(window.contains(screen.named("item 40").bounds.center()));
    key(&mut screen, Key::ArrowDown);
    assert_eq!(focus(&screen), screen.named("item 41").id);
    // Hidden with its folder, by the app: no row has the focus.
    tree_view(&mut screen).collapse(0);
    screen.frame();
    assert_eq!(focus(&screen), tree);
}

#[test]
fn a_row_dragged_away_is_not_among_the_rows() {
    let mut tree = files();
    tree.drag_enabled = true;
    let mut screen = screen_of(tree);
    let at = screen.named("a.txt").bounds.center();
    let none = Modifiers::default();
    screen
        .app
        .on_mouse_down(at.x, at.y, MouseButton::Left, none);
    screen.app.on_mouse_move(at.x, at.y + 30.0);
    screen.frame();
    assert_eq!(names(&screen), ["Docs", "b.txt", "Src"]);
    assert_eq!(screen.role(AccessRole::Tree).item_count, Some(3));
    assert_eq!(screen.named("b.txt").bounds.y, ROW, "where it is drawn");
    screen
        .app
        .on_mouse_up(at.x, at.y + 30.0, MouseButton::Left, none);
    screen.frame();
    assert_eq!(names(&screen).len(), 4);
}

#[test]
fn nodes_the_app_has_removed_are_no_rows() {
    let mut screen = screen_of(files());
    assert!(screen.click("Src"));
    let src = screen.named("Src").id;
    let tree = tree_view(&mut screen);
    tree.nodes.truncate(2);
    // Not laid out again: the rows of before, two of them gone.
    screen.tree.update(&screen.app, "Test");
    assert_eq!(names(&screen), ["Docs", "a.txt"]);
    assert!(!screen.act(src, AccessAction::Click));
    let docs = screen.named("Docs").id;
    tree_view(&mut screen).nodes.clear();
    for action in [AccessAction::Click, AccessAction::Collapse] {
        assert!(!screen.tree.perform(&mut screen.app, docs, &action));
    }
    screen.frame();
    assert_eq!(screen.outline(), ["Tree -"]);
}

#[test]
fn a_mouse_press_finds_the_row_where_it_is_told() {
    let mut screen = screen_of(long(1000));
    tree_view(&mut screen).set_scroll_offset(333.0);
    screen.frame();
    let at: Point = screen.named("item 30").bounds.center();
    let none = Modifiers::default();
    screen
        .app
        .on_mouse_down(at.x, at.y, MouseButton::Left, none);
    screen.app.on_mouse_up(at.x, at.y, MouseButton::Left, none);
    assert_eq!(events(&mut screen), [selection(31)]);
}

/// How long describing 100,000 rows takes, all below one root, the worst case
/// for telling namesakes apart; run with
/// `cargo test -p agg-gui --release access_tests -- --ignored --nocapture`.
#[test]
#[ignore = "timing"]
fn describing_a_huge_tree_timing() {
    let mut screen = screen_of(long(100_000));
    for (place, offset) in [("top", 0.0), ("end", 1e9)] {
        tree_view(&mut screen).set_scroll_offset(offset);
        screen.frame();
        let start = std::time::Instant::now();
        for _ in 0..100 {
            std::hint::black_box(tree_view(&mut screen).access_node());
        }
        println!("describe, at the {place}: {:?}", start.elapsed() / 100);
        let start = std::time::Instant::now();
        for _ in 0..100 {
            screen.tree.update(&screen.app, "Test");
        }
        println!("whole update, at the {place}: {:?}", start.elapsed() / 100);
        let start = std::time::Instant::now();
        for _ in 0..100 {
            screen.app.layout(VIEW);
        }
        println!("layout, at the {place}: {:?}", start.elapsed() / 100);
    }
}
