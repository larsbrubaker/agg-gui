//! Activating a row (a double click, one tap where taps activate, or Enter on the selection:
//! `activate_selection`), the browser's config and report, and its app slot. A folder opens. A
//! browser whose double clicks go to its host (`DoubleClickTarget::Host`: a save or open dialog)
//! keeps a part's activation as an [`ItemEvent`] for the host to take (`take_item_events`);
//! otherwise it is queued as a snapshot (`BrowserRef`, `Entry`) and handed to the config's
//! `BrowserActions::activate` by `run_hooks`. Every public way to activate a row (`activate`,
//! `activate_selection`, `click`, `press`, `finish_tap`) takes the shared state, queues under its
//! borrow and runs the hooks once the borrow has ended, so a hook may borrow the browser and no
//! activation is left waiting; the queue-only forms are private.
//!
//! A finger has no double click, so a list can act on one tap instead, on a plain press's release
//! that did not drag (a finger drag that scrolls the list lets go of its press without a release,
//! and so acts on nothing). A list that activates on one tap (`tap_activates`, a phone's popup
//! browser) does it for any row. A list whose finger taps open folders
//! (`finger_tap_opens_folders`, dialogs on touch screens) does it only for a folder and only when
//! a finger made the press (`agg_gui::last_press_was_touch`), so a mouse keeps its click to select
//! and double click to open, and a part's tap, which in a dialog would set off its Save, only
//! selects it. Part of `state/mod.rs`, whose fields it reads.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use crate::actions::Activation;
use crate::config::{BrowserConfig, ErrorReport};
use crate::entry::{BrowserRef, Entry};

use super::{BrowserEntry, BrowserState, ItemEvent};

impl BrowserState {
    /// The browser's config: its hooks and options.
    pub fn config(&self) -> &BrowserConfig {
        &self.config
    }

    /// Where the browser reports an error the user should see: the config's report, or without
    /// one the browser's status line (`status`). Called with the message alone, so it may be
    /// called while the state is borrowed.
    pub fn report(&self) -> ErrorReport {
        if let Some(report) = &self.config.report {
            return Rc::clone(report);
        }
        let status = Rc::clone(&self.status);
        Rc::new(move |message: &str| {
            *status.borrow_mut() = message.to_string();
            agg_gui::animation::request_draw();
        })
    }

