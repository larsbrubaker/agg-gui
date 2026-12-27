//! The touch side of momentum scrolling: which lifts may fling, and catching
//! a running fling with a new finger.
//!
//! A `ScrollView` keeps scrolling after a finger flicks its content
//! (`widgets/scroll_view/fling.rs`). Two things about that need the touch
//! pipeline in [`crate::widget::App`], which this module carries between
//! them as thread-local state, like [`super::touch_pan_travel`]:
//!
//! - **Which release is a lift.** A touch pan's middle button is released
//!   when the finger lifts, but also when a second finger lands (the gesture
//!   becomes a pinch) and when the platform cancels the touch. Only the
//!   first throws the content: `App::on_touch_end` replays its commands
//!   inside [`while_lifting`], and a `ScrollView` flings only while
//!   [`lift_may_fling`] says so.
//! - **Catching.** A finger that lands on a view while it flings stops it
//!   there, as on every phone, and that touch is not a tap on whatever row
//!   happens to be under it (the user aimed at moving content). A flinging
//!   view registers its on-screen viewport ([`FlingRegistration`]);
//!   `App::on_touch_start` calls [`catch_at`] with the touch-down point, and
//!   when it lands on one, the view stops at its next layout (or at once, if
//!   the finger goes on to drag it) and the emulator turns the touch's tap
//!   and long press off (`TouchMouseEmu::catch_fling`). A finger elsewhere
//!   leaves the fling running and taps as usual.
//!
//! A view moves its fling on at each layout, so one that is no longer laid out
//! (it was hidden) would never end it, and catch every later touch in its old
//! place. `App::layout` therefore runs its tree's layout inside
//! [`laying_out`], which ends the app's flings that were not moved on.

use std::cell::{Cell, RefCell};

use crate::geometry::{Point, Rect};
use crate::widget::WidgetId;

thread_local! {
    /// The app whose finger is lifting (see [`while_lifting`]).
    static LIFTING: Cell<Option<WidgetId>> = const { Cell::new(None) };
    static FLINGS: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
}

/// One running fling: where its view shows on screen (logical, Y-up, the
/// space touches are hit-tested in) and whether a finger has caught it.
struct Entry {
    id: u64,
    /// The app whose finger threw it; `None` when no app did.
    app: Option<WidgetId>,
    /// Moved on in the layout under way.
    moved_on: bool,
    rect: Rect,
    caught: bool,
}

/// Whether a touch pan's release being dispatched now is its finger lifting
/// (which may fling), rather than a second finger landing or a cancel.
pub fn lift_may_fling() -> bool {
    LIFTING.with(|l| l.get().is_some())
}

/// Run `f` (the replay of a finger's lift in `app`, known by its root
/// widget) with [`lift_may_fling`] true.
pub(crate) fn while_lifting<R>(app: WidgetId, f: impl FnOnce() -> R) -> R {
    LIFTING.with(|l| l.set(Some(app)));
    let result = f();
    LIFTING.with(|l| l.set(None));
    result
}

/// Run `f` (the layout of `app`'s tree), and end the flings of that app whose
/// views were not laid out in it (see the module docs).
pub(crate) fn laying_out<R>(app: WidgetId, f: impl FnOnce() -> R) -> R {
    FLINGS.with(|flings| {
        for entry in flings.borrow_mut().iter_mut() {
            // Another app's layout may be under way around this one.
            entry.moved_on &= entry.app != Some(app);
        }
    });
    let result = f();
    FLINGS.with(|flings| {
        let mut flings = flings.borrow_mut();
        flings.retain(|entry| entry.moved_on || entry.app != Some(app));
    });
    result
}

/// Whether any view is flinging on this thread.
pub fn any_flinging() -> bool {
    FLINGS.with(|f| !f.borrow().is_empty())
}

/// A finger landed at `pos` (logical, Y-up): every fling whose view is under
/// it is caught. Returns whether one was.
pub(crate) fn catch_at(pos: Point) -> bool {
    FLINGS.with(|f| {
        let mut caught = false;
        for entry in f.borrow_mut().iter_mut() {
            if entry.rect.contains(pos) {
                entry.caught = true;
                caught = true;
            }
        }
        caught
    })
}

/// A running fling's place in the registry; dropping it (the fling ended,
/// or its view went away) takes the fling out.
pub(crate) struct FlingRegistration {
    id: u64,
}

impl FlingRegistration {
    /// Register a fling of the view showing at `rect` on screen.
    pub(crate) fn new(rect: Rect) -> Self {
        let id = NEXT_ID.with(|n| {
            let id = n.get();
            n.set(id.wrapping_add(1));
            id
        });
        FLINGS.with(|f| {
            f.borrow_mut().push(Entry {
                id,
                app: LIFTING.with(|l| l.get()),
                moved_on: false,
                rect,
                caught: false,
            })
        });
        Self { id }
    }

    /// The view is laid out: whether the fling goes on. Not once a finger has
    /// landed on the view, or a layout passed it by.
    pub(crate) fn move_on(&self) -> bool {
        FLINGS.with(|f| {
            let mut flings = f.borrow_mut();
            let entry = flings.iter_mut().find(|entry| entry.id == self.id);
            entry.is_some_and(|entry| {
                entry.moved_on = true;
                !entry.caught
            })
        })
    }
}

impl Drop for FlingRegistration {
    fn drop(&mut self) {
        // `try_with`: a view dropped during thread teardown has nothing left
        // to take itself out of.
        let _ = FLINGS.try_with(|f| f.borrow_mut().retain(|entry| entry.id != self.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_inside_anothers_does_not_end_its_flings() {
        let roots = [(); 2].map(|_| crate::widgets::Spacer::new());
        let [outer, inner] = roots.each_ref().map(|root| WidgetId::of(root));
        let fling = while_lifting(outer, || FlingRegistration::new(Rect::default()));
        laying_out(outer, || {
            assert!(fling.move_on());
            laying_out(inner, || {});
        });
        assert!(any_flinging());
        laying_out(outer, || {});
        assert!(!any_flinging());
    }
}
