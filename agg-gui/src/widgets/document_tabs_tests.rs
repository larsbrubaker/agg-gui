//! Tests for [`DocumentTabs`](super::DocumentTabs) through `App`'s entry
//! points: layout and elision, hit-testing, activate / close / middle click
//! / double-click pin / +, the wheel, the active tab scrolled into view, the
//! dirty dot that turns into × on hover, tooltips, the keyboard move and the
//! context menu. Dragging is in `document_tabs_drag_tests.rs`, which shares
//! the rig below.
//!
//! The strip is the only child of a top-anchored column, so its local x is
//! the screen x and its vertical middle is screen y 16. Single-letter titles
//! make every tab [`MIN_TAB_WIDTH`] (90 px) wide: tab `i` spans x
//! `90 i .. 90 i + 90`, its × is centred at `90 i + 75`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::event::MouseButton;
use crate::icon_font::XMARK;
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::measure_text_metrics;
use crate::widget::App;
use crate::widgets::menu::MenuItem;
use crate::widgets::FlexColumn;

const FONT_BYTES: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");
pub(super) const MID_Y: f64 = 16.0;
pub(super) const TAB_W: f64 = MIN_TAB_WIDTH;
const FRAME: Duration = Duration::from_millis(16);
const DOT: char = '\u{F111}';

/// The app's side: the tabs, and every event the strip sent. The handler
/// applies activations, closes and reorders, as an app would.
#[derive(Default)]
pub(super) struct Model {
    pub(super) tabs: RefCell<Vec<DocumentTab>>,
    pub(super) events: RefCell<Vec<DocumentTabsEvent>>,
}

impl Model {
    fn apply(&self, event: &DocumentTabsEvent) {
        let mut tabs = self.tabs.borrow_mut();
        match *event {
            DocumentTabsEvent::Activate { index: i, .. } => {
                for (j, t) in tabs.iter_mut().enumerate() {
                    t.active = i == j;
                }
            }
            DocumentTabsEvent::Close { index: i, .. } if i < tabs.len() => {
                tabs.remove(i);
            }
            DocumentTabsEvent::Reorder { from, to, .. } if from < tabs.len() && to < tabs.len() => {
                let tab = tabs.remove(from);
                tabs.insert(to, tab);
            }
            _ => {}
        }
    }

    /// Make tab `index` the active one, as the app would on its own.
    pub(super) fn activate(&self, index: usize) {
        for (j, t) in self.tabs.borrow_mut().iter_mut().enumerate() {
            t.active = index == j;
        }
    }

    /// Remove the tab with `id`, as the app would on its own (no event).
    pub(super) fn remove(&self, id: u64) {
        self.tabs.borrow_mut().retain(|t| t.id != id);
    }

    /// The titles in the model's order.
    pub(super) fn order(&self) -> Vec<String> {
        self.tabs.borrow().iter().map(|t| t.title.clone()).collect()
    }

    pub(super) fn reorders(&self) -> Vec<(usize, usize)> {
        self.events
            .borrow()
            .iter()
            .filter_map(|e| match *e {
                DocumentTabsEvent::Reorder { from, to, .. } => Some((from, to)),
                _ => None,
            })
            .collect()
    }
}

pub(super) struct Rig {
    pub(super) app: App,
    pub(super) model: Rc<Model>,
    pub(super) view: Size,
    _clock: crate::clock::ClockGuard,
}

