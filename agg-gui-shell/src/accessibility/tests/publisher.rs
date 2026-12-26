//! What the publisher sends and does (`publisher.rs`), with [`Platform`] in
//! place of the window's adapter.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

use accesskit::{Action, ActionRequest, NodeId, Role, Toggled, TreeId, TreeUpdate};
use accesskit_consumer::{common_filter, FilterResult, NodeRef, Tree, TreeChangeHandler};
use agg_gui::access::{AccessActionKind, AccessNode, AccessRole};
use agg_gui::text::Font;
use agg_gui::widgets::Checkbox;
use agg_gui::{App, Widget};

use super::super::publisher::{Publisher, Request};
use super::{scene, Probe, Scene, VIEW};

/// AccessKit's adapter as the publisher sees it: it runs an update's closure
/// only while a client listens, takes the first one as the whole tree, and
/// keeps the tree its clients read.
struct Platform {
    publisher: Publisher,
    requests: Sender<Request>,
    listening: bool,
    tree: Option<Tree>,
    /// Every update it took.
    taken: Vec<TreeUpdate>,
}

pub(super) struct NoChanges;

impl TreeChangeHandler for NoChanges {
    fn node_added(&mut self, _node: &NodeRef) {}
    fn node_updated(&mut self, _old: &NodeRef, _new: &NodeRef) {}
    fn focus_moved(&mut self, _old: Option<&NodeRef>, _new: Option<&NodeRef>) {}
    fn node_removed(&mut self, _node: &NodeRef) {}
}

impl Platform {
    fn new() -> Self {
        let (requests, inbox) = channel();
        Self {
            publisher: Publisher::new(inbox),
            requests,
            listening: false,
            tree: None,
            taken: Vec::new(),
        }
    }

    fn send(&self, request: Request) {
        self.requests.send(request).expect("the publisher lives");
    }

    /// A client connects: the adapter wants a whole tree again.
    fn connect(&mut self) {
        self.listening = true;
        self.tree = None;
        self.send(Request::Activate);
    }

    fn disconnect(&mut self) {
        self.listening = false;
        self.send(Request::Deactivate);
    }

    fn ask(&self, action: Action, node: NodeId) {
        self.send(Request::Action(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: node,
            data: None,
        }));
    }

    /// After a painted frame. Returns what the adapter took.
    fn frame(&mut self, scene: &mut Scene) -> Vec<TreeUpdate> {
        let (listening, tree, taken) = (self.listening, &mut self.tree, &mut self.taken);
        self.publisher.publish(
            &mut scene.app,
            true,
            || "Title".to_owned(),
            |make| take(listening, tree, taken, make),
        );
        std::mem::take(&mut self.taken)
    }

    /// The end of a loop iteration that painted nothing.
    fn end_without_frame(&mut self, scene: &mut Scene) -> Vec<TreeUpdate> {
        let (listening, tree, taken) = (self.listening, &mut self.tree, &mut self.taken);
        self.publisher.answer_without_frame(
            &mut scene.app,
            true,
            || "Title".to_owned(),
            |make| take(listening, tree, taken, make),
        );
        std::mem::take(&mut self.taken)
    }

    /// The loop's idle pass. Returns whether something was done, and what the
    /// adapter took.
    fn serve(&mut self, scene: &mut Scene, allowed: bool) -> (bool, Vec<TreeUpdate>) {
        let (listening, tree, taken) = (self.listening, &mut self.tree, &mut self.taken);
        let done = self.publisher.serve(
            &mut scene.app,
            allowed,
            || "Title".to_owned(),
            |make| take(listening, tree, taken, make),
        );
        (done, std::mem::take(&mut self.taken))
    }
}

fn take(
    listening: bool,
    tree: &mut Option<Tree>,
    taken: &mut Vec<TreeUpdate>,
    make: Box<dyn FnOnce() -> TreeUpdate + '_>,
) {
    if !listening {
        return;
    }
    let update = make();
    taken.push(update.clone());
    match tree {
        Some(tree) => tree.update_and_process_changes(update, &mut NoChanges),
        None => *tree = Some(Tree::new(update, true)),
    }
}

/// The node of `update` with this role.
fn node_with_role(update: &TreeUpdate, role: Role) -> NodeId {
    update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == role)
        .map(|(id, _)| *id)
        .expect("a node of this role")
}

/// The only update of `taken`, which must be the whole tree of `scene()`.
fn whole(taken: Vec<TreeUpdate>) -> TreeUpdate {
    let [update] = <[TreeUpdate; 1]>::try_from(taken).expect("one update");
    assert!(update.tree.is_some(), "a whole tree says what it is");
    assert_eq!(update.nodes.len(), 3);
    update
}

