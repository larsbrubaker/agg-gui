//! Which widgets are reported, under which parent, named how, where, and with
//! what state.

use super::*;
use crate::set_device_scale;

#[test]
fn undescribed_containers_are_transparent_and_order_is_child_order() {
    let mut raised = label("A");
    raised.base.as_mut().unwrap().draw_on_top_of_siblings = true;
    let group = probe(Some(AccessNode::new(AccessRole::Group).with_name("G")));
    let app = app_of(vec![
        plain(vec![plain(vec![raised, label("B")])]),
        group.holding(vec![plain(vec![label("C")])]),
        label("D"),
    ]);
    assert_eq!(
        outline(&full(&app)),
        [
            "0 Window Test",
            "1 Label A",
            "1 Label B",
            "1 Group G",
            "2 Label C",
            "1 Label D"
        ]
    );
}

#[test]
fn unpainted_subtrees_are_left_out() {
    let hidden = plain(vec![label("hidden")]);
    hidden.visible.set(false);
    let faded = Probe {
        unpainted: true,
        ..plain(vec![label("faded")])
    };
    let header = AccessNode::new(AccessRole::Group).with_name("header");
    let floating = Probe {
        overlay: true,
        ..label("floating")
    };
    let collapsed = Probe {
        collapsed: true,
        ..probe(Some(header))
    }
    .holding(vec![plain(vec![label("folded away"), floating])]);
    let app = app_of(vec![hidden, faded, collapsed]);
    assert_eq!(
        outline(&full(&app)),
        ["0 Window Test", "1 Group header", "2 Label floating"]
    );
}

#[test]
fn blocked_and_disabled_nodes_are_disabled_and_offer_nothing() {
    let blocker = Probe {
        blocks: true,
        ..plain(vec![button("blocked")])
    };
    let app = app_of(vec![
        blocker,
        Probe {
            enabled: false,
            ..button("off")
        },
        button("on"),
    ]);
    let update = full(&app);
    for name in ["blocked", "off"] {
        let n = named(&update, name);
        assert!(
            n.node.disabled && !n.focusable && n.node.actions.is_empty(),
            "{name}"
        );
    }
    let on = named(&update, "on");
    assert!(!on.node.disabled && on.focusable);
    assert_eq!(
        on.node.actions,
        [AccessActionKind::Click, AccessActionKind::Focus]
    );
}

#[test]
fn names_drop_icons_and_fall_back_in_order() {
    let role = || AccessNode::new(AccessRole::Button);
    let gathering = || role().with_name_from_descendants().with_children_folded();
    let app = app_of(vec![
        label(" \u{f0c7} Save\u{f0000} "),
        label("\u{f0c7}"),
        button("own").with_access_name("given"),
        probe(Some(gathering())).with_tooltip("tip").holding(vec![
            label("\u{f0c7}"),
            plain(vec![label("Open"), label("file")]),
        ]),
        probe(Some(gathering().with_name("\u{f0c7}")))
            .with_tooltip("tip")
            .holding(vec![label("\u{f00d}")]),
        probe(Some(role())),
        probe(None).with_access_name("Panel"),
        probe(None).with_access_name("\u{f0c7}"),
    ]);
    assert_eq!(
        outline(&full(&app)),
        [
            "0 Window Test",
            "1 Label Save",
            "1 Button given",
            "1 Button Open file",
            "1 Button tip",
            "1 Button -",
            "1 Group Panel",
        ]
    );
}

#[test]
fn an_access_name_without_a_widget_base_has_no_effect() {
    let app = app_of(vec![Probe {
        base: None,
        ..probe(None)
    }
    .with_access_name("lost")]);
    assert_eq!(outline(&full(&app)), ["0 Window Test"]);
}

#[test]
fn an_undescribed_focusable_widget_gives_nothing_of_its_text_away() {
    let field = Probe {
        focusable: true,
        text: Some("hunter2".into()),
        ..probe(None)
    };
    let mut app = app_of(vec![field.with_tooltip("Password")]);
    tab(&mut app, 1);
    let update = full(&app);
    let n = named(&update, "Password");
    assert_eq!(n.node.role, AccessRole::Unknown);
    assert_eq!(update.focus, n.id);
    assert!(!format!("{update:?}").contains("hunter2"));
}