pub(super) fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// A strip `width` wide over tabs titled `names` (the first active).
pub(super) fn rig_with(
    names: &[&str],
    width: f64,
    tweak: impl FnOnce(DocumentTabs) -> DocumentTabs,
) -> Rig {
    crate::set_device_scale(1.0);
    crate::ux_scale::set_ux_scale(1.0);
    crate::touch_state::clear_last_touch_event_for_testing();
    let clock = crate::clock::scoped_virtual(None);
    let model = Rc::new(Model::default());
    *model.tabs.borrow_mut() = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            DocumentTab::new(i as u64 + 1, *n)
                .with_tooltip(format!("/docs/{n}"))
                .active(i == 0)
        })
        .collect();
    let (reader, writer) = (Rc::clone(&model), Rc::clone(&model));
    let strip = DocumentTabs::new(
        font(),
        move || reader.tabs.borrow().clone(),
        move |e| {
            writer.apply(&e);
            writer.events.borrow_mut().push(e);
        },
    );
    let mut column = FlexColumn::new();
    column.push(Box::new(tweak(strip)), 0.0);
    let view = Size::new(width, 100.0);
    let mut app = App::new(Box::new(column));
    app.layout(view);
    Rig {
        app,
        model,
        view,
        _clock: clock,
    }
}

pub(super) fn rig(names: &[&str]) -> Rig {
    rig_with(names, 600.0, |s| s)
}

pub(super) fn strip(app: &mut App) -> &mut DocumentTabs {
    app.root_mut().children_mut()[0]
        .as_any_mut()
        .and_then(|a| a.downcast_mut::<DocumentTabs>())
        .expect("the strip")
}

/// One frame: the clock moves on, then layout and paint.
pub(super) fn frame(r: &mut Rig) -> PaintRecorder {
    crate::clock::advance(FRAME);
    r.app.layout(r.view);
    let mut rec = PaintRecorder::new();
    r.app.paint(&mut rec);
    rec
}

pub(super) fn click(r: &mut Rig, x: f64, button: MouseButton) {
    r.app.on_mouse_move(x, MID_Y);
    r.app.on_mouse_down(x, MID_Y, button, Modifiers::default());
    r.app.on_mouse_up(x, MID_Y, button, Modifiers::default());
}

fn events(r: &Rig) -> Vec<DocumentTabsEvent> {
    r.model.events.borrow().clone()
}

#[test]
fn short_titles_get_the_minimum_width_and_sit_side_by_side() {
    let mut r = rig(&["A", "B", "C"]);
    let s = strip(&mut r.app);
    for i in 0..3 {
        let rect = s.tab_rect(i).expect("laid out");
        assert_eq!((rect.x, rect.width), (TAB_W * i as f64, TAB_W), "tab {i}");
    }
    assert_eq!(s.plus_rect().x, 3.0 * TAB_W, "+ follows the last tab");
    assert_eq!(s.titles(), ["A", "B", "C"]);
    assert_eq!(s.bounds().height, DEFAULT_TAB_STRIP_HEIGHT);
}

#[test]
fn a_long_title_is_elided_to_the_widest_tab() {
    let long = "a_very_long_file_name_that_cannot_possibly_fit_in_one_tab.rs";
    let mut r = rig(&[long, "B"]);
    let s = strip(&mut r.app);
    assert_eq!(s.tab_rect(0).map(|t| t.width), Some(MAX_TAB_WIDTH));
    let shown = &s.titles()[0];
    assert!(shown.ends_with('…'), "{shown}");
    assert!(long.starts_with(shown.trim_end_matches('…')), "{shown}");
    let room = MAX_TAB_WIDTH - PAD_X - GAP_BEFORE_CLOSE * 2.0 - CLOSE;
    assert!(measure_text_metrics(&font(), shown, DEFAULT_FONT_SIZE).width <= room);
    assert_eq!(s.tab_rect(1).map(|t| t.x), Some(MAX_TAB_WIDTH));
}

#[test]
fn hit_testing_finds_the_tab_and_its_close_button() {
    let mut r = rig(&["A", "B", "C"]);
    let s = strip(&mut r.app);
    assert_eq!(s.hit(Point::new(100.0, MID_Y)), Some((1, false)));
    assert_eq!(s.hit(Point::new(TAB_W + 75.0, MID_Y)), Some((1, true)));
    assert_eq!(
        s.hit(Point::new(3.0 * TAB_W + 10.0, MID_Y)),
        None,
        "the + is no tab"
    );
}

