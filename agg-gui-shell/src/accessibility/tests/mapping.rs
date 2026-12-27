//! The vocabulary, both ways (`mapping.rs`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use accesskit::{
    Action, ActionData, ActionRequest, HasPopup, NodeId, Orientation, Rect, Role, ScrollHint,
    TextPosition, TextSelection, Toggled, TreeId,
};
use accesskit_consumer::{common_filter, Tree};
use agg_gui::access::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessPopup, AccessPosition,
    AccessRange, AccessRole, AccessTextPosition, AccessToggled, AccessTree, AccessVirtualChild,
};
use agg_gui::{AccessExt, App, DocumentTab, DocumentTabs, DocumentTabsEvent};

use super::super::mapping::{asked_action, described_for, described_node, tree_update, Asked};
use super::{scene, Probe, VIEW};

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
        (AccessRole::MenuBar, Role::MenuBar),
        (AccessRole::Menu, Role::Menu),
        (AccessRole::MenuItem, Role::MenuItem),
        (AccessRole::MenuItemCheckBox, Role::MenuItemCheckBox),
        (AccessRole::MenuItemRadio, Role::MenuItemRadio),
        (AccessRole::ComboBox, Role::ComboBox),
        (AccessRole::ListBox, Role::ListBox),
        (AccessRole::ListBoxOption, Role::ListBoxOption),
        (AccessRole::List, Role::List),
        (AccessRole::ListItem, Role::ListItem),
        (AccessRole::Tree, Role::Tree),
        (AccessRole::TreeItem, Role::TreeItem),
        (AccessRole::TabList, Role::TabList),
        (AccessRole::Tab, Role::Tab),
        (AccessRole::TextInput, Role::TextInput),
        (AccessRole::MultilineTextInput, Role::MultilineTextInput),
        (AccessRole::PasswordInput, Role::PasswordInput),
        (AccessRole::SpinButton, Role::SpinButton),
        (AccessRole::Table, Role::Table),
        (AccessRole::Row, Role::Row),
        (AccessRole::Cell, Role::Cell),
        (AccessRole::ColumnHeader, Role::ColumnHeader),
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
    let field = AccessNode::new(AccessRole::TextInput);
    let plain = described_node(&field);
    assert!(!plain.is_read_only() && plain.placeholder().is_none());
    let field = described_node(&field.with_read_only(true).with_placeholder("Search"));
    assert!(field.is_read_only());
    assert_eq!(field.placeholder(), Some("Search"));
    let slider = |vertical| {
        described_node(&AccessNode::new(AccessRole::Slider).with_vertical(vertical)).orientation()
    };
    assert_eq!(slider(true), Some(Orientation::Vertical));
    assert_eq!(slider(false), Some(Orientation::Horizontal));
}

#[test]
fn what_opens_and_what_is_chosen_carries_over() {
    let plain = described_node(&AccessNode::new(AccessRole::MenuItem));
    assert_eq!((plain.is_expanded(), plain.is_selected()), (None, None));
    assert_eq!((plain.has_popup(), plain.keyboard_shortcut()), (None, None));
    assert_eq!((plain.position_in_set(), plain.level()), (None, None));

    let node = |on, popup| {
        described_node(
            &AccessNode::new(AccessRole::TreeItem)
                .with_expanded(on)
                .with_selected(!on)
                .with_popup(popup)
                .with_shortcut("Ctrl+S")
                .with_position(AccessPosition::new(4, 9))
                .with_level(1),
        )
    };
    let open = node(true, AccessPopup::Menu);
    assert_eq!(
        (open.is_expanded(), open.is_selected()),
        (Some(true), Some(false))
    );
    assert_eq!(open.has_popup(), Some(HasPopup::Menu));
    assert_eq!(open.keyboard_shortcut(), Some("Ctrl+S"));
    assert_eq!(open.position_in_set(), Some(4));
    assert_eq!(open.size_of_set(), None, "the container's to say");
    assert_eq!(open.level(), Some(0), "counted from 0");
    let shut = node(false, AccessPopup::ListBox);
    assert_eq!(
        (shut.is_expanded(), shut.is_selected()),
        (Some(false), Some(true))
    );
    assert_eq!(shut.has_popup(), Some(HasPopup::Listbox));
    let nowhere = described_node(&AccessNode::new(AccessRole::TreeItem).with_level(0));
    assert_eq!(nowhere.level(), None);
}

