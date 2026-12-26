//! Actions a client asks for: done on the live widget, or refused.

use super::*;

type Log = Rc<RefCell<Vec<String>>>;

/// `p`, noting each action it is asked for in `log`.
fn logging(p: Probe, log: &Log) -> Probe {
    let log = Rc::clone(log);
    let name = p
        .node
        .as_ref()
        .and_then(|n| n.name.clone())
        .unwrap_or_default();
    p.on_action(move |_, action, part| {
        log.borrow_mut().push(match part {
            Some(key) => format!("{name}/{key} {action:?}"),
            None => format!("{name} {action:?}"),
        });
        true
    })
}

/// `app`'s tree and the id of the node `name`.
fn tree_and_id(app: &App, name: &str) -> (AccessTree, AccessNodeId) {
    let mut tree = AccessTree::new();
    let id = named(&tree.update(app, "Test"), name).id;
    (tree, id)
}

#[test]
fn an_action_reaches_the_widget_and_asks_for_a_frame() {
    let log = Log::default();
    let mut app = app_of(vec![plain(vec![logging(button("A"), &log)])]);
    let (mut tree, id) = tree_and_id(&app, "A");
    crate::animation::clear_draw_request();
    assert!(tree.perform(&mut app, id, &AccessAction::Click));
    assert_eq!(*log.borrow(), ["A Click"]);
    assert!(crate::animation::wants_draw());
    assert!(!app.has_focus(), "a click moves no focus");
}

#[test]
fn a_handler_can_ask_where_it_is_in_the_window() {
    let seen = Rc::new(Cell::new(None));
    let put = Rc::clone(&seen);
    let b = button("A")
        .at(3.0, 4.0, 10.0, 10.0)
        .on_action(move |_, _, _| {
            put.set(crate::event_rect_to_root(Rect::new(0.0, 0.0, 10.0, 10.0)));
            true
        });
    let mut app = app_of(vec![plain(vec![b]).at(20.0, 30.0, 50.0, 50.0)]);
    let (mut tree, id) = tree_and_id(&app, "A");
    assert!(tree.perform(&mut app, id, &AccessAction::Click));
    assert_eq!(seen.get(), Some(Rect::new(23.0, 34.0, 10.0, 10.0)));
}

#[test]
fn focus_is_moved_by_the_app_and_shown() {
    let log = Log::default();
    let mut app = app_of(vec![logging(button("A"), &log), logging(button("B"), &log)]);
    let (mut tree, id) = tree_and_id(&app, "B");
    assert!(tree.perform(&mut app, id, &AccessAction::Focus));
    assert_eq!(app.focused_path(), Some(&[1][..]));
    assert!(
        root_children(&mut app)[1]
            .widget_base()
            .unwrap()
            .focus_visible
    );
    assert!(log.borrow().is_empty(), "the widget is not asked");
    assert_eq!(tree.update(&app, "Test").focus, id);
}

#[test]
fn a_virtual_child_is_named_to_its_widget() {
    let log = Log::default();
    let option = |key| AccessVirtualChild {
        key,
        bounds: Rect::new(0.0, 0.0, 5.0, 5.0),
        node: AccessNode::new(AccessRole::RadioButton)
            .with_name(format!("option {key}"))
            .with_action(AccessActionKind::Click)
            .with_action(AccessActionKind::Focus),
    };
    let node = AccessNode::new(AccessRole::RadioGroup)
        .with_name("group")
        .with_virtual_child(option(7))
        .with_virtual_child(option(8))
        .with_active_child(Some(7));
    let group = Probe {
        focusable: true,
        ..probe(Some(node))
    };
    let mut app = app_of(vec![logging(group, &log)]);
    let (mut tree, seven) = tree_and_id(&app, "option 7");
    let eight = named(&tree.full().unwrap(), "option 8").id;
    assert!(tree.perform(&mut app, eight, &AccessAction::Click));
    assert!(tree.perform(&mut app, seven, &AccessAction::Focus));
    assert_eq!(app.focused_path(), Some(&[0][..]));
    assert!(tree.perform(&mut app, eight, &AccessAction::Focus));
    assert_eq!(*log.borrow(), ["group/8 Click", "group/8 Focus"]);
}

