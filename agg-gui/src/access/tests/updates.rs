//! Incremental updates, and ids that stay with their nodes.

use super::*;
use crate::access::matching::{carry_over, Candidate, Strength, What};

fn boxed(p: Probe) -> Box<dyn Widget> {
    Box::new(p)
}

/// The names of the nodes an update holds.
fn sent(update: &AccessUpdate) -> Vec<&str> {
    let name = |n: &'_ AccessSnapshotNode| n.id;
    update
        .nodes
        .iter()
        .map(|n| {
            n.node
                .name
                .as_deref()
                .unwrap_or_else(|| panic!("{:?}", name(n)))
        })
        .collect()
}

#[test]
fn an_update_holds_only_what_changed() {
    let name = Rc::new(RefCell::new("A".to_string()));
    let changing = Probe {
        live_name: Some(Rc::clone(&name)),
        ..label("")
    };
    let mut app = app_of(vec![changing, button("B")]);
    let mut tree = AccessTree::new();
    assert!(tree.full().is_none());

    let first = tree.update(&app, "Test");
    assert_eq!(sent(&first), ["Test", "A", "B"]);
    assert!(tree.update(&app, "Test").is_empty());

    *name.borrow_mut() = "A2".into();
    assert_eq!(sent(&tree.update(&app, "Test")), ["A2"]);

    root_children(&mut app).push(boxed(label("C")));
    assert_eq!(sent(&tree.update(&app, "Test")), ["Test", "C"]);

    root_children(&mut app).remove(0);
    let update = tree.update(&app, "Test");
    assert_eq!(sent(&update), ["Test"]);
    assert_eq!(update.nodes[0].children.len(), 2);

    tab(&mut app, 1);
    let update = tree.update(&app, "Test");
    assert!(
        update.nodes.is_empty() && !update.is_empty(),
        "the focus moved"
    );
    assert_eq!(update.focus, named(&first, "B").id);

    assert_eq!(sent(&tree.update(&app, "Renamed")), ["Renamed"]);
    let all = tree.full().expect("updated");
    assert_eq!(
        outline(&all),
        ["0 Window Renamed", "1 Button B", "1 Label C"]
    );
    assert_eq!(all.focus, update.focus);
    assert_eq!(tree.node(all.focus), Some(named(&all, "B")));
}

#[test]
fn ids_follow_widgets_that_are_reordered() {
    let mut app = app_of(vec![button("same"), button("same"), label("L")]);
    let mut tree = AccessTree::new();
    let before = tree.update(&app, "Test").nodes[0].children.clone();
    root_children(&mut app).rotate_left(1);
    let update = tree.update(&app, "Test");
    assert_eq!(update.nodes[0].children, [before[1], before[2], before[0]]);
    assert_eq!(update.nodes.len(), 1, "only the parent changed");
}

#[test]
fn ids_survive_a_rebuild_by_name_and_then_by_position() {
    let mut app = app_of(vec![button("A"), button("B"), button("C")]);
    let mut tree = AccessTree::new();
    let before = tree.update(&app, "Test");
    let old = std::mem::take(root_children(&mut app));
    // The old widgets are kept alive, so no new one reuses an address.
    root_children(&mut app).extend([button("new"), button("C"), button("A")].map(boxed));
    tree.update(&app, "Test");
    let after = tree.full().expect("updated");
    drop(old);
    assert_eq!(named(&after, "A").id, named(&before, "A").id);
    assert_eq!(named(&after, "C").id, named(&before, "C").id);
    let new = named(&after, "new").id;
    assert!(
        before.nodes.iter().all(|n| n.id != new),
        "B stood elsewhere"
    );

    let old = std::mem::take(root_children(&mut app));
    root_children(&mut app).push(boxed(button("renamed")));
    let id = named(&tree.update(&app, "Test"), "renamed").id;
    assert_ne!(id, new, "by position alone it may do something else");
    drop(old);

    let mut app = app_of(vec![label("5 files")]);
    let id = named(&tree.update(&app, "Test"), "5 files").id;
    let old = std::mem::take(root_children(&mut app));
    root_children(&mut app).push(boxed(label("6 files")));
    assert_eq!(named(&tree.update(&app, "Test"), "6 files").id, id);
    drop(old);
}

#[test]
fn a_changed_role_gets_a_new_id_and_a_lost_id_never_returns() {
    let mut app = app_of(vec![button("X")]);
    let mut tree = AccessTree::new();
    let mut seen = vec![named(&tree.update(&app, "Test"), "X").id];
    for next in [label("X"), button("X"), label("X")] {
        // Dropped before the next is boxed, so that may reuse the address.
        root_children(&mut app).clear();
        root_children(&mut app).push(boxed(next));
        let id = named(&tree.update(&app, "Test"), "X").id;
        assert!(!seen.contains(&id));
        seen.push(id);
    }
}

#[test]
fn an_id_is_never_given_twice() {
    let mut app = app_of(vec![button("X")]);
    let mut tree = AccessTree::new();
    tree.update(&app, "Test");
    root_children(&mut app).extend([button("X"), button("X")].map(boxed));
    let ids = tree.update(&app, "Test").nodes[0].children.clone();
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
}