#[test]
fn a_shortcut_is_read_with_the_description() {
    let described = |description: Option<&str>, shortcut: Option<&str>| {
        let mut node = AccessNode::new(AccessRole::MenuItem).with_name("Save");
        node.description = description.map(str::to_owned);
        node.shortcut = shortcut.map(str::to_owned);
        described_node(&node).description().map(str::to_owned)
    };
    assert_eq!(described(None, None), None);
    assert_eq!(described(Some("To disk"), None).as_deref(), Some("To disk"));
    assert_eq!(described(None, Some("Ctrl+S")).as_deref(), Some("Ctrl+S"));
    let both = described(Some("To disk"), Some("Ctrl+S"));
    assert_eq!(both.as_deref(), Some("To disk (Ctrl+S)"));
}

/// As the platform adapters ask: an item's count is looked up above it, a
/// combo box is opened by `Expand`, a chosen option is found in its list.
#[test]
fn a_platform_finds_the_items_of_an_open_list() {
    let option = |index: usize| {
        let node = AccessNode::new(AccessRole::ListBoxOption)
            .with_name(format!("option {index}"))
            .with_selected(index == 41)
            .with_position(AccessPosition::new(index, 1000))
            .with_action(AccessActionKind::Click);
        AccessVirtualChild::new(index as u64, agg_gui::Rect::new(0.0, 0.0, 9.0, 9.0), node)
    };
    let list = AccessNode::new(AccessRole::ListBox)
        .with_virtual_child(option(40))
        .with_virtual_child(option(41));
    let list = AccessVirtualChild::new(1, agg_gui::Rect::new(0.0, 0.0, 9.0, 18.0), list);
    let combo = AccessNode::new(AccessRole::ComboBox)
        .with_name("Font")
        .with_value("option 41")
        .with_popup(AccessPopup::ListBox)
        .with_expanded(true)
        .with_action(AccessActionKind::Click)
        .with_action(AccessActionKind::Collapse)
        .with_virtual_child(list);
    let mut app = App::new(Box::new(Probe::new(Some(combo))));
    app.layout(VIEW);
    let update = AccessTree::new().update(&app, "Title");
    let tree = Tree::new(tree_update(&update, true), true);

    let combo = tree.state().root().children().next().expect("a combo box");
    assert_eq!(combo.role(), Role::ComboBox);
    assert!(combo.supports_expand_collapse());
    assert!(combo.supports_action(Action::Collapse, &common_filter));
    assert!(!combo.supports_action(Action::Expand, &common_filter));
    let list = combo.children().next().expect("its list");
    assert_eq!(list.size_of_set(), Some(1000));
    let items: Vec<_> = list.items(common_filter).collect();
    assert_eq!(items.len(), 2);
    for (item, index) in items.iter().zip([40, 41]) {
        assert_eq!(item.label(), Some(format!("option {index}")));
        assert_eq!(item.position_in_set(), Some(index));
        assert_eq!(item.size_of_set_from_container(&common_filter), Some(1000));
        assert_eq!(item.is_selected(), Some(index == 41));
        let container = item.selection_container(&common_filter);
        assert_eq!(container.map(|c| c.id()), Some(list.id()));
    }
}