#[test]
fn a_click_activates_the_tab() {
    let mut r = rig(&["A", "B", "C"]);
    click(&mut r, 2.0 * TAB_W + 20.0, MouseButton::Left);
    assert_eq!(
        events(&r),
        vec![DocumentTabsEvent::Activate { index: 2, id: 3 }]
    );
}

#[test]
fn the_close_button_and_a_middle_click_close() {
    let mut r = rig(&["A", "B", "C"]);
    click(&mut r, TAB_W + 75.0, MouseButton::Left);
    assert_eq!(
        events(&r),
        vec![DocumentTabsEvent::Close { index: 1, id: 2 }]
    );
    frame(&mut r);
    assert_eq!(r.model.order(), ["A", "C"]);
    click(&mut r, TAB_W + 20.0, MouseButton::Middle);
    assert_eq!(events(&r)[1], DocumentTabsEvent::Close { index: 1, id: 3 });
    frame(&mut r);
    assert_eq!(r.model.order(), ["A"]);
}

#[test]
fn a_double_click_pins_the_tab() {
    let mut r = rig(&["A", "B"]);
    let x = TAB_W + 20.0;
    click(&mut r, x, MouseButton::Left);
    r.app
        .on_mouse_down_clicks(x, MID_Y, MouseButton::Left, Modifiers::default(), 2);
    r.app
        .on_mouse_up(x, MID_Y, MouseButton::Left, Modifiers::default());
    assert_eq!(
        events(&r),
        vec![
            DocumentTabsEvent::Activate { index: 1, id: 2 },
            DocumentTabsEvent::Pin { index: 1, id: 2 }
        ]
    );
}

#[test]
fn the_plus_button_asks_for_a_new_tab() {
    let mut r = rig(&["A", "B"]);
    click(&mut r, 2.0 * TAB_W + 16.0, MouseButton::Left);
    assert_eq!(events(&r), vec![DocumentTabsEvent::New]);
    let mut r = rig_with(&["A"], 600.0, |s| s.with_new_button(false));
    click(&mut r, TAB_W + 16.0, MouseButton::Left);
    assert!(events(&r).is_empty(), "no + without the new button");
}

#[test]
fn the_wheel_scrolls_an_overflowing_strip_sideways() {
    let mut r = rig_with(&["A", "B", "C", "D", "E", "F", "G", "H"], 300.0, |s| s);
    r.app.on_mouse_move(100.0, MID_Y);
    r.app.on_mouse_wheel(100.0, MID_Y, -1.0);
    assert_eq!(strip(&mut r.app).scroll_x(), WHEEL_STEP);
    r.app.on_mouse_wheel(100.0, MID_Y, 100.0);
    assert_eq!(strip(&mut r.app).scroll_x(), 0.0, "clamped at the start");
    // The tabs moved with the scroll.
    r.app.on_mouse_wheel(100.0, MID_Y, -1.0);
    assert_eq!(
        strip(&mut r.app).tab_rect(1).map(|t| t.x),
        Some(TAB_W - WHEEL_STEP)
    );
    // A strip whose tabs fit leaves the wheel to its parents.
    let mut r = rig(&["A", "B"]);
    r.app.on_mouse_wheel(100.0, MID_Y, -1.0);
    assert_eq!(strip(&mut r.app).scroll_x(), 0.0);
}

#[test]
fn the_active_tab_scrolls_into_view() {
    let mut r = rig_with(&["A", "B", "C", "D", "E", "F", "G", "H"], 300.0, |s| s);
    r.model.activate(7);
    frame(&mut r);
    assert_eq!(strip(&mut r.app).scroll_x(), 8.0 * TAB_W - 300.0);
    r.model.activate(0);
    frame(&mut r);
    assert_eq!(strip(&mut r.app).scroll_x(), 0.0);
}