#[test]
fn bounds_are_physical_pixels_from_the_top_left() {
    for scale in [1.0, 2.0] {
        set_device_scale(scale);
        let part = AccessVirtualChild {
            key: 1,
            bounds: Rect::new(0.0, 10.0, 20.0, 5.0),
            node: AccessNode::new(AccessRole::Label).with_name("part"),
        };
        let node = AccessNode::new(AccessRole::Group)
            .with_name("inner")
            .with_virtual_child(part);
        let outer = plain(vec![probe(Some(node)).at(10.0, 10.0, 20.0, 15.0)]);
        // Sticks out of the root: bounds are not clipped.
        let out = label("out").at(190.0, -30.0, 40.0, 10.0);
        let mut app = App::new(Box::new(plain(vec![outer.at(5.0, 40.0, 100.0, 50.0), out])));
        app.layout(Size::new(200.0 * scale, 100.0 * scale));
        let update = full(&app);
        set_device_scale(1.0);
        let px = |x, y, w, h| Rect::new(x * scale, y * scale, w * scale, h * scale);
        assert_eq!(named(&update, "Test").bounds, px(0.0, 0.0, 200.0, 100.0));
        assert_eq!(named(&update, "inner").bounds, px(15.0, 35.0, 20.0, 15.0));
        assert_eq!(named(&update, "part").bounds, px(15.0, 35.0, 20.0, 5.0));
        assert_eq!(named(&update, "out").bounds, px(190.0, 120.0, 40.0, 10.0));
    }
}

#[test]
fn bounds_rise_with_the_tree_over_the_on_screen_keyboard() {
    use crate::widget::keyboard_scroll::{reset_lift_for_test, set_lift_for_test};
    let app = app_of(vec![label("A").at(0.0, 0.0, 10.0, 10.0)]);
    set_lift_for_test(30.0);
    let update = full(&app);
    reset_lift_for_test();
    assert_eq!(named(&update, "A").bounds, Rect::new(0.0, 60.0, 10.0, 10.0));
}

/// A radio group with options 1 and 2, the second active.
fn options() -> Probe {
    let option = |key, name: &str| AccessVirtualChild {
        key,
        bounds: Rect::new(0.0, 0.0, 5.0, 5.0),
        node: AccessNode::new(AccessRole::RadioButton)
            .with_name(name)
            .with_action(AccessActionKind::Click),
    };
    let node = AccessNode::new(AccessRole::RadioGroup)
        .with_name("choice")
        .with_virtual_child(option(1, "one"))
        .with_virtual_child(option(2, "two"))
        .with_active_child(Some(2));
    Probe {
        focusable: true,
        ..probe(Some(node))
    }
}

#[test]
fn focus_is_on_the_active_virtual_child() {
    let mut app = app_of(vec![options()]);
    let update = full(&app);
    assert_eq!(update.focus, update.root, "nothing has the focus");
    tab(&mut app, 1);
    let update = full(&app);
    assert_eq!(update.focus, named(&update, "two").id);
    assert!(named(&update, "two").focusable && !named(&update, "one").focusable);
}

#[test]
fn focus_in_a_folded_widget_is_on_the_widget_folding_it() {
    let node = AccessNode::new(AccessRole::Group)
        .with_name("folding")
        .with_children_folded();
    let mut app = app_of(vec![probe(Some(node)).holding(vec![button("inside")])]);
    tab(&mut app, 1);
    let update = full(&app);
    assert_eq!(update.focus, named(&update, "folding").id);
    assert_eq!(outline(&update), ["0 Window Test", "1 Group folding"]);
}