/// As the platform adapters ask: macOS wants the tabs directly below their list,
/// and all of them the count above a tab. Between them stand close buttons.
#[test]
fn a_platform_finds_the_tabs_of_a_strip() {
    let font = agg_gui::fonts::standard_ui_font();
    let tabs = || {
        vec![
            DocumentTab::new(1, "a").dirty(true),
            DocumentTab::new(2, "b").active(true),
        ]
    };
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&events);
    let strip = DocumentTabs::new(Arc::new(font), tabs, move |e| log.borrow_mut().push(e));
    let mut app = App::new(Box::new(strip.with_access_name("Open files")));
    app.layout(VIEW);
    let mut ours = AccessTree::new();
    let update = ours.update(&app, "Title");
    let tree = Tree::new(tree_update(&update, true), true);

    let list = tree.state().root().children().next().expect("a tab list");
    assert_eq!(list.role(), Role::TabList);
    assert_eq!(list.label().as_deref(), Some("Open files"));
    assert!(list.is_container_with_selectable_children());
    let below: Vec<_> = list.filtered_children(common_filter).collect();
    let roles: Vec<_> = below.iter().map(|node| node.role()).collect();
    let (tab, button) = (Role::Tab, Role::Button);
    assert_eq!(roles, [tab, button, tab, button, button]);
    let items: Vec<_> = list.items(common_filter).collect();
    assert_eq!(items.len(), 2, "the buttons are none");
    for (index, (item, name)) in items.iter().zip(["a, unsaved", "b"]).enumerate() {
        assert_eq!(item.label().as_deref(), Some(name));
        assert_eq!(item.is_selected(), Some(index == 1));
        assert_eq!(item.position_in_set(), Some(index));
        assert_eq!(item.size_of_set_from_container(&common_filter), Some(2));
        assert!(item.is_clickable(&common_filter));
        let container = item.selection_container(&common_filter);
        assert_eq!(container.map(|c| c.id()), Some(list.id()));
    }

    let (asked, _) = tree
        .state()
        .locate_node(items[0].id())
        .expect("in the tree");
    let request = ActionRequest {
        target_node: asked,
        ..request(Action::Click, None)
    };
    let (id, asked) = asked_action(&request, |_| false).expect("a click");
    let Asked::Action(click) = asked else {
        panic!("{asked:?}");
    };
    assert!(ours.perform(&mut app, id, &click));
    let activated = DocumentTabsEvent::Activate { index: 0, id: 1 };
    assert_eq!(*events.borrow(), [activated]);
}

/// A real table: 1,000 rows in a view of a few.
#[test]
fn a_platform_finds_the_rows_and_cells_of_a_table() {
    let font = std::sync::Arc::new(agg_gui::fonts::standard_ui_font());
    let table = agg_gui::Table::builder()
        .columns(vec![agg_gui::TableColumn::exact(60.0); 2])
        .rows(agg_gui::TableRows::Homogeneous {
            count: 1000,
            height: 20.0,
        })
        .selection_pred(Box::new(|row| row == 1))
        .sense_click(true)
        .on_row_click(Box::new(|_, _| {}))
        .header_text(|col| ["Name", "Size"][col].to_owned())
        .cell_text(|row, col| format!("{row}/{col}"))
        .build(font);
    let mut app = App::new(Box::new(table));
    app.layout(VIEW);
    let update = AccessTree::new().update(&app, "Title");
    let sent = tree_update(&update, true);
    let table = sent.nodes.iter().find(|(_, n)| n.role() == Role::Table);
    assert_eq!(table.expect("a table").1.row_count(), Some(1000));
    let tree = Tree::new(sent, true);

    let table = tree.state().root().children().next().expect("a table");
    let mut rows = table.filtered_children(common_filter);
    let header = rows.next().expect("the header");
    assert_eq!(header.role(), Role::Row);
    let titles: Vec<_> = header.children().map(|c| (c.role(), c.label())).collect();
    let title = |name: &str| (Role::ColumnHeader, Some(name.to_owned()));
    assert_eq!(titles, [title("Name"), title("Size")]);

    let row = rows.nth(1).expect("the second row");
    assert_eq!(
        (row.role(), row.label()),
        (Role::Row, Some("1/0, 1/1".into()))
    );
    assert_eq!(row.is_selected(), (!cfg!(windows)).then_some(true));
    assert_eq!(
        (row.position_in_set(), row.data().row_index()),
        (Some(1), Some(1))
    );
    assert_eq!(row.size_of_set_from_container(&common_filter), Some(1000));

    let cell = row.children().nth(1).expect("its second cell");
    assert_eq!(
        (cell.role(), cell.label()),
        (Role::Cell, Some("1/1".into()))
    );
    assert_eq!(cell.description().as_deref(), Some("Size"));
    assert_eq!(
        (cell.position_in_set(), cell.data().column_index()),
        (Some(1), Some(1))
    );
    assert_eq!(cell.size_of_set_from_container(&common_filter), Some(2));
    assert!(cell.is_invocable(&common_filter), "Windows clicks it");
}