#[test]
fn a_dirty_tab_shows_a_dot_that_turns_into_a_cross_on_hover() {
    let mut r = rig(&["A", "B"]);
    r.model.tabs.borrow_mut()[1].dirty = true;
    let texts = |rec: &PaintRecorder| -> Vec<String> {
        rec.texts.iter().map(|(t, _, _)| t.clone()).collect()
    };
    let shown = texts(&frame(&mut r));
    assert!(shown.contains(&DOT.to_string()), "{shown:?}");
    // The active tab A shows its ×; B shows the dot instead.
    assert_eq!(shown.iter().filter(|t| **t == XMARK.to_string()).count(), 1);
    r.app.on_mouse_move(TAB_W + 20.0, MID_Y);
    let shown = texts(&frame(&mut r));
    assert!(!shown.contains(&DOT.to_string()), "{shown:?}");
    assert_eq!(shown.iter().filter(|t| **t == XMARK.to_string()).count(), 2);
}

#[test]
fn hovering_shows_the_tooltip() {
    let mut r = rig(&["A", "B"]);
    r.app.on_mouse_move(TAB_W + 20.0, MID_Y);
    assert_eq!(strip(&mut r.app).tooltip_text(), Some("/docs/B"));
    r.app.on_mouse_move(2.0 * TAB_W + 10.0, MID_Y);
    assert_eq!(strip(&mut r.app).tooltip_text(), Some("New tab"));
}

#[test]
fn ctrl_shift_page_keys_move_the_active_tab() {
    let mut r = rig(&["A", "B", "C"]);
    let chord = Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::default()
    };
    r.app.on_key_down(Key::PageDown, chord);
    frame(&mut r);
    assert_eq!(r.model.order(), ["B", "A", "C"]);
    r.app.on_key_down(Key::PageDown, chord);
    frame(&mut r);
    r.app.on_key_down(Key::PageDown, chord);
    frame(&mut r);
    assert_eq!(r.model.order(), ["B", "C", "A"], "stops at the end");
    r.app.on_key_down(Key::PageUp, chord);
    frame(&mut r);
    assert_eq!(r.model.reorders(), vec![(0, 1), (1, 2), (2, 1)]);
    // Without Shift it is not the move chord.
    r.app.on_key_down(
        Key::PageUp,
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(r.model.reorders().len(), 3);
}

#[test]
fn a_right_click_opens_the_apps_menu_and_reports_its_action() {
    let mut r = rig_with(&["A", "B", "C"], 600.0, |s| {
        s.with_context_menu(|_, _| {
            vec![
                MenuItem::action("Close", "close").into(),
                MenuItem::action("Close Others", "close-others").into(),
            ]
        })
    });
    click(&mut r, TAB_W + 20.0, MouseButton::Right);
    frame(&mut r);
    assert!(strip(&mut r.app).has_active_modal(), "the menu is open");
    r.app.on_key_down(Key::ArrowDown, Modifiers::default());
    r.app.on_key_down(Key::ArrowDown, Modifiers::default());
    r.app.on_key_down(Key::Enter, Modifiers::default());
    assert!(!strip(&mut r.app).has_active_modal(), "the menu closed");
    assert_eq!(
        events(&r),
        vec![DocumentTabsEvent::MenuAction {
            index: 1,
            id: 2,
            action: "close-others".to_owned()
        }]
    );
}

#[test]
fn without_a_menu_a_right_click_does_nothing() {
    let mut r = rig(&["A", "B"]);
    click(&mut r, TAB_W + 20.0, MouseButton::Right);
    assert!(!strip(&mut r.app).has_active_modal());
    assert!(events(&r).is_empty());
}