    /// The app's own data for this browser, when it is a `T` (the value `with_config` was given
    /// or `set_app_slot` last put there).
    pub fn app_slot<T: 'static>(&self) -> Option<&T> {
        self.app.downcast_ref::<T>()
    }

    /// The app's own data for this browser, to change it, when it is a `T`.
    pub fn app_slot_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.app.downcast_mut::<T>()
    }

    /// The app's own data for this browser, to change it: what is there when it is a `T`, else
    /// what `make` gives, put in the slot in place of what was there. An app whose views all set
    /// their data still gets a value from a browser made without it.
    pub fn app_slot_or_insert_with<T: 'static>(&mut self, make: impl FnOnce() -> T) -> &mut T {
        if !self.app.is::<T>() {
            self.app = Box::new(make());
        }
        match self.app.downcast_mut::<T>() {
            Some(data) => data,
            // The slot holds a `T`: it was one, or was given one just above.
            None => unreachable!("the app slot holds the type it was just given"),
        }
    }

    /// Puts `data` in the app slot in place of what was there.
    pub fn set_app_slot<T: 'static>(&mut self, data: T) {
        self.app = Box::new(data) as Box<dyn Any>;
    }

    /// Makes one tap on a row activate it, as a double click does.
    pub fn set_tap_activates(&mut self, tap: bool) {
        self.tap_activates = tap;
        self.tap_pending = None;
    }

    /// Whether one tap on a row activates it.
    pub fn tap_activates(&self) -> bool {
        self.tap_activates
    }

    /// Whether the press on row `index` now being handled is a finger's on a folder that one tap
    /// opens.
    fn finger_tap_opens(&self, index: usize) -> bool {
        self.finger_tap_opens_folders
            && agg_gui::last_press_was_touch()
            && matches!(self.listed_entry(index), Some(BrowserEntry::Container(_)))
    }

    /// A plain left press on row `index` (no keys held): with taps activating (or this a finger's
    /// press on a folder whose tap opens it), its release activates the row unless it dragged.
    /// Any other press forgets an earlier one's row.
    pub fn begin_tap(&mut self, index: Option<usize>) {
        self.tap_pending = index.filter(|&i| self.tap_activates || self.finger_tap_opens(i));
    }

    /// Whether a press is waiting for its release to activate its row as a tap.
    pub fn tap_pending(&self) -> bool {
        self.tap_pending.is_some()
    }

    /// The press on row `index` ended; `activate` when it was a tap (no drag, not the item menu's
    /// hot spot), which then activates the row its press began on, the hooks running once
    /// `state`'s borrow has ended.
    pub fn finish_tap(state: &Rc<RefCell<Self>>, index: usize, activate: bool) {
        state.borrow_mut().finish_tap_in(index, activate);
        Self::run_hooks(state);
    }

    /// `finish_tap`'s queueing half.
    fn finish_tap_in(&mut self, index: usize, activate: bool) {
        if self.tap_pending.take() == Some(index) && activate {
            self.activate_in(index, Activation::Tap);
        }
    }

    /// A double click (or an activating tap) on the row at `index` (see the module header), the
    /// hooks running once `state`'s borrow has ended.
    pub fn activate(state: &Rc<RefCell<Self>>, index: usize, how: Activation) {
        state.borrow_mut().activate_in(index, how);
        Self::run_hooks(state);
    }

    /// `activate`'s queueing half: an item's activation waits for `run_hooks`. Kept private so
    /// no caller can queue one and leave it waiting.
    pub(super) fn activate_in(&mut self, index: usize, how: Activation) {
        if let Some(entry) = self.listed_entry(index) {
            self.activate_entry_in(entry, how);
        }
    }

    /// Queues the activation of `entry`, a row the list shows (see `activate_in`).
    fn activate_entry_in(&mut self, entry: BrowserEntry, how: Activation) {
        match entry {
            BrowserEntry::Container(link) => self.open(link.as_ref()),
            entry @ BrowserEntry::Item(_) if self.item_events.is_some() => {
                if let Some(events) = self.item_events.as_mut() {
                    events.push(ItemEvent::Activated(entry));
                }
            }
            BrowserEntry::Item(item) => {
                let entry = Entry::new(item, self.path_names());
                let browser = self.snapshot();
                self.pending_activations.push((browser, entry, how));
            }
        }
    }

    /// Enter on the list: opens the selection as a double click on it would, the hooks running
    /// once `state`'s borrow has ended. One selected row is activated, a folder opening. Of
    /// several, every selected item is activated, in the list's order (as double clicking each
    /// in turn), and the folders among them are left, since one list shows one folder. More
    /// items than the options' `open_many` allows are opened only once the app's dialogs confirm
    /// its question (`BrowserDialogs::confirm`, asked with the state let go); a no opens none and
    /// leaves the selection. A yes opens those of them the list still shows: the folder may have
    /// changed, or another shown, while the question was open. Answers whether Enter was taken (activated, or asked): with nothing
    /// selected, or only folders among several, Enter is the app's (a dialog's own Enter).
    pub fn activate_selection(state: &Rc<RefCell<Self>>) -> bool {
        let rows = state.borrow().selection_to_open();
        if rows.is_empty() {
            return false;
        }
        let ask = {
            let s = state.borrow();
            let many = s.config.options.open_many.as_ref();
            many.filter(|many| rows.len() > many.above)
                .map(|many| ((many.question)(rows.len()), Rc::clone(&s.config.dialogs)))
        };
        match ask {
            None => Self::activate_entries(state, rows),
            Some((question, dialogs)) => {
                let weak = Rc::downgrade(state);
                dialogs.confirm(
                    question,
                    Box::new(move |yes| {
                        if let Some(state) = weak.upgrade().filter(|_| yes) {
                            let listed: Vec<BrowserEntry> = {
                                let s = state.borrow();
                                let still = |e: &BrowserEntry| s.listed_position(e).is_some();
                                rows.into_iter().filter(still).collect()
                            };
                            Self::activate_entries(&state, listed);
                        }
                    }),
                );
            }
        }
        true
    }

    /// Activates `rows` by Enter, in their order, the hooks running once the borrow has ended.
    fn activate_entries(state: &Rc<RefCell<Self>>, rows: Vec<BrowserEntry>) {
        {
            let mut s = state.borrow_mut();
            for entry in rows {
                s.activate_entry_in(entry, Activation::Enter);
            }
        }
        Self::run_hooks(state);
    }

    /// The rows Enter opens (see `activate_selection`), in the list's order: a row found by its
    /// object, or by its identity (`identity_key`) when the folder listed it again as a new
    /// object since it was selected; a row the list no longer shows is left.
    fn selection_to_open(&self) -> Vec<BrowserEntry> {
        let mut rows: Vec<(usize, BrowserEntry)> = self
            .selected
            .iter()
            .filter_map(|s| Some((self.listed_position(s)?, s.clone())))
            .collect();
        rows.sort_by_key(|(index, _)| *index);
        rows.dedup_by_key(|(index, _)| *index);
        if rows.len() > 1 {
            rows.retain(|(_, entry)| matches!(entry, BrowserEntry::Item(_)));
        }
        rows.into_iter().map(|(_, entry)| entry).collect()
    }

    /// Where the list shows `entry`: found by its object, or by its identity (`identity_key`)
    /// when the folder listed it again as a new object; `None` when the list no longer shows it.
    fn listed_position(&self, entry: &BrowserEntry) -> Option<usize> {
        let key = entry.identity_key();
        self.listed
            .iter()
            .position(|e| e.same_row(entry))
            .or_else(|| self.listed.iter().position(|e| e.identity_key() == key))
    }

    /// The clicks and double clicks since the last ask, for a host that hears them
    /// (`DoubleClickTarget::Host`); always empty otherwise.
    pub fn take_item_events(&mut self) -> Vec<ItemEvent> {
        self.item_events
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The browser as hooks are handed it: the open folder's path, place and writability, the
    /// selection, and a live handle back to this state.
    pub fn snapshot(&self) -> BrowserRef {
        let path: Rc<[String]> = self.path_names().into();
        let selection: Vec<Entry> = self
            .selected_entries()
            .iter()
            .map(|entry| entry.to_entry(Rc::clone(&path)))
            .collect();
        let active = self.active_container();
        let place = active.as_ref().and_then(|c| c.place());
        let writable = active.as_ref().is_some_and(|c| c.as_writable().is_some());
        BrowserRef::new(path, selection)
            .with_folder_place(place)
            .with_folder_writable(writable)
            .with_live(self.me.clone())
    }

    /// The browser as hooks are handed it from the folder at `depth` (0 = the root) of the open
    /// path: that folder's path, place and writability, and the selection, read as listed there.
    /// The folder tree's menu is handed this for the folder listing the clicked row's folder,
    /// with that folder as the temporary selection. `None` past the open path.
    pub fn snapshot_at(&self, depth: usize) -> Option<BrowserRef> {
        let folder = self.path.get(depth)?.borrow();
        let path: Rc<[String]> = self
            .path_names()
            .into_iter()
            .take(depth + 1)
            .collect::<Vec<_>>()
            .into();
        let selection: Vec<Entry> = self
            .selected_entries()
            .iter()
            .map(|entry| entry.to_entry(Rc::clone(&path)))
            .collect();
        let snapshot = BrowserRef::new(path, selection)
            .with_folder_place(folder.place())
            .with_folder_writable(folder.as_writable().is_some())
            .with_live(self.me.clone());
        Some(snapshot)
    }

    /// Hands the queued activations to the config's actions, with `state` not borrowed while
    /// they run. Every public way to activate a row ends here, so none waits.
    pub fn run_hooks(state: &Rc<RefCell<Self>>) {
        let (pending, actions) = {
            let mut state = state.borrow_mut();
            let pending = std::mem::take(&mut state.pending_activations);
            (pending, Rc::clone(&state.config.actions))
        };
        for (browser, entry, how) in pending {
            actions.activate(&browser, &entry, how);
        }
    }
}