#[test]
fn virtual_children_keep_their_ids_by_key() {
    let list = |keys: &[u64]| {
        let mut node = AccessNode::new(AccessRole::Group).with_name("list");
        for &key in keys {
            node = node.with_virtual_child(AccessVirtualChild {
                key,
                bounds: Rect::new(0.0, 0.0, 5.0, 5.0),
                node: AccessNode::new(AccessRole::Label).with_name(format!("part {key}")),
            });
        }
        probe(Some(node))
    };
    let mut app = app_of(vec![list(&[1, 2])]);
    let mut tree = AccessTree::new();
    let before = tree.update(&app, "Test");
    root_children(&mut app)[0] = boxed(list(&[3, 2]));
    tree.update(&app, "Test");
    let after = tree.full().unwrap();
    assert_eq!(named(&after, "part 2").id, named(&before, "part 2").id);
    let new = named(&after, "part 3").id;
    assert!(before.nodes.iter().all(|n| n.id != new));
}

#[test]
fn ids_go_by_name_when_a_rebuild_reuses_addresses() {
    // With and without a `WidgetBase` to know a widget by.
    for has_base in [true, false] {
        let list = |names: &[&str]| -> Vec<Probe> {
            let one = |name: &&str| {
                let b = button(name);
                let base = b.base.clone().filter(|_| has_base);
                Probe { base, ..b }
            };
            names.iter().map(one).collect()
        };
        let mut app = app_of(list(&["A", "B", "C", "D"]));
        let mut tree = AccessTree::new();
        let before = tree.update(&app, "Test");
        rebuild_in_place(root_children(&mut app), list(&["B", "C", "D"]));
        tree.update(&app, "Test");
        let after = tree.full().unwrap();
        for name in ["B", "C", "D"] {
            assert_eq!(named(&after, name).id, named(&before, name).id, "{name}");
        }
    }
}

/// Matches `new` to `old`, each child given as its identity, `Widget::id` and
/// name ("" for none), all of one role: the place and strength of each match.
fn matched(
    old: &[(Identity, &str, &str)],
    new: &[(Identity, &str, &str)],
) -> Vec<Option<(usize, Strength)>> {
    fn side<'a>(list: &[(Identity, &'a str, &'a str)]) -> Vec<Candidate<'a>> {
        list.iter()
            .map(|&(identity, id, name)| Candidate {
                what: What::Widget(identity),
                role: AccessRole::Button,
                id: (!id.is_empty()).then_some(id),
                name: (!name.is_empty()).then_some(name),
            })
            .collect()
    }
    carry_over(&side(old), &side(new))
        .into_iter()
        .map(|c| c.map(|c| (c.old, c.strength)))
        .collect()
}

#[test]
fn matching_prefers_what_is_surest() {
    use Strength::*;
    let spots = [label("a"), label("b"), label("c")];
    let at = |n: usize| Identity::Address(crate::WidgetId::of(&spots[n]));
    let stamp = Identity::Stamp;

    // Addresses handed on by a rebuild: the names decide.
    assert_eq!(
        matched(
            &[(at(0), "", "A"), (at(1), "", "B"), (at(2), "", "C")],
            &[(at(0), "", "B"), (at(1), "", "C")]
        ),
        [Some((1, Named)), Some((2, Named))]
    );
    // Names that can't decide: by address or in order, but unsure.
    let alike = |a, b| [(a, "", "Del"), (b, "", "Del")];
    assert_eq!(
        matched(&alike(at(0), at(1)), &[(at(0), "", "Del")]),
        [Some((0, Weak))]
    );
    assert_eq!(
        matched(&alike(stamp(1), stamp(2)), &[(stamp(3), "", "Del")]),
        [Some((0, Weak))]
    );
    // One of two alike is still itself; the other may be anything.
    assert_eq!(
        matched(&alike(stamp(1), stamp(2)), &alike(stamp(2), stamp(3))),
        [Some((1, Same)), Some((0, Weak))]
    );
    // Untouched and unnamed: nothing to doubt.
    let same = [(at(0), "", ""), (at(1), "", "")];
    assert_eq!(
        matched(&same, &same),
        [Some((0, InParent)), Some((1, InParent))]
    );
    // `Widget::id` goes before the name, and two different ones never match.
    assert_eq!(
        matched(
            &[(stamp(1), "x", "A"), (stamp(2), "y", "B")],
            &[
                (stamp(3), "y", "A"),
                (stamp(4), "z", "A"),
                (stamp(5), "", "A")
            ]
        ),
        [Some((1, InParent)), None, Some((0, Weak))]
    );
}

/// `cargo test -p agg-gui --lib access::tests::updates::cost -- --ignored --nocapture`
#[test]
#[ignore = "prints timings"]
fn cost_of_an_update_of_5000_widgets() {
    // 1000 rows: a plain container with an icon, two labels and a button.
    let row = |n: usize| {
        plain(vec![
            probe(None),
            label(&format!("row {n}")),
            label("detail"),
            button("Delete"),
        ])
    };
    let mut app = app_of((0..1000).map(row).collect());
    let mut tree = AccessTree::new();
    let timed = |tree: &mut AccessTree, app: &App, what: &str| {
        let start = std::time::Instant::now();
        let sent = tree.update(app, "Test").nodes.len();
        println!("{what}: {:?}, {sent} nodes sent", start.elapsed());
    };
    timed(&mut tree, &app, "first");
    for _ in 0..3 {
        timed(&mut tree, &app, "unchanged");
    }
    root_children(&mut app).remove(0);
    timed(&mut tree, &app, "first row removed");
    *root_children(&mut app) = (1..1000).map(|n| boxed(row(n))).collect();
    timed(&mut tree, &app, "all rebuilt");
}
