//! Telling one widget from another: [`AccessStamp`], the mark an
//! accessibility walk leaves in a widget's `WidgetBase`, and [`Identity`],
//! what the walk knows a widget by.
//!
//! A heap address does not name a widget: an app that drops a list and builds
//! it again gets the freed addresses back, often in the same order, so each
//! new row would pass for the old row above it. A stamp is never handed out
//! twice, and `App` tells widgets apart by it too ([`WidgetId`]).
//! `focus::FocusStamp` says which widget was told it has the focus.

use crate::widget::WidgetId;
use crate::Widget;
use std::sync::atomic::{AtomicU64, Ordering};

/// Marks one widget for as long as it lives; set when an accessibility walk
/// first sees it, or `App` has to know it again (the pointer or the focus is on
/// it).
///
/// Widgets only carry it, in [`WidgetBase`](crate::WidgetBase). A new or
/// cloned `WidgetBase` holds none, because a clone belongs to another widget.
/// Atomic only so that a `WidgetBase` stays `Send` and `Sync` though the walk
/// sets the stamp through a shared reference.
#[derive(Debug, Default)]
pub struct AccessStamp(AtomicU64);

impl Clone for AccessStamp {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl AccessStamp {
    /// This stamp's number, 0 if it was given none.
    pub(crate) fn given(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    /// This stamp's number, given now if it has none. Never 0.
    pub(crate) fn get(&self) -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let set = self.given();
        if set != 0 {
            return set;
        }
        let fresh = NEXT.fetch_add(1, Ordering::Relaxed);
        match self
            .0
            .compare_exchange(0, fresh, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => fresh,
            Err(already) => already,
        }
    }
}

/// What a widget is known by from one walk to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Identity {
    /// Its stamp: this very widget.
    Stamp(u64),
    /// Its address, for a widget without a `WidgetBase`: this widget, or one
    /// built since that got its address.
    Address(WidgetId),
}

impl Identity {
    /// The identity of `widget`, stamping it if it has no stamp yet.
    pub(crate) fn of(widget: &dyn Widget) -> Self {
        match widget.widget_base() {
            Some(base) => Self::Stamp(base.access_stamp.get()),
            None => Self::Address(WidgetId::of(widget)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::WidgetBase;

    #[test]
    fn a_stamp_stays_and_a_clone_gets_its_own() {
        fn shared_between_threads<T: Send + Sync>(_: &T) {}
        let base = WidgetBase::new();
        shared_between_threads(&base);
        let stamp = base.access_stamp.get();
        assert_eq!(base.access_stamp.get(), stamp);
        assert_ne!(base.clone().access_stamp.get(), stamp);
        assert_ne!(WidgetBase::new().access_stamp.get(), stamp);
    }
}