#[test]
fn with_no_client_the_tree_is_never_walked() {
    let mut scene = scene();
    let mut platform = Platform::new();
    assert!(platform.frame(&mut scene).is_empty());
    assert!(!platform.serve(&mut scene, true).0);
    assert_eq!(scene.walks.get(), 0);

    platform.connect();
    platform.serve(&mut scene, true);
    platform.disconnect();
    platform.serve(&mut scene, true);
    let walks = scene.walks.get();
    assert!(walks > 0);
    platform.frame(&mut scene);
    assert_eq!(scene.walks.get(), walks, "the client left");
}

#[test]
fn a_client_gets_the_whole_tree_then_only_changes() {
    let mut scene = scene();
    let mut platform = Platform::new();
    platform.connect();
    let first = whole(platform.serve(&mut scene, true).1);
    let unchanged = platform.frame(&mut scene);
    assert!(
        unchanged.iter().all(|u| u.nodes.is_empty()),
        "{unchanged:?}"
    );

    *scene.label.borrow_mut() = Some(AccessNode::new(AccessRole::Label).with_name("Saved"));
    let [change] = <[TreeUpdate; 1]>::try_from(platform.frame(&mut scene)).expect("one update");
    assert!(change.tree.is_none());
    let [(id, node)] = &change.nodes[..] else {
        panic!("only the label changed: {change:?}");
    };
    assert_eq!(*id, node_with_role(&first, Role::Label));
    assert_eq!(node.value(), Some("Saved"));
}

#[test]
fn a_client_that_connects_again_gets_the_whole_tree_again() {
    let mut scene = scene();
    let mut platform = Platform::new();
    platform.connect();
    whole(platform.serve(&mut scene, true).1);
    platform.disconnect();
    platform.connect();
    whole(platform.serve(&mut scene, true).1);
    // Taken in by a frame, before the loop's idle pass.
    platform.disconnect();
    platform.connect();
    whole(platform.frame(&mut scene));
}

/// The client changes on the platform's thread between the publisher's look at
/// its inbox and the adapter's use of the update.
#[test]
fn a_client_that_connects_while_changes_are_on_their_way_gets_the_whole_tree() {
    let mut scene = scene();
    let mut platform = Platform::new();
    platform.connect();
    platform.serve(&mut scene, true);
    *scene.label.borrow_mut() = Some(AccessNode::new(AccessRole::Label).with_name("Saved"));
    let requests = platform.requests.clone();
    let mut sent = None;
    platform.publisher.publish(
        &mut scene.app,
        true,
        || "Title".to_owned(),
        |make| {
            for request in [Request::Deactivate, Request::Activate] {
                requests.send(request).expect("the publisher lives");
            }
            sent = Some(make());
        },
    );
    whole(sent.into_iter().collect());
}

#[test]
fn changes_the_platform_turned_down_are_sent_with_the_next_update() {
    let mut scene = scene();
    let mut platform = Platform::new();
    platform.connect();
    platform.serve(&mut scene, true);
    platform.listening = false;
    *scene.label.borrow_mut() = Some(AccessNode::new(AccessRole::Label).with_name("Saved"));
    assert!(platform.frame(&mut scene).is_empty());
    platform.listening = true;
    let taken = platform.frame(&mut scene);
    let told = taken.iter().flat_map(|update| &update.nodes);
    assert!(told.into_iter().any(|(_, n)| n.value() == Some("Saved")));
}

#[test]
fn a_press_reaches_the_widget_and_its_result_the_client() {
    let mut scene = scene();
    let mut platform = Platform::new();
    platform.connect();
    let first = whole(platform.serve(&mut scene, true).1);
    let button = node_with_role(&first, Role::Button);

    platform.ask(Action::Click, button);
    assert_eq!(platform.serve(&mut scene, true), (true, Vec::new()));
    assert_eq!(scene.clicks.get(), 1);

    // Refused: not offered, not asked of agg-gui, or behind the closed gate.
    platform.ask(Action::Increment, button);
    platform.ask(Action::ShowContextMenu, button);
    platform.ask(Action::Click, NodeId(999));
    assert!(!platform.serve(&mut scene, true).0);
    platform.ask(Action::Click, button);
    assert!(!platform.serve(&mut scene, false).0);
    assert!(!platform.serve(&mut scene, true).0, "dropped, not kept");
    assert_eq!(scene.clicks.get(), 1);
}

/// Between the action and the next layout a widget's new contents have no
/// place yet, and would be told as gone. So the frame tells, not the action.
#[test]
fn the_result_of_an_action_waits_for_the_frame() {
    let (mut scene, mut platform, checkbox) = connected_checkbox();
    platform.ask(Action::Click, checkbox);
    assert_eq!(platform.serve(&mut scene, true), (true, Vec::new()));
    scene.app.layout(VIEW);
    assert_checked(platform.frame(&mut scene), checkbox);
}

