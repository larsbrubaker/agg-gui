//! A [`TextArea`]'s suggestion list against text that changed without the
//! list being asked again (`text_area/suggestions.rs`): text the app sets,
//! an edit or a caret move made through the shared [`TextEditState`] while
//! the area keeps focus. The list's span no longer describes the text, so
//! it closes rather than rewrite those bytes, and Tab does what it does with
//! no list. Also text that arrives as [`Event::TextInput`] (a soft keyboard,
//! an input-method commit), which asks the provider as a typed character
//! does. Shares the helpers of `suggestions_tests.rs`.

use super::*;
use crate::widgets::text_field_core::TextEditState;

/// Change the area's buffer from outside the area, as another owner of the
/// shared edit state does, advancing the content epoch as such a writer must.
fn edit_outside(state: &Rc<RefCell<TextEditState>>, f: impl FnOnce(&mut TextEditState)) {
    let mut st = state.borrow_mut();
    f(&mut st);
    st.note_text_change();
}

#[test]
fn set_text_closes_the_list_and_tab_then_indents() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    assert!(c.is_open());
    ta.set_text("zzzz world");
    assert!(!c.is_open(), "new text closes the list");
    key(&mut ta, Key::Tab);
    assert_eq!(
        ta.text(),
        "    zzzz world",
        "Tab indents at the caret set_text left at the start"
    );
}

#[test]
fn set_text_as_undo_baseline_closes_the_list() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    assert!(c.is_open());
    ta.set_text_as_undo_baseline("zzzz world", 2);
    assert!(!c.is_open(), "a loaded document closes the list");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "zz    zz world");
}

#[test]
fn an_edit_through_the_shared_state_keeps_tab_from_accepting_a_stale_span() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    assert!(c.is_open());
    // Text before the word, the caret carried along: the list's span (0..2)
    // now covers "zz".
    edit_outside(&ta.edit_state(), |st| {
        st.text.insert_str(0, "zz");
        st.cursor += 2;
        st.anchor += 2;
    });
    assert!(ta.focused, "the area keeps focus");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "zzap    ", "no accept: Tab indents");
    assert!(!c.is_open());
}

#[test]
fn a_text_change_under_an_unmoved_caret_keeps_tab_from_accepting() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    edit_outside(&ta.edit_state(), |st| st.text.replace_range(0..1, "b"));
    assert_eq!(ta.cursor(), 2, "the caret is where the list was asked");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "bp    ");
    assert!(!c.is_open());
}

#[test]
fn a_caret_placed_from_outside_keeps_tab_from_accepting() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    {
        // A caret move alone does not advance the content epoch.
        let state = ta.edit_state();
        let mut st = state.borrow_mut();
        st.cursor = 0;
        st.anchor = 0;
    }
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "    ap", "Tab indents at the moved caret");
    assert!(!c.is_open());
}

/// A harness whose area's shared edit state is in hand.
fn harness_with_state() -> (Harness, Rc<RefCell<TextEditState>>) {
    let mut state = None;
    let h = Harness::new("", |ta| {
        state = Some(ta.edit_state());
        ta
    });
    (h, state.expect("the area's edit state"))
}

#[test]
fn a_frame_after_an_outside_edit_closes_the_list() {
    let (mut h, state) = harness_with_state();
    h.type_str("ap");
    assert!(
        h.controller.is_open(),
        "the list survives the area's own frames"
    );
    edit_outside(&state, |st| {
        st.text.insert_str(0, "zz");
        st.cursor += 2;
        st.anchor += 2;
    });
    h.frame();
    assert!(
        !h.controller.is_open(),
        "a list over moved text is not painted"
    );
    assert_eq!(h.area().text(), "zzap");
}

#[test]
fn clicking_a_row_after_an_outside_edit_does_not_accept() {
    let (mut h, state) = harness_with_state();
    h.type_str("ap");
    let row = h.controller.row_bounds(0).expect("row in view");
    let center = Point::new(row.x + row.width / 2.0, row.y + row.height / 2.0);
    edit_outside(&state, |st| {
        st.text.insert_str(0, "zz");
        st.cursor += 2;
        st.anchor += 2;
    });
    h.click(center);
    assert_eq!(h.area().text(), "zzap", "the stale span is not rewritten");
    assert!(!h.controller.is_open());
}

#[test]
fn text_input_without_a_composition_opens_the_list_like_typing() {
    let c = controller();
    let mut ta = area("x ", &c);
    // A browser's soft keyboard delivers each character as text input.
    ta.on_event(&Event::TextInput { text: "a".into() });
    ta.on_event(&Event::TextInput { text: "p".into() });
    assert!(c.is_open(), "text input asks the provider");
    assert_eq!(c.labels(), ["apple", "apricot"]);
    ta.on_event(&Event::TextInput { text: "r".into() });
    assert_eq!(c.labels(), ["apricot"], "and refilters");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "x apricot");
}

#[test]
fn an_input_method_commit_may_open_the_list() {
    let c = controller();
    let mut ta = area("", &c);
    ta.on_event(&Event::ImePreedit {
        text: "ap".into(),
        cursor: Some((2, 2)),
    });
    assert!(!c.is_open(), "never over a composition");
    ta.on_event(&Event::TextInput { text: "ap".into() });
    assert_eq!(ta.text(), "ap");
    assert!(c.is_open(), "the committed word asks the provider");
    assert_eq!(c.labels(), ["apple", "apricot"]);
}
