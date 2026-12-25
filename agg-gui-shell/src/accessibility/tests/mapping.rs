//! The vocabulary, both ways (`mapping.rs`).

use accesskit::{
    Action, ActionData, ActionRequest, NodeId, Orientation, Rect, Role, Toggled, TreeId,
};
use agg_gui::access::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRange, AccessRole,
    AccessToggled, AccessTree,
};

use super::super::mapping::{asked_action, described_node, tree_update};
use super::scene;

#[test]
fn every_role_has_its_accesskit_role() {
    for (ours, theirs) in [
        (AccessRole::Window, Role::Window),
        (AccessRole::Group, Role::Group),
        (AccessRole::Dialog, Role::Dialog),
        (AccessRole::Label, Role::Label),
        (AccessRole::Button, Role::Button),
        (AccessRole::CheckBox, Role::CheckBox),
        (AccessRole::Switch, Role::Switch),
        (AccessRole::RadioGroup, Role::RadioGroup),
        (AccessRole::RadioButton, Role::RadioButton),
        (AccessRole::Slider, Role::Slider),
        (AccessRole::Link, Role::Link),
        (AccessRole::ProgressBar, Role::ProgressIndicator),
        (AccessRole::Unknown, Role::Unknown),
    ] {
        assert_eq!(described_node(&AccessNode::new(ours)).role(), theirs);
    }
}

#[test]
fn a_labels_text_is_its_value_and_other_names_are_labels() {
    let label = described_node(&AccessNode::new(AccessRole::Label).with_name("Ready"));
    assert_eq!((label.label(), label.value()), (None, Some("Ready")));

    let slider = described_node(
        &AccessNode::new(AccessRole::Slider)
            .with_name("Volume")
            .with_value("50 %")
            .with_description("Of the speakers"),
    );
    assert_eq!(slider.label(), Some("Volume"));
    assert_eq!(slider.value(), Some("50 %"));
    assert_eq!(slider.description(), Some("Of the speakers"));
}

#[test]
fn a_range_keeps_its_finite_numbers() {
    let range = |max| {
        described_node(
            &AccessNode::new(AccessRole::Slider)
                .with_range(AccessRange::new(3.0, 0.0, max).with_step(0.5)),
        )
    };
    let bounded = range(10.0);
    assert_eq!(bounded.numeric_value(), Some(3.0));
    assert_eq!(bounded.min_numeric_value(), Some(0.0));
    assert_eq!(bounded.max_numeric_value(), Some(10.0));
    assert_eq!(bounded.numeric_value_step(), Some(0.5));

    let unbounded = range(f64::INFINITY);
    assert_eq!(unbounded.max_numeric_value(), None);
    assert_eq!(unbounded.numeric_value(), Some(3.0));
    assert_eq!(range(f64::NAN).max_numeric_value(), None);
}

#[test]
fn states_carry_over() {
    let plain = described_node(&AccessNode::new(AccessRole::Button));
    assert_eq!(plain.toggled(), None);
    assert!(!plain.is_disabled() && !plain.is_modal());
    assert_eq!(plain.orientation(), None);

    for (ours, theirs) in [
        (AccessToggled::Off, Toggled::False),
        (AccessToggled::On, Toggled::True),
        (AccessToggled::Mixed, Toggled::Mixed),
    ] {
        let node = described_node(&AccessNode::new(AccessRole::Button).with_toggled(ours));
        assert_eq!((node.role(), node.toggled()), (Role::Button, Some(theirs)));
    }
    assert!(described_node(&AccessNode::new(AccessRole::Button).with_disabled(true)).is_disabled());
    assert!(described_node(&AccessNode::new(AccessRole::Dialog).with_modal(true)).is_modal());
    let slider = |vertical| {
        described_node(&AccessNode::new(AccessRole::Slider).with_vertical(vertical)).orientation()
    };
    assert_eq!(slider(true), Some(Orientation::Vertical));
    assert_eq!(slider(false), Some(Orientation::Horizontal));
}

