//! What is spoken though the focus is elsewhere (`AccessNode::live`): what
//! AccessKit's adapters announce, by their own rules, as the user types in a
//! field with a list of suggestions.

use std::sync::Arc;

use accesskit::Live;
use accesskit_consumer::{common_filter, FilterResult, NodeRef, Tree, TreeChangeHandler};
use agg_gui::access::{AccessNode, AccessRole, AccessTree, AccessVirtualChild};
use agg_gui::text::Font;
use agg_gui::widgets::{TextSuggestion, TextSuggestionController, TextSuggestionList};
use agg_gui::{App, Key, Modifiers, Rect, TextField};

use super::super::mapping::{described_node, tree_update};
use super::{Probe, VIEW};

/// The announcements of one update.
#[derive(Default)]
struct Announced {
    /// `event.rs` of accesskit_macos and `adapter.rs` of accesskit_windows: a
    /// live node that appears, or whose words or liveness change.
    macos_and_windows: Vec<String>,
    /// `adapter.rs` and `node.rs` of accesskit_atspi_common: one that appears,
    /// or whose words change.
    linux: Vec<String>,
}

fn is_told(node: &NodeRef) -> bool {
    common_filter(node) == FilterResult::Include
}

fn words(node: &NodeRef) -> Option<String> {
    match node.label_comes_from_value() {
        true => node.value(),
        false => node.label(),
    }
}

impl TreeChangeHandler for Announced {
    fn node_added(&mut self, node: &NodeRef) {
        if is_told(node) && node.live() != Live::Off {
            self.macos_and_windows.extend(words(node));
            self.linux.extend(words(node));
        }
    }
    fn node_updated(&mut self, old: &NodeRef, new: &NodeRef) {
        if !is_told(new) || new.live() == Live::Off {
            return;
        }
        let changed = words(old) != words(new) || !is_told(old);
        if changed || old.live() != new.live() {
            self.macos_and_windows.extend(words(new));
        }
        if changed {
            self.linux.push(words(new).unwrap_or_default());
        }
    }
    fn focus_moved(&mut self, _old: Option<&NodeRef>, _new: Option<&NodeRef>) {}
    fn node_removed(&mut self, _node: &NodeRef) {}
}

/// An app, and the tree a platform adapter keeps of it.
struct Listener {
    app: App,
    ours: AccessTree,
    theirs: Tree,
}

impl Listener {
    fn new(mut app: App) -> Self {
        app.layout(VIEW);
        let mut ours = AccessTree::new();
        let theirs = Tree::new(tree_update(&ours.update(&app, "Title"), true), true);
        Self { app, ours, theirs }
    }

    /// What every platform announces after `key`.
    #[track_caller]
    fn press(&mut self, key: Key) -> Vec<String> {
        self.app.on_key_down(key, Modifiers::default());
        self.app.layout(VIEW);
        let update = tree_update(&self.ours.update(&self.app, "Title"), false);
        let mut announced = Announced::default();
        self.theirs
            .update_and_process_changes(update, &mut announced);
        assert_eq!(announced.macos_and_windows, announced.linux);
        announced.linux
    }
}

#[test]
fn the_suggestion_enter_would_take_is_announced_once() {
    let font = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
    let font = Arc::new(Font::from_slice(font).expect("the demo font"));
    let list = TextSuggestionController::new(|text: &str, caret: usize| {
        let words = ["apple", "apricot", "avocado"].into_iter();
        let words = words.filter(|word| caret > 0 && word.starts_with(text));
        let rows = words.map(|word| TextSuggestion::new(word).with_detail(word.len().to_string()));
        TextSuggestionList::new(0, caret, rows.collect())
    });
    let field = TextField::new(font).with_text_suggestions(list);
    let mut listener = Listener::new(App::new(Box::new(field)));
    let none: [&str; 0] = [];
    assert_eq!(listener.press(Key::Tab), none);
    assert_eq!(listener.press(Key::Char('a')), ["apple, 5"]);
    assert_eq!(listener.press(Key::Char('p')), none, "still that row");
    assert_eq!(listener.press(Key::ArrowDown), none, "the focus says it");
    // Typing goes back to the text, and here to another first row.
    assert_eq!(listener.press(Key::Char('r')), ["apricot, 7"]);
    assert_eq!(listener.press(Key::Backspace), ["apple, 5"]);
    assert_eq!(listener.press(Key::Escape), none);
    assert_eq!(listener.press(Key::Backspace), none);
    assert_eq!(listener.press(Key::Char('v')), ["avocado, 7"], "it opens");
}

/// AccessKit takes what is in a live node for live too; agg-gui means the node
/// alone.
#[test]
fn what_is_in_a_live_node_is_not_live() {
    let live = AccessNode::new(AccessRole::ListBox)
        .with_name("Best")
        .with_live(true);
    assert_eq!(described_node(&live).live(), Some(Live::Polite));
    let row = AccessNode::new(AccessRole::ListBoxOption).with_name("Row");
    let row = AccessVirtualChild::new(1, Rect::new(0.0, 0.0, 9.0, 9.0), row);
    let probe = Probe::new(Some(live.with_virtual_child(row)));
    let listener = Listener::new(App::new(Box::new(probe)));
    let node = listener.theirs.state().root().children().next();
    let node = node.expect("the list");
    assert!(is_told(&node));
    assert_eq!(
        (node.live(), words(&node).as_deref()),
        (Live::Polite, Some("Best"))
    );
    let row = node.children().next().expect("the row");
    assert_eq!(
        (row.live(), words(&row).as_deref()),
        (Live::Off, Some("Row"))
    );
}