#[test]
fn after_a_close_the_hover_and_tooltip_follow_the_tab_now_under_the_pointer() {
    let mut r = rig(&["A", "B", "C"]);
    // B's ×: hovered, with B's tooltip.
    r.app.on_mouse_move(TAB_W + 75.0, MID_Y);
    assert_eq!(strip(&mut r.app).tooltip_text(), Some("/docs/B"));
    click(&mut r, TAB_W + 75.0, MouseButton::Left);
    // Layout alone (no paint) brings the hover up to date.
    r.app.layout(r.view);
    assert_eq!(r.model.order(), ["A", "C"]);
    let s = strip(&mut r.app);
    assert_eq!(s.hover, Some(1), "C slid under the pointer");
    assert!(s.hover_close);
    assert_eq!(s.tooltip_text(), Some("/docs/C"), "not B's stale tooltip");
    assert_eq!(s.tooltip_key(), Some(4), "keyed by C's id");
}

#[test]
fn closing_the_last_tab_under_the_pointer_leaves_no_hover() {
    let mut r = rig(&["A", "B", "C"]);
    click(&mut r, 2.0 * TAB_W + 75.0, MouseButton::Left);
    frame(&mut r);
    assert_eq!(r.model.order(), ["A", "B"]);
    let s = strip(&mut r.app);
    // x 255 is past the + button (180..212) now.
    assert_eq!((s.hover, s.hover_plus), (None, false));
    assert_eq!(s.tooltip_text(), None);
    assert_eq!(s.tooltip_key(), None);
}

#[test]
fn the_tooltip_follows_a_change_to_the_hovered_tab() {
    let mut r = rig(&["A", "B"]);
    r.app.on_mouse_move(TAB_W + 20.0, MID_Y);
    frame(&mut r);
    r.model.tabs.borrow_mut()[1].tooltip = "/docs/B (deleted on disk)".to_owned();
    r.model.tabs.borrow_mut()[1].missing = true;
    frame(&mut r);
    assert_eq!(
        strip(&mut r.app).tooltip_text(),
        Some("/docs/B (deleted on disk)")
    );
}

#[test]
fn a_keyboard_move_scrolls_the_active_tab_into_view() {
    let mut r = rig_with(&["A", "B", "C", "D", "E", "F", "G", "H"], 300.0, |s| s);
    let chord = Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::default()
    };
    for _ in 0..3 {
        r.app.on_key_down(Key::PageDown, chord);
        frame(&mut r);
    }
    assert_eq!(r.model.order()[3], "A");
    assert_eq!(strip(&mut r.app).scroll_x(), 4.0 * TAB_W - 300.0);
}

fn with_menu(s: DocumentTabs) -> DocumentTabs {
    s.with_context_menu(|_, _| vec![MenuItem::action("Close", "close").into()])
}

#[test]
fn the_menu_closes_when_its_tab_goes_away() {
    let mut r = rig_with(&["A", "B", "C"], 600.0, with_menu);
    click(&mut r, TAB_W + 20.0, MouseButton::Right);
    frame(&mut r);
    assert!(strip(&mut r.app).has_active_modal());
    r.model.remove(2);
    frame(&mut r);
    assert!(!strip(&mut r.app).has_active_modal(), "B's menu closed");
    assert!(events(&r).is_empty());
}

#[test]
fn a_menu_action_for_a_tab_closed_meanwhile_is_dropped() {
    let mut r = rig_with(&["A", "B", "C"], 600.0, with_menu);
    click(&mut r, TAB_W + 20.0, MouseButton::Right);
    frame(&mut r);
    // B goes away with no layout before the choice.
    r.model.remove(2);
    r.app.on_key_down(Key::ArrowDown, Modifiers::default());
    r.app.on_key_down(Key::Enter, Modifiers::default());
    assert!(events(&r).is_empty(), "{:?}", events(&r));
    assert_eq!(r.model.order(), ["A", "C"], "no other tab was closed");
}

#[test]
fn an_event_for_a_tab_that_moved_meanwhile_is_dropped() {
    let mut r = rig(&["A", "B", "C"]);
    // A goes away with no layout: index 1 is C now, not the B the user clicked.
    r.model.remove(1);
    click(&mut r, TAB_W + 75.0, MouseButton::Left);
    assert!(events(&r).is_empty(), "{:?}", events(&r));
    assert_eq!(r.model.order(), ["B", "C"]);
}