/// Each action offered comes back as the action it stands for.
#[test]
fn every_action_goes_there_and_back() {
    for (kind, theirs, data, ours) in [
        (
            AccessActionKind::Click,
            Action::Click,
            None,
            AccessAction::Click,
        ),
        (
            AccessActionKind::Focus,
            Action::Focus,
            None,
            AccessAction::Focus,
        ),
        (
            AccessActionKind::Increment,
            Action::Increment,
            None,
            AccessAction::Increment,
        ),
        (
            AccessActionKind::Decrement,
            Action::Decrement,
            None,
            AccessAction::Decrement,
        ),
        (
            AccessActionKind::SetValue,
            Action::SetValue,
            Some(ActionData::NumericValue(2.5)),
            AccessAction::SetValue(2.5),
        ),
    ] {
        let node = described_node(&AccessNode::new(AccessRole::Slider).with_action(kind));
        assert!(node.supports_action(theirs));
        assert_eq!(asked(theirs, data), Some(ours));
    }
    assert!(!described_node(&AccessNode::new(AccessRole::Slider)).supports_action(Action::Click));
}

fn request(action: Action, data: Option<ActionData>) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: NodeId(7),
        data,
    }
}

/// What a request on node 7 asks for.
fn asked(action: Action, data: Option<ActionData>) -> Option<AccessAction> {
    let (id, action) = asked_action(&request(action, data))?;
    assert_eq!(Some(id), AccessNodeId::from_raw(7));
    Some(action)
}

#[test]
fn a_value_is_taken_as_a_number_or_as_its_text() {
    let set = |data| asked(Action::SetValue, data);
    let text = |text: &str| set(Some(ActionData::Value(text.into())));
    assert_eq!(text(" 12.5 "), Some(AccessAction::SetValue(12.5)));
    assert_eq!(text("loud"), None);
    assert_eq!(text("inf"), None);
    assert_eq!(set(Some(ActionData::NumericValue(f64::NAN))), None);
    assert_eq!(set(None), None);
}

#[test]
fn requests_agg_gui_cannot_do_are_ignored() {
    assert_eq!(asked(Action::ScrollIntoView, None), None);
    let elsewhere = ActionRequest {
        target_tree: TreeId(accesskit::Uuid::from_u128(1)),
        ..request(Action::Click, None)
    };
    assert_eq!(asked_action(&elsewhere), None);
    let no_node = ActionRequest {
        target_node: NodeId(0),
        ..request(Action::Click, None)
    };
    assert_eq!(asked_action(&no_node), None);
}

#[test]
fn a_node_is_placed_in_the_tree_and_on_the_window() {
    let scene = scene();
    let update = AccessTree::new().update(&scene.app, "Title");
    let sent = tree_update(&update, true);
    let info = sent.tree.expect("a whole tree says what it is");
    assert_eq!(info.root, NodeId(update.root.get()));
    assert_eq!(sent.focus, info.root);
    assert_eq!(sent.tree_id, TreeId::ROOT);

    let (ours, theirs) = (&update.nodes, &sent.nodes);
    assert_eq!(ours.len(), 3);
    for (ours, (id, theirs)) in ours.iter().zip(theirs) {
        assert_eq!(id.0, ours.id.get());
        let children: Vec<u64> = ours.children.iter().map(|c| c.get()).collect();
        let sent: Vec<u64> = theirs.children().iter().map(|c| c.0).collect();
        assert_eq!(sent, children);
        let b = ours.bounds;
        assert_eq!(
            theirs.bounds(),
            Some(Rect {
                x0: b.x,
                y0: b.y,
                x1: b.x + b.width,
                y1: b.y + b.height
            })
        );
    }
    assert_eq!(theirs[0].1.label(), Some("Title"));
    assert!(tree_update(&update, false).tree.is_none());
}