#[test]
fn what_cannot_be_done_is_refused() {
    let log = Log::default();
    let hiding = logging(button("hiding"), &log);
    let visible = Rc::clone(&hiding.visible);
    let slider = AccessNode::new(AccessRole::Slider)
        .with_name("slider")
        .with_action(AccessActionKind::SetValue);
    let mut app = app_of(vec![
        hiding,
        logging(
            Probe {
                enabled: false,
                ..button("off")
            },
            &log,
        ),
        Probe {
            blocks: true,
            ..plain(vec![logging(button("blocked"), &log)])
        },
        logging(probe(Some(slider)), &log),
        button("deaf"),
    ]);
    let mut tree = AccessTree::new();
    let all = tree.update(&app, "Test");
    let mut ask = |name: &str, action| tree.perform(&mut app, named(&all, name).id, &action);
    assert!(!ask("Test", AccessAction::Click), "the window");
    for name in ["off", "blocked"] {
        assert!(!ask(name, AccessAction::Click), "{name}");
        assert!(!ask(name, AccessAction::Focus), "{name}");
    }
    assert!(!ask("hiding", AccessAction::Increment), "not listed");
    assert!(!ask("slider", AccessAction::Focus), "not focusable");
    assert!(!ask("slider", AccessAction::SetValue(f64::NAN)));
    assert!(!ask("deaf", AccessAction::Click), "the widget declined");
    visible.set(false);
    assert!(
        !ask("hiding", AccessAction::Click),
        "hidden since the update"
    );
    assert!(log.borrow().is_empty());
    assert!(ask("slider", AccessAction::SetValue(2.0)));
    assert_eq!(*log.borrow(), ["slider SetValue(2.0)"]);
}

#[test]
fn nothing_behind_an_active_modal_can_be_used() {
    let log = Log::default();
    // One modal says it is one, the other does not: the second leaves the
    // widgets behind it reported, but input still does not reach them.
    for says_so in [true, false] {
        let node = AccessNode::new(AccessRole::Dialog).with_modal(says_so);
        let sheet = probe(Some(node)).holding(vec![logging(button("OK"), &log)]);
        let mut app = app_of(vec![logging(button("behind"), &log)]);
        let (mut tree, behind) = tree_and_id(&app, "behind");
        root_children(&mut app).push(Box::new(Probe {
            modal: true,
            ..sheet
        }));
        assert!(!tree.perform(&mut app, behind, &AccessAction::Click));
        assert!(!tree.perform(&mut app, behind, &AccessAction::Focus));
        tree.update(&app, "Test");
        let ok = named(&tree.full().unwrap(), "OK").id;
        assert!(tree.perform(&mut app, ok, &AccessAction::Click));
    }
    assert_eq!(*log.borrow(), ["OK Click", "OK Click"]);
}

#[test]
fn the_widget_is_found_after_a_move_and_missed_after_it_is_gone() {
    let log = Log::default();
    let mut app = app_of(vec![logging(button("A"), &log), logging(button("B"), &log)]);
    let (mut tree, b) = tree_and_id(&app, "B");
    root_children(&mut app).reverse();
    assert!(tree.perform(&mut app, b, &AccessAction::Click));
    assert_eq!(*log.borrow(), ["B Click"]);
    root_children(&mut app).remove(0);
    assert!(!tree.perform(&mut app, b, &AccessAction::Click));
    assert_eq!(log.borrow().len(), 1);
    // The change made while performing is still told.
    assert_eq!(tree.update(&app, "Test").nodes[0].children.len(), 1);
}

#[test]
fn another_widget_that_took_the_place_is_not_used_instead() {
    let log = Log::default();
    let mut app = app_of(vec![logging(button("Delete one"), &log)]);
    let (mut tree, id) = tree_and_id(&app, "Delete one");
    root_children(&mut app).clear();
    root_children(&mut app).push(Box::new(logging(button("Delete two"), &log)));
    assert!(!tree.perform(&mut app, id, &AccessAction::Click));
    let update = tree.update(&app, "Test");
    assert!(!tree.perform(&mut app, id, &AccessAction::Click));
    assert!(log.borrow().is_empty());
    let id = named(&update, "Delete two").id;
    assert!(tree.perform(&mut app, id, &AccessAction::Click));
    assert_eq!(*log.borrow(), ["Delete two Click"]);
}