/// A covered window paints nothing, and its client is still told, once.
#[test]
fn with_no_frame_the_client_is_told_after_a_layout() {
    let (mut scene, mut platform, checkbox) = connected_checkbox();
    assert!(
        platform.end_without_frame(&mut scene).is_empty(),
        "nothing asked"
    );
    platform.ask(Action::Click, checkbox);
    platform.serve(&mut scene, true);
    assert_checked(platform.end_without_frame(&mut scene), checkbox);
    assert!(platform.end_without_frame(&mut scene).is_empty());

    // The app is laid out for it, and a painted frame leaves nothing owed.
    let mut scene = super::scene();
    let mut platform = Platform::new();
    platform.connect();
    let first = whole(platform.serve(&mut scene, true).1);
    let button = node_with_role(&first, Role::Button);
    let layouts = scene.layouts.get();
    platform.ask(Action::Click, button);
    platform.serve(&mut scene, true);
    platform.end_without_frame(&mut scene);
    assert_eq!(scene.layouts.get(), layouts + 1);
    platform.ask(Action::Click, button);
    platform.serve(&mut scene, true);
    platform.frame(&mut scene);
    platform.end_without_frame(&mut scene);
    assert_eq!(scene.layouts.get(), layouts + 1);
}

/// The press arrives on the platform's thread as it takes the update.
#[test]
fn an_action_that_arrives_with_an_update_goes_first() {
    let (mut scene, mut platform, checkbox) = connected_checkbox();
    platform.ask(Action::Focus, checkbox);
    platform.serve(&mut scene, true);
    let requests = platform.requests.clone();
    let mut sent = None;
    let needs_frame = platform.publisher.publish(
        &mut scene.app,
        true,
        || "Title".to_owned(),
        |make| {
            let click = Request::Action(ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: checkbox,
                data: None,
            });
            requests.send(click).expect("the publisher lives");
            sent = Some(make());
        },
    );
    let told = sent.expect("an update");
    assert!(needs_frame);
    assert_ne!(told.focus, checkbox, "the tree as told before");
    platform.serve(&mut scene, true);
    let [update] = <[TreeUpdate; 1]>::try_from(platform.frame(&mut scene)).expect("one update");
    assert_eq!(update.focus, checkbox);
    assert_checked(vec![update], checkbox);
}

/// agg-gui's own checkbox in an [`App`], unchecked and read by a client.
fn connected_checkbox() -> (Scene, Platform, NodeId) {
    let font = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
    let font = Arc::new(Font::from_slice(font).expect("the demo font"));
    let mut scene = scene();
    scene.app = App::new(Box::new(Checkbox::new("Snap", font, false)));
    scene.app.layout(VIEW);
    let mut platform = Platform::new();
    platform.connect();
    let (_, first) = platform.serve(&mut scene, true);
    let checkbox = node_with_role(&first[0], Role::CheckBox);
    (scene, platform, checkbox)
}

/// `taken` tells only that `checkbox` is checked now.
#[track_caller]
fn assert_checked(taken: Vec<TreeUpdate>, checkbox: NodeId) {
    let [change] = <[TreeUpdate; 1]>::try_from(taken).expect("one update");
    let [(id, node)] = &change.nodes[..] else {
        panic!("only the checkbox changed: {change:?}");
    };
    assert_eq!((*id, node.toggled()), (checkbox, Some(Toggled::True)));
}

/// A list of "Delete" buttons is rebuilt one shorter while a press on one is
/// on its way: no one can say which button it was for, so none is pressed. The
/// update that tells of the new list must not come first, because it settles
/// which button has the id.
#[test]
fn an_action_received_before_a_frame_is_judged_by_what_the_client_saw() {
    let clicks = Rc::new(Cell::new(0));
    let delete = || {
        let node = AccessNode::new(AccessRole::Button)
            .with_name("Delete")
            .with_action(AccessActionKind::Click);
        let mut row = Probe::new(Some(node));
        row.clicks = Rc::clone(&clicks);
        Box::new(row) as Box<dyn Widget>
    };
    let mut scene = scene();
    *scene.app.root_mut().children_mut() = vec![delete(), delete(), delete()];
    let mut platform = Platform::new();
    platform.connect();
    let (_, first) = platform.serve(&mut scene, true);
    let button = node_with_role(&first[0], Role::Button);

    platform.ask(Action::Click, button);
    let _still_there = std::mem::replace(
        scene.app.root_mut().children_mut(),
        vec![delete(), delete()],
    );
    platform.frame(&mut scene);
    platform.serve(&mut scene, true);
    assert_eq!(clicks.get(), 0);
}

/// A focused control that does not say what it is must be found by clients:
/// AccessKit's filter hides some roles.
#[test]
fn an_unknown_control_is_not_hidden_from_clients() {
    let mut scene = scene();
    *scene.button.borrow_mut() =
        Some(AccessNode::new(AccessRole::Unknown).with_action(AccessActionKind::Click));
    let mut platform = Platform::new();
    platform.connect();
    whole(platform.serve(&mut scene, true).1);
    let tree = platform.tree.as_ref().expect("a tree");
    let found = tree
        .state()
        .root()
        .children()
        .find(|node| node.role() == Role::Unknown)
        .expect("the unknown control");
    assert_eq!(common_filter(&found), FilterResult::Include);
}
