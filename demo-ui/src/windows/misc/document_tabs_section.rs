//! Document tabs section of the Misc Demos window: agg-gui's stock
//! `DocumentTabs` strip over a small in-memory list of documents.
//!
//! egui has no closable, reorderable tab strip, so this is an original demo
//! (an intentional addition to the egui port). It shows every state a tab can
//! be in (active, unsaved, preview, missing on disk) and applies what the
//! strip reports to the list, the way an editor applies it to its documents:
//! click to activate, × or middle click to close, double click to keep a
//! preview tab, drag (or Ctrl+Shift+PageUp / PageDown) to reorder, + for a new
//! tab, and a right-click menu with Close and Close Others.
//!
//! Consumed by `misc_demos.rs`, which mounts this section inside its outer
//! collapsing list.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::{DocumentTab, DocumentTabs, DocumentTabsEvent, Font, MenuEntry, MenuItem, Widget};

/// The demo's documents and the next id to hand out.
struct Docs {
    tabs: RefCell<Vec<DocumentTab>>,
    next_id: Cell<u64>,
}

impl Docs {
    fn seeded() -> Docs {
        let tab = |id: u64, title: &str| {
            DocumentTab::new(id, title).with_tooltip(format!("/projects/demo/{title}"))
        };
        Docs {
            tabs: RefCell::new(vec![
                tab(1, "main.rs").active(true),
                tab(2, "lib.rs").dirty(true),
                tab(3, "README.md").preview(true),
                tab(4, "old_notes.txt").missing(true),
                tab(5, "a_rather_long_file_name_that_gets_elided.rs"),
            ]),
            next_id: Cell::new(6),
        }
    }

    fn activate(tabs: &mut [DocumentTab], index: usize) {
        for (i, t) in tabs.iter_mut().enumerate() {
            t.active = i == index;
        }
    }

    fn close(tabs: &mut Vec<DocumentTab>, index: usize) {
        if index >= tabs.len() {
            return;
        }
        let was_active = tabs.remove(index).active;
        if was_active && !tabs.is_empty() {
            let next = index.min(tabs.len() - 1);
            Docs::activate(tabs, next);
        }
    }

    fn apply(&self, event: DocumentTabsEvent) {
        let mut tabs = self.tabs.borrow_mut();
        match event {
            DocumentTabsEvent::Activate { index, .. } => Docs::activate(&mut tabs, index),
            DocumentTabsEvent::Close { index, .. } => Docs::close(&mut tabs, index),
            DocumentTabsEvent::Pin { index, .. } => {
                if let Some(t) = tabs.get_mut(index) {
                    t.preview = false;
                }
            }
            DocumentTabsEvent::Reorder { from, to, .. } => {
                if from < tabs.len() && to < tabs.len() {
                    let t = tabs.remove(from);
                    tabs.insert(to, t);
                }
            }
            DocumentTabsEvent::New => {
                let id = self.next_id.get();
                self.next_id.set(id + 1);
                tabs.push(DocumentTab::new(id, format!("Untitled-{}", id - 5)));
                let last = tabs.len() - 1;
                Docs::activate(&mut tabs, last);
            }
            DocumentTabsEvent::MenuAction { index, action, .. } => match action.as_str() {
                "close" => Docs::close(&mut tabs, index),
                "close-others" if index < tabs.len() => {
                    let keep = tabs.remove(index);
                    *tabs = vec![keep];
                    Docs::activate(&mut tabs, 0);
                }
                _ => {}
            },
        }
    }
}

/// The section's content: the strip over the demo documents.
pub fn document_tabs_section(font: &Arc<Font>) -> Box<dyn Widget> {
    let docs = Rc::new(Docs::seeded());
    let (read, write) = (Rc::clone(&docs), Rc::clone(&docs));
    Box::new(
        DocumentTabs::new(
            Arc::clone(font),
            move || read.tabs.borrow().clone(),
            move |event| write.apply(event),
        )
        .with_context_menu(|_, _| -> Vec<MenuEntry> {
            vec![
                MenuItem::action("Close", "close").into(),
                MenuItem::action("Close Others", "close-others").into(),
            ]
        })
        .with_name("demo-document-tabs"),
    )
}