#[test]
fn a_callback_may_rebuild_the_tree() {
    let node = AccessNode::new(AccessRole::Group)
        .with_name("list")
        .with_action(AccessActionKind::Click);
    let list = probe(Some(node))
        .holding(vec![button("old 1"), button("old 2")])
        .on_action(|children, _, _| {
            children.clear();
            children.push(Box::new(label("new")));
            true
        });
    let mut app = app_of(vec![list]);
    let (mut tree, id) = tree_and_id(&app, "list");
    let old = named(&tree.full().unwrap(), "old 2").id;
    assert!(tree.perform(&mut app, old, &AccessAction::Focus));
    assert!(tree.perform(&mut app, id, &AccessAction::Click));
    app.layout(VIEW);
    let update = tree.update(&app, "Test");
    assert_eq!(update.focus, update.root, "the focused button is gone");
    assert!(!tree.perform(&mut app, old, &AccessAction::Click));
    assert_eq!(
        outline(&tree.full().unwrap()),
        ["0 Window Test", "1 Group list", "2 Label new"]
    );
}

/// A list row's button called `name`, noting `row` in `log` when clicked.
fn row_button(name: &str, row: &str, log: &Log) -> Probe {
    let log = Rc::clone(log);
    let row = row.to_string();
    button(name).on_action(move |_, _, _| {
        log.borrow_mut().push(row.clone());
        true
    })
}

/// Rows whose buttons can't be told apart: named alike, or not named.
const ALIKE: [&str; 2] = ["Delete", ""];

#[test]
fn a_rebuilt_row_that_looks_the_same_is_not_used_instead() {
    for name in ALIKE {
        for has_base in [true, false] {
            let log = Log::default();
            let rows = |rows: &[&str]| -> Vec<Probe> {
                let one = |row: &&str| {
                    let b = row_button(name, row, &log);
                    let base = b.base.clone().filter(|_| has_base);
                    Probe { base, ..b }
                };
                rows.iter().map(one).collect()
            };
            let mut app = app_of(rows(&["one", "two", "three"]));
            let mut tree = AccessTree::new();
            let ids = tree.update(&app, "Test").nodes[0].children.clone();
            rebuild_in_place(root_children(&mut app), rows(&["two", "three"]));
            for _twice in 0..2 {
                for &id in &ids {
                    assert!(!tree.perform(&mut app, id, &AccessAction::Click));
                }
            }
            assert!(log.borrow().is_empty(), "{name:?} {has_base}: {log:?}");
            // The client may still mean "one" by an old id after the update,
            // which tells it of rows it can use, under ids of their own.
            tree.update(&app, "Test");
            for &id in &ids {
                assert!(!tree.perform(&mut app, id, &AccessAction::Click));
            }
            assert!(log.borrow().is_empty(), "{name:?} {has_base}: {log:?}");
            let ids = tree.full().unwrap().nodes[0].children.clone();
            assert!(tree.perform(&mut app, ids[0], &AccessAction::Click));
            assert_eq!(*log.borrow(), ["two"]);
        }
    }
}

#[test]
fn a_button_in_a_rebuilt_row_is_not_used_instead() {
    let log = Log::default();
    let row = |row: &str| {
        probe(Some(AccessNode::new(AccessRole::Group)))
            .holding(vec![row_button("Delete", row, &log)])
    };
    let mut app = app_of(vec![row("one"), row("two")]);
    let (mut tree, id) = tree_and_id(&app, "Delete");
    rebuild_in_place(root_children(&mut app), vec![row("two")]);
    assert!(!tree.perform(&mut app, id, &AccessAction::Click));
    tree.update(&app, "Test");
    assert!(!tree.perform(&mut app, id, &AccessAction::Click));
    assert!(log.borrow().is_empty());
}

#[test]
fn a_lone_row_replaced_is_used_only_once_the_client_has_heard() {
    let log = Log::default();
    let rows = |row: &str| vec![label(row), row_button("Delete", row, &log)];
    let mut app = app_of(rows("one"));
    let (mut tree, id) = tree_and_id(&app, "Delete");
    rebuild_in_place(root_children(&mut app), rows("two"));
    assert!(!tree.perform(&mut app, id, &AccessAction::Click));
    assert!(log.borrow().is_empty());
    assert_eq!(sole_name(&tree.update(&app, "Test")), "two");
    assert!(tree.perform(&mut app, id, &AccessAction::Click));
    assert_eq!(*log.borrow(), ["two"]);
}

