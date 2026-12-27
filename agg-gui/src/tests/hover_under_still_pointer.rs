//! What the pointer is over is said at pointer events: a layout between two
//! of them changes nothing of it, whatever the app rebuilt there. A widget
//! that rebuilds itself under a resting pointer (a graph at each new sample)
//! goes by that: the one it was is still reported as hovered. Only a widget
//! that is hidden loses its hover at the layout, and then only that one does
//! (`App::drop_hidden_hover`).

use std::cell::Cell;
use std::rc::Rc;

use super::touch_pan_fixtures::Board;
use crate::UnderMouseState::{FirstUnderMouse, NotUnderMouse, UnderMouseNotFirst};
use crate::{
    under_mouse_state_of, App, Conditional, Rect, Size, UnderMouseState, Widget, WidgetId,
};

const VIEW: Size = Size {
    width: 200.0,
    height: 100.0,
};
const ALL: Rect = Rect {
    x: 0.0,
    y: 0.0,
    width: 200.0,
    height: 100.0,
};
/// Children of the root, the last one on top.
const COVERED: usize = 0;
const HIDEABLE: usize = 1;
const TOP: usize = 2;

fn board() -> Board {
    Board::new(VIEW.width, VIEW.height)
}

/// Three widgets over each other under the pointer, or the middle one beside
/// it; the cell hides that one.
fn app(beside: bool) -> (App, Rc<Cell<bool>>) {
    let shown = Rc::new(Cell::new(true));
    let place = match beside {
        true => Rect::new(150.0, 0.0, 50.0, 100.0),
        false => ALL,
    };
    let hideable = Conditional::new(Rc::clone(&shown), Box::new(board()));
    let root = board()
        .place(ALL, Box::new(board()))
        .place(place, Box::new(hideable))
        .place(ALL, Box::new(board()));
    let mut app = App::new(Box::new(root));
    app.layout(VIEW);
    app.on_mouse_move(50.0, 50.0);
    (app, shown)
}

fn id(app: &App, child: usize) -> WidgetId {
    WidgetId::of(app.root().children()[child].as_ref())
}

/// Another widget in the place of `child`; the old one, still alive, so that
/// the new one has an address of its own.
fn rebuild(app: &mut App, child: usize) -> Box<dyn Widget> {
    std::mem::replace(&mut app.root_mut().children_mut()[child], Box::new(board()))
}

fn states(ids: &[WidgetId]) -> Vec<UnderMouseState> {
    ids.iter().map(|&id| under_mouse_state_of(id)).collect()
}

#[test]
fn a_rebuild_changes_no_hover_until_the_pointer_moves() {
    let (mut app, _shown) = app(false);
    let old = [id(&app, TOP), id(&app, COVERED)];
    assert_eq!(states(&old), [FirstUnderMouse, UnderMouseNotFirst]);
    let _alive = [rebuild(&mut app, TOP), rebuild(&mut app, COVERED)];
    let new = [id(&app, TOP), id(&app, COVERED)];
    let chain = app.hovered_chain().map(<[usize]>::to_vec);
    app.layout(VIEW);
    assert_eq!(states(&old), [FirstUnderMouse, UnderMouseNotFirst]);
    assert_eq!(states(&new), [NotUnderMouse; 2]);
    assert_eq!(app.hovered_chain(), chain.as_deref());
    assert_eq!(app.first_under_mouse(), Some(&[TOP][..]));
    app.on_mouse_move(51.0, 50.0);
    assert_eq!(states(&new), [FirstUnderMouse, UnderMouseNotFirst]);
    assert_eq!(states(&old), [NotUnderMouse; 2]);
}

#[test]
fn hiding_another_widget_leaves_a_rebuilt_one_as_it_was() {
    // Beside the pointer, or covered under it.
    for beside in [true, false] {
        let (mut app, shown) = app(beside);
        let old = [id(&app, TOP), id(&app, COVERED)];
        let hidden = id(&app, HIDEABLE);
        let before = if beside {
            NotUnderMouse
        } else {
            UnderMouseNotFirst
        };
        assert_eq!(under_mouse_state_of(hidden), before);
        let _alive = [rebuild(&mut app, TOP), rebuild(&mut app, COVERED)];
        let new = [id(&app, TOP), id(&app, COVERED)];
        shown.set(false);
        app.layout(VIEW);
        assert_eq!(under_mouse_state_of(hidden), NotUnderMouse, "{beside}");
        assert_eq!(states(&old), [FirstUnderMouse, UnderMouseNotFirst]);
        assert_eq!(states(&new), [NotUnderMouse; 2]);
        assert_eq!(app.first_under_mouse(), Some(&[TOP][..]));
    }
}

#[test]
fn hiding_the_hovered_widget_leaves_a_rebuilt_covered_one_as_it_was() {
    let (mut app, shown) = app(false);
    // The hideable one on top.
    let children = app.root_mut().children_mut();
    children.pop();
    app.layout(VIEW);
    app.on_mouse_move(51.0, 50.0);
    let (hidden, covered) = (id(&app, HIDEABLE), id(&app, COVERED));
    let root = WidgetId::of(app.root());
    assert_eq!(states(&[root, covered]), [UnderMouseNotFirst; 2]);
    let _alive = rebuild(&mut app, COVERED);
    let new = id(&app, COVERED);
    shown.set(false);
    app.layout(VIEW);
    assert_eq!(states(&[hidden, new]), [NotUnderMouse; 2]);
    assert_eq!(states(&[root, covered]), [UnderMouseNotFirst; 2]);
    assert_eq!(app.hovered_chain(), Some(&[][..]));
    assert_eq!(app.first_under_mouse(), None);
    app.on_mouse_move(52.0, 50.0);
    assert_eq!(states(&[new, root]), [FirstUnderMouse, UnderMouseNotFirst]);
}

#[test]
fn a_covered_widget_that_moved_keeps_its_hover_when_its_old_place_is_hidden() {
    let (mut app, shown) = app(false);
    let moved = id(&app, COVERED);
    app.root_mut().children_mut().swap(COVERED, HIDEABLE);
    let hidden = id(&app, COVERED);
    shown.set(false);
    app.layout(VIEW);
    assert_eq!(
        states(&[moved, hidden]),
        [UnderMouseNotFirst, NotUnderMouse]
    );
}
