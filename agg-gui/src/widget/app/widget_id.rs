//! Which widget is which: [`WidgetId`], and [`Anchored`], a `WidgetId` that
//! can also say whether a widget at another place is that one moved there.
//!
//! A widget keeps its heap address for as long as it lives: children are boxed,
//! so a parent that reorders them never moves them. But an app that drops a list
//! and builds it again often gets the freed addresses back, in another order, so
//! an address alone may name a widget built since. What tells the two apart is
//! the stamp in the widget's [`WidgetBase`](crate::WidgetBase)
//! ([`AccessStamp`](crate::access::AccessStamp)), which no two widgets share.
//!
//! A widget without a `WidgetBase` of its own (most containers an app writes)
//! has no stamp. One found at the address it had, in the place it had, is taken
//! for it: were it another, that one would still be what stands there now.
//! Found in another place it has either moved or been dropped, and what is in it
//! decides: a widget that moves takes its contents along, so it is the same one
//! when a stamped widget that was in it still is, or when it was emptied, which
//! leaves its list of children where it was (a new empty one has none). If it
//! holds others now, it is taken for another. So a container that a list moves
//! and fills anew in one go is only followed if it embeds a `WidgetBase`. For one
//! that holds nothing stamped, then or now, there is nothing but the address to
//! go by, and it is followed, rightly or not. So it is for one that holds its first
//! stamped widget behind more than [`LOOKED_AT`] others: no more of what is in it
//! are looked at.
//!
//! A `TabView` notes the pages it moves as it moves them
//! (`widgets/tab_view/attic.rs`), so one filled anew before
//! the view moved it is followed, too.
//!
//! A widget that takes the focus should embed a `WidgetBase`: when one without
//! isn't in its place, the whole tree is searched for it (`focus_change.rs`), and
//! any widget without one and without contents that got its address is found.

use crate::widget::Widget;

/// A widget's identity, for as long as it lives. Take it once the widget is
/// boxed: moving an unboxed widget changes it.
///
/// No other widget with a [`WidgetBase`](crate::WidgetBase) ever has the same
/// one. A widget without may have that of a dropped one whose address it got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WidgetId {
    address: usize,
    size: usize,
    /// 0 for a widget without a `WidgetBase` of its own.
    stamp: u64,
}

impl WidgetId {
    /// The identity of `widget`.
    pub fn of(widget: &dyn Widget) -> Self {
        Self {
            address: address(widget),
            size: std::mem::size_of_val(widget),
            stamp: own_base(widget).map_or(0, |base| base.access_stamp.get()),
        }
    }

    /// Whether this is the identity of `widget`, which is stamped only if it
    /// may be.
    fn is(&self, widget: &dyn Widget) -> bool {
        self.address == address(widget) && *self == Self::of(widget)
    }
}

fn address(widget: &dyn Widget) -> usize {
    widget as *const dyn Widget as *const () as usize
}

/// The `WidgetBase` that is part of `widget` and lives as long as it. A wrapper
/// may answer with that of its child, which comes and goes without it.
fn own_base(widget: &dyn Widget) -> Option<&crate::WidgetBase> {
    let from = address(widget);
    widget.widget_base().filter(|base| {
        let base = *base as *const crate::WidgetBase as usize;
        (from..from + std::mem::size_of_val(widget)).contains(&base)
    })
}

/// How many stamped widgets inside one without a stamp are noted.
const INSIDE: usize = 4;
/// How many widgets are looked at to find them, so that a big subtree costs no
/// more than a small one.
const LOOKED_AT: usize = 16;

/// One widget along a path the app follows. Two are equal when they are of the
/// same widget.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Anchored {
    id: WidgetId,
    /// The stamps of the first widgets inside that have one, if it has none
    /// itself; 0 where there are no more.
    inside: [u64; INSIDE],
    /// Where its list of children is in memory.
    list: usize,
}

impl PartialEq for Anchored {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Anchored {}

impl Anchored {
    pub fn of(widget: &dyn Widget) -> Self {
        let id = WidgetId::of(widget);
        let mut inside = [0; INSIDE];
        if id.stamp == 0 {
            let (mut found, mut left) = (0, LOOKED_AT);
            note_inside(widget, &mut inside, &mut found, &mut left);
        }
        Self {
            id,
            inside,
            list: list_of(widget),
        }
    }

    pub fn id(&self) -> WidgetId {
        self.id
    }

    /// Whether `widget`, in the place this one had, is this one.
    pub fn stands_as(&self, widget: &dyn Widget) -> bool {
        self.id.is(widget)
    }

    /// Whether `widget`, in another place, is this one moved there. `below` are
    /// the widgets further down the path this one is on.
    pub fn moved_as(&self, widget: &dyn Widget, below: &[Self]) -> bool {
        if !self.id.is(widget) {
            return false;
        }
        if self.id.stamp != 0 {
            return true;
        }
        let below = below.iter().map(|anchored| anchored.id.stamp);
        let mut held = below.chain(self.inside).filter(|stamp| *stamp != 0);
        match held.clone().next() {
            Some(_) if widget.children().is_empty() => self.list == list_of(widget),
            Some(_) => held.any(|stamp| holds(widget, stamp)),
            None => Self::of(widget).inside == [0; INSIDE],
        }
    }
}

fn list_of(widget: &dyn Widget) -> usize {
    widget.children().as_ptr() as usize
}

/// Notes the stamps of the first stamped widgets below `widget`, stamping them
/// if they have none yet.
fn note_inside(widget: &dyn Widget, inside: &mut [u64], found: &mut usize, left: &mut usize) {
    for child in widget.children() {
        if *found == inside.len() || *left == 0 {
            return;
        }
        *left -= 1;
        if let Some(base) = own_base(child.as_ref()) {
            inside[*found] = base.access_stamp.get();
            *found += 1;
        }
        note_inside(child.as_ref(), inside, found, left);
    }
}

/// Whether the widget stamped `stamp` is somewhere below `widget`.
fn holds(widget: &dyn Widget, stamp: u64) -> bool {
    widget.children().iter().any(|child| {
        own_base(child.as_ref()).is_some_and(|base| base.access_stamp.given() == stamp)
            || holds(child.as_ref(), stamp)
    })
}