/// The name of the only node in `update`.
fn sole_name(update: &AccessUpdate) -> &str {
    assert_eq!(update.nodes.len(), 1);
    update.nodes[0].node.name.as_deref().expect("a name")
}

#[test]
fn a_button_rebuilt_by_its_own_click_goes_on_working() {
    let log = Log::default();
    let count = |n: usize| vec![label(&format!("{n}")), logging(button("+1"), &log)];
    let mut app = app_of(count(0));
    let (mut tree, id) = tree_and_id(&app, "+1");
    for n in 1..4 {
        assert!(tree.perform(&mut app, id, &AccessAction::Click));
        rebuild_in_place(root_children(&mut app), count(n));
        assert_eq!(sole_name(&tree.update(&app, "Test")), n.to_string());
    }
    assert_eq!(log.borrow().len(), 3);
}

#[test]
fn rows_that_only_moved_are_told_apart() {
    for name in ALIKE {
        let log = Log::default();
        let rows = ["one", "two", "three"].map(|row| row_button(name, row, &log));
        let mut app = app_of(rows.into());
        let mut tree = AccessTree::new();
        let ids = tree.update(&app, "Test").nodes[0].children.clone();
        root_children(&mut app).remove(0);
        root_children(&mut app).reverse();
        assert!(!tree.perform(&mut app, ids[0], &AccessAction::Click));
        assert!(tree.perform(&mut app, ids[1], &AccessAction::Click));
        assert!(tree.perform(&mut app, ids[2], &AccessAction::Click));
        assert_eq!(*log.borrow(), ["two", "three"]);
    }
}

#[test]
fn a_part_of_a_widget_replaced_as_the_focus_came_is_not_asked() {
    let log = Log::default();
    let group = |tag: &str| {
        let part = |key| {
            let node = AccessNode::new(AccessRole::RadioButton)
                .with_name(format!("option {key}"))
                .with_action(AccessActionKind::Focus);
            let bounds = Rect::new(0.0, 0.0, 5.0, 5.0);
            AccessVirtualChild { key, bounds, node }
        };
        let node = AccessNode::new(AccessRole::RadioGroup)
            .with_name(tag)
            .with_virtual_child(part(1))
            .with_virtual_child(part(2))
            .with_active_child(Some(1));
        logging(
            Probe {
                focusable: true,
                ..probe(Some(node))
            },
            &log,
        )
    };
    let mut replacement = Some(group("new"));
    let holder = Probe {
        on_focus_below: Some(Box::new(move |children| {
            if let Some(new) = replacement.take() {
                children[0] = Box::new(new);
            }
        })),
        ..plain(vec![group("old")])
    };
    let mut app = app_of(vec![holder]);
    let (mut tree, two) = tree_and_id(&app, "option 2");
    assert!(!tree.perform(&mut app, two, &AccessAction::Focus));
    assert!(log.borrow().is_empty(), "{log:?}");
}

/// Tabs over a page that is the button "Page", noting what they are asked.
fn tabs_over_page(names: &Rc<RefCell<Vec<&'static str>>>, log: &Log) -> Probe {
    let list = AccessNode::new(AccessRole::TabList).with_name("tabs");
    let tabs = Probe {
        tabs: Some(Rc::clone(names)),
        ..probe(Some(list)).holding(vec![button("Page")])
    };
    logging(tabs, log)
}

#[test]
fn a_tab_that_moved_as_the_focus_left_the_page_is_not_pressed() {
    for (goes, done) in [(None, true), (Some("b"), false), (Some("c"), true)] {
        let log = Log::default();
        let names = Rc::new(RefCell::new(vec!["a", "b", "c"]));
        let left = Rc::clone(&names);
        let tabs = Probe {
            on_blur_below: Some(Box::new(move |_| {
                left.borrow_mut().retain(|name| Some(*name) != goes);
            })),
            ..tabs_over_page(&names, &log)
        };
        let mut app = app_of(vec![tabs]);
        tab(&mut app, 1);
        assert_eq!(app.focused_path(), Some(&[0, 0][..]));
        let (mut tree, b) = tree_and_id(&app, "b");
        let click = AccessAction::Click;
        assert_eq!(tree.perform(&mut app, b, &click), done, "{goes:?}");
        assert_eq!(log.borrow().len(), usize::from(done), "{log:?}");
        assert!(!app.has_focus());
    }
}