#[test]
fn a_preview_title_is_elided_to_fit_with_its_slant() {
    let long = "a_very_long_file_name_that_cannot_possibly_fit_in_one_tab.rs";
    let italic = font().variant_with_faux_style(true, false);
    let room = MAX_TAB_WIDTH - PAD_X - GAP_BEFORE_CLOSE * 2.0 - CLOSE;
    // Over a range of sizes, so some leave less slack after the "…" than
    // the slant needs.
    for step in 0..24 {
        let size = 10.0 + step as f64 * 0.25;
        let mut r = rig_with(&[long], 600.0, |s| s.with_font_size(size));
        r.model.tabs.borrow_mut()[0].preview = true;
        frame(&mut r);
        let shown = strip(&mut r.app).titles()[0].clone();
        let slant = crate::text::FAUX_ITALIC_SHEAR * size;
        let drawn = measure_text_metrics(&italic, &shown, size).width + slant;
        assert!(drawn <= room, "size {size}: {shown}: {drawn} > {room}");
    }
}

#[test]
fn tabs_scrolled_out_of_sight_are_not_painted() {
    let mut r = rig_with(&["A", "B", "C", "D", "E", "F", "G", "H"], 300.0, |s| s);
    let drawn: Vec<String> = frame(&mut r).texts.into_iter().map(|t| t.0).collect();
    // D spans 270..360: partly in view.
    for seen in ["A", "B", "C", "D"] {
        assert!(drawn.iter().any(|t| t == seen), "{seen} painted: {drawn:?}");
    }
    for hidden in ["E", "F", "G", "H"] {
        assert!(
            !drawn.iter().any(|t| t == hidden),
            "{hidden} skipped: {drawn:?}"
        );
    }
}

/// Per-frame cost of the strip with 30 tabs while one is dragged, rendered
/// into a real framebuffer. A measurement, not a check: run it in release
/// with `cargo test -p agg-gui --release --lib frame_cost -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn frame_cost_with_thirty_tabs_while_dragging() {
    let titles: Vec<String> = (0..30)
        .map(|i| match i % 3 {
            0 => format!("mod_{i}.rs"),
            1 => format!("a_much_longer_source_file_name_number_{i}_that_elides.rs"),
            _ => format!("Cargo.toml — crate-{i}"),
        })
        .collect();
    let names: Vec<&str> = titles.iter().map(String::as_str).collect();
    let width = 1600.0;
    let mut r = rig_with(&names, width, |s| s);
    let y = MID_Y;
    r.app.on_mouse_move(300.0, y);
    r.app
        .on_mouse_down(300.0, y, MouseButton::Left, Modifiers::default());
    r.app.on_mouse_move(320.0, y);
    assert!(strip(&mut r.app).is_dragging());
    let mut fb = crate::framebuffer::Framebuffer::new(width as u32, 32);
    let frames = 300;
    let (mut layout_t, mut paint_t) = (Duration::ZERO, Duration::ZERO);
    for i in 0..frames {
        crate::clock::advance(FRAME);
        // The pointer wanders over the middle of the strip, so tabs keep sliding.
        let x = 600.0 + 400.0 * ((i as f64) * 0.05).sin();
        r.app.on_mouse_move(x, y);
        let s = strip(&mut r.app);
        let t0 = std::time::Instant::now();
        s.layout(Size::new(width, 100.0));
        let t1 = std::time::Instant::now();
        {
            let mut ctx = crate::GfxCtx::new(&mut fb);
            s.paint(&mut ctx);
        }
        let t2 = std::time::Instant::now();
        layout_t += t1 - t0;
        paint_t += t2 - t1;
    }
    let per = |d: Duration| d.as_secs_f64() * 1e3 / frames as f64;
    println!(
        "DocumentTabs, 30 tabs, dragging: layout {:.3} ms, paint {:.3} ms, total {:.3} ms per frame",
        per(layout_t),
        per(paint_t),
        per(layout_t + paint_t)
    );
}