#[test]
fn only_a_modal_that_says_so_hides_the_rest() {
    let sheet = |modal| {
        let node = AccessNode::new(AccessRole::Dialog)
            .with_name("sheet")
            .with_modal(modal);
        let sheet = Probe {
            modal: true,
            ..probe(Some(node))
        };
        let sheet = sheet.at(10.0, 10.0, 50.0, 50.0).holding(vec![button("OK")]);
        app_of(vec![
            button("behind"),
            plain(vec![sheet]).at(5.0, 5.0, 100.0, 90.0),
        ])
    };
    // The sheet shows after "behind" got the focus, which Tab cannot give it since.
    let mut app = app_of(vec![button("behind")]);
    tab(&mut app, 1);
    let sheet_layer = root_children(&mut sheet(true)).remove(1);
    root_children(&mut app).push(sheet_layer);
    let update = full(&app);
    assert_eq!(
        outline(&update),
        ["0 Window Test", "1 Dialog sheet", "2 Button OK"]
    );
    assert_eq!(
        named(&update, "sheet").bounds,
        Rect::new(15.0, 35.0, 50.0, 50.0)
    );
    assert_eq!(update.focus, update.root, "the focus is behind the modal");
    tab(&mut app, 1);
    let update = full(&app);
    assert_eq!(update.focus, named(&update, "OK").id);

    assert_eq!(
        outline(&full(&sheet(false))),
        [
            "0 Window Test",
            "1 Button behind",
            "1 Dialog sheet",
            "2 Button OK"
        ]
    );
}

#[test]
fn a_popup_or_dialog_in_a_dialog_does_not_uncover_what_is_behind() {
    let modal = |name: &str, says_so| {
        let node = AccessNode::new(AccessRole::Dialog)
            .with_name(name)
            .with_modal(says_so);
        Probe {
            modal: true,
            ..probe(Some(node))
        }
    };
    let app = |inner: Probe| {
        let outer = modal("outer", true).holding(vec![button("OK"), plain(vec![inner])]);
        app_of(vec![button("behind"), outer])
    };
    let popup = Probe {
        modal: true,
        ..button("open combo")
    };
    assert_eq!(
        outline(&full(&app(popup))),
        [
            "0 Window Test",
            "1 Dialog outer",
            "2 Button OK",
            "2 Button open combo"
        ]
    );
    let inner = modal("inner", true).holding(vec![button("Yes")]);
    assert_eq!(
        outline(&full(&app(inner))),
        ["0 Window Test", "1 Dialog inner", "2 Button Yes"]
    );
}

#[test]
fn a_tip_that_follows_the_pointer_names_nothing() {
    let tipped = |p: Probe| Probe {
        hover_tip: Some("row under the mouse".into()),
        ..p
    };
    let app = app_of(vec![
        tipped(Probe {
            focusable: true,
            ..probe(None)
        }),
        tipped(probe(Some(AccessNode::new(AccessRole::Button)))).with_tooltip("fixed"),
    ]);
    assert_eq!(
        outline(&full(&app)),
        ["0 Window Test", "1 Unknown -", "1 Button fixed"]
    );
}

#[test]
fn a_node_can_be_smaller_than_its_widget() {
    set_device_scale(2.0);
    let node = AccessNode::new(AccessRole::Dialog)
        .with_name("panel")
        .with_bounds(Rect::new(20.0, 10.0, 30.0, 40.0));
    let mut app = App::new(Box::new(plain(vec![
        probe(Some(node)).at(5.0, 5.0, 100.0, 90.0)
    ])));
    app.layout(Size::new(400.0, 200.0));
    let update = full(&app);
    set_device_scale(1.0);
    let panel = named(&update, "panel");
    assert_eq!(panel.bounds, Rect::new(50.0, 90.0, 60.0, 80.0));
    assert_eq!(panel.node.bounds, None, "said once, resolved");
}

#[test]
fn values_drop_icons() {
    let values = ["\u{F00D} Bold ", "\u{F00D}", ""].map(|value| {
        let node = AccessNode::new(AccessRole::ComboBox)
            .with_name("combo")
            .with_value(value);
        let update = full(&app_of(vec![probe(Some(node))]));
        named(&update, "combo").node.value.clone()
    });
    assert_eq!(values, [Some("Bold".to_string()), None, None]);
}