#[test]
fn tabs_replaced_as_the_focus_left_their_page_are_not_pressed() {
    let log = Log::default();
    let names = Rc::new(RefCell::new(vec!["a", "b"]));
    let mut replacement = Some(tabs_over_page(&names, &log));
    let holder = Probe {
        on_blur_below: Some(Box::new(move |children| {
            if let Some(new) = replacement.take() {
                children[0] = Box::new(new);
            }
        })),
        ..plain(vec![tabs_over_page(&names, &log)])
    };
    let mut app = app_of(vec![holder]);
    tab(&mut app, 1);
    let (mut tree, b) = tree_and_id(&app, "b");
    assert!(!tree.perform(&mut app, b, &AccessAction::Click));
    assert!(log.borrow().is_empty(), "{log:?}");
}

/// A list of rows 7 (the active one) and 8 that takes no focus itself, and
/// holds a hidden widget and `inside`, which do.
fn folding_list(inside: Probe, log: &Log) -> Probe {
    let row = |key| {
        let node = AccessNode::new(AccessRole::ListBoxOption)
            .with_name(format!("row {key}"))
            .with_action(AccessActionKind::Focus);
        AccessVirtualChild::new(key, Rect::new(0.0, 0.0, 5.0, 5.0), node)
    };
    let node = AccessNode::new(AccessRole::ListBox)
        .with_name("list")
        .with_children_folded()
        .with_virtual_child(row(7))
        .with_virtual_child(row(8))
        .with_active_child(Some(7));
    let hidden = button("hidden");
    hidden.visible.set(false);
    logging(
        probe(Some(node)).holding(vec![hidden, plain(vec![inside])]),
        log,
    )
}

#[test]
fn a_widget_folded_into_another_takes_the_focus_asked_for_that_one() {
    for asked in ["list", "row 7", "row 8"] {
        let log = Log::default();
        let list = folding_list(logging(button("inside"), &log), &log);
        let mut app = app_of(vec![button("first"), list]);
        let (mut tree, id) = tree_and_id(&app, asked);
        let before = tree.full().unwrap();
        let focusable = |name: &str| named(&before, name).focusable;
        assert!(focusable("list") && focusable("row 7") && focusable("row 8"));
        assert!(tree.perform(&mut app, id, &AccessAction::Focus), "{asked}");
        assert_eq!(app.focused_path(), Some(&[1, 1, 0][..]), "{asked}");
        // The parts are the folding widget's to move to, and it hears that it
        // is wanted itself.
        let moved: &[&str] = match asked {
            "list" => &["list Focus"],
            "row 8" => &["list/8 Focus"],
            _ => &[],
        };
        assert_eq!(*log.borrow(), moved, "{asked}");
        // Told on the active part, as for a widget with the focus itself.
        let focus = tree.update(&app, "Test").focus;
        let told = tree.node(focus).and_then(|n| n.node.name.as_deref());
        assert_eq!(told, Some("row 7"), "{asked}");
    }
}

/// With several inside, the one that has the focus keeps it.
#[test]
fn a_folded_widget_with_the_focus_keeps_it() {
    let log = Log::default();
    let mut list = folding_list(button("inside"), &log);
    list.children.push(Box::new(button("second")));
    let mut app = app_of(vec![list]);
    tab(&mut app, 2);
    assert_eq!(app.focused_path(), Some(&[0, 2][..]));
    let (mut tree, id) = tree_and_id(&app, "row 8");
    assert!(tree.perform(&mut app, id, &AccessAction::Focus));
    assert_eq!(app.focused_path(), Some(&[0, 2][..]));
}

#[test]
fn a_folded_widget_that_cannot_be_reached_gives_no_focus() {
    let log = Log::default();
    let blocked = |inside: Probe| Probe {
        blocks: true,
        ..plain(vec![inside])
    };
    let inside_only = folding_list(blocked(button("inside")), &log);
    for list in [inside_only, blocked(folding_list(button("inside"), &log))] {
        let app = app_of(vec![list]);
        let update = full(&app);
        assert!(!named(&update, "list").focusable);
        assert!(!named(&update, "row 8").focusable);
    }
}