/// AccessKit takes what says whether it is selected for no thing to click, and
/// on Windows a row would be neither.
#[test]
fn a_row_can_be_clicked_on_windows() {
    let described = |role, windows| {
        let node = AccessNode::new(role)
            .with_selected(true)
            .with_action(AccessActionKind::Click);
        let mut window = accesskit::Node::new(Role::Window);
        window.set_children(vec![NodeId(2)]);
        let update = accesskit::TreeUpdate {
            nodes: vec![
                (NodeId(1), window),
                (NodeId(2), described_for(&node, windows)),
            ],
            tree: Some(accesskit::TreeInfo::new(NodeId(1))),
            tree_id: TreeId::ROOT,
            focus: NodeId(1),
        };
        let tree = Tree::new(update, true);
        let node = tree.state().root().children().next().expect("the node");
        (node.is_selected(), node.is_invocable(&common_filter))
    };
    assert_eq!(described(AccessRole::Row, true), (None, true));
    assert_eq!(described(AccessRole::Row, false), (Some(true), false));
    // Of these Windows does say it.
    assert_eq!(described(AccessRole::TreeItem, true).0, Some(true));
}

/// Why a table is no `Grid` (`mapping.rs`). When this fails AccessKit has
/// learned to find a grid's rows, and `Grid` can tell which are selected.
#[test]
fn accesskit_finds_no_rows_in_a_grid() {
    let mut nodes = Vec::new();
    for (id, role, children) in [
        (1, Role::Window, vec![NodeId(2)]),
        (2, Role::Grid, vec![NodeId(3)]),
        (3, Role::Row, vec![]),
    ] {
        let mut node = accesskit::Node::new(role);
        node.set_children(children);
        node.set_selected(role == Role::Row);
        nodes.push((NodeId(id), node));
    }
    let update = accesskit::TreeUpdate {
        nodes,
        tree: Some(accesskit::TreeInfo::new(NodeId(1))),
        tree_id: TreeId::ROOT,
        focus: NodeId(1),
    };
    let tree = Tree::new(update, true);
    let grid = tree.state().root().children().next().expect("a grid");
    assert!(grid.is_container_with_selectable_children());
    assert_eq!(grid.children().count(), 1);
    assert_eq!(grid.items(common_filter).count(), 0);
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
        (
            AccessActionKind::SetText,
            Action::SetValue,
            Some(ActionData::Value("2.5".into())),
            AccessAction::SetText("2.5".into()),
        ),
        (
            AccessActionKind::Expand,
            Action::Expand,
            None,
            AccessAction::Expand,
        ),
        (
            AccessActionKind::Collapse,
            Action::Collapse,
            None,
            AccessAction::Collapse,
        ),
        (
            AccessActionKind::ScrollIntoView,
            Action::ScrollIntoView,
            None,
            AccessAction::ScrollIntoView,
        ),
    ] {
        let node = described_node(&AccessNode::new(AccessRole::Slider).with_action(kind));
        assert!(node.supports_action(theirs));
        assert_eq!(
            asked_of(kind == AccessActionKind::SetText, theirs, data),
            Some(ours)
        );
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

/// What a request on node 7, which has no text, asks for.
fn asked(action: Action, data: Option<ActionData>) -> Option<AccessAction> {
    asked_of(false, action, data)
}

/// What a request on node 7 asks for.
fn asked_of(has_text: bool, action: Action, data: Option<ActionData>) -> Option<AccessAction> {
    let (id, asked) = asked_action(&request(action, data), |_| has_text)?;
    assert_eq!(Some(id), AccessNodeId::from_raw(7));
    match asked {
        Asked::Action(action) => Some(action),
        Asked::Selection { .. } => panic!("not a selection"),
    }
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
fn a_string_for_a_text_stays_as_it_is_and_a_number_never_becomes_one() {
    let set = |data| asked_of(true, Action::SetValue, Some(data));
    for text in [" 12.5 ", "loud", ""] {
        let asked = set(ActionData::Value(text.into()));
        assert!(
            asked == Some(AccessAction::SetText(text.into())),
            "{text:?}"
        );
    }
    let number = set(ActionData::NumericValue(12.5));
    assert_eq!(number, Some(AccessAction::SetValue(12.5)));
}

/// Windows sets a slider through its Value pattern, by a string.
#[test]
fn a_slider_takes_a_string_through_the_publisher() {
    use super::super::publisher::{Publisher, Request};
    let set = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let slider = AccessNode::new(AccessRole::Slider).with_action(AccessActionKind::SetValue);
    let mut probe = Probe::new(Some(slider));
    probe.values = std::rc::Rc::clone(&set);
    let mut app = App::new(Box::new(probe));
    app.layout(VIEW);
    let (requests, inbox) = std::sync::mpsc::channel();
    let mut publisher = Publisher::new(inbox);
    let mut id = None;
    requests.send(Request::Activate).expect("it listens");
    let title = || "Title".to_owned();
    publisher.serve(&mut app, true, title, |make| {
        let update = make();
        id = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Slider)
            .map(|(id, _)| *id);
    });
    for (text, done) in [("70", true), ("loud", false)] {
        let asked = ActionRequest {
            target_node: id.expect("the slider"),
            ..request(Action::SetValue, Some(ActionData::Value(text.into())))
        };
        requests.send(Request::Action(asked)).expect("it listens");
        assert_eq!(publisher.serve(&mut app, true, title, |_| {}), done);
    }
    assert_eq!(*set.borrow(), [70.0]);
}

#[test]
fn a_selection_is_asked_for_in_runs() {
    let node = described_node(
        &AccessNode::new(AccessRole::TextInput).with_action(AccessActionKind::SetTextSelection),
    );
    assert!(node.supports_action(Action::SetTextSelection));
    let ask = |anchor, focus| {
        let place = |(node, character_index)| TextPosition {
            node: NodeId(node),
            character_index,
        };
        let selection = TextSelection {
            anchor: place(anchor),
            focus: place(focus),
        };
        let data = ActionData::SetTextSelection(selection);
        asked_action(&request(Action::SetTextSelection, Some(data)), |_| true)
    };
    let place = |run, character| AccessTextPosition {
        run: AccessNodeId::from_raw(run).expect("not 0"),
        character,
    };
    let asked = Asked::Selection {
        anchor: place(8, 3),
        caret: place(9, usize::MAX),
    };
    let node = AccessNodeId::from_raw(7).expect("not 0");
    assert_eq!(ask((8, 3), (9, usize::MAX)), Some((node, asked)));
    assert_eq!(ask((0, 3), (9, 0)), None);
    assert_eq!(
        asked_action(&request(Action::SetTextSelection, None), |_| true),
        None
    );
}

#[test]
fn a_hint_at_where_to_scroll_is_ignored() {
    let hint = Some(ActionData::ScrollHint(ScrollHint::TopEdge));
    assert_eq!(
        asked(Action::ScrollIntoView, hint),
        Some(AccessAction::ScrollIntoView)
    );
}

#[test]
fn requests_agg_gui_cannot_do_are_ignored() {
    assert_eq!(asked(Action::ShowContextMenu, None), None);
    let elsewhere = ActionRequest {
        target_tree: TreeId(accesskit::Uuid::from_u128(1)),
        ..request(Action::Click, None)
    };
    assert_eq!(asked_action(&elsewhere, |_| false), None);
    let no_node = ActionRequest {
        target_node: NodeId(0),
        ..request(Action::Click, None)
    };
    assert_eq!(asked_action(&no_node, |_| false), None);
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
