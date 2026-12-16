//! Headless SVG Editor session. Feed one command per line on stdin and
//! read the current path or a screenshot at any point. Coordinates are
//! local Y-up pixels in the 760 x 520 demo. See docs/later/svg-editor-session.md.

use agg_gui::{clipboard, MouseButton};
use agg_gui_automation::{AutomationRunner, FrameKind, HeadlessDriver, UiDriver};
use std::{
    io::{self, BufRead},
    sync::Arc,
};

fn session() -> AutomationRunner {
    agg_gui::set_device_scale(1.);
    let root = demo_ui::svg_editor_demo(Arc::new(agg_gui::fonts::standard_ui_font()));
    let mut driver = HeadlessDriver::new(root, 760, 520);
    driver.pump(FrameKind::Forced);
    let mut ui = AutomationRunner::attach(driver, Default::default());
    ui.config.mouse_move_steps = 3;
    ui
}

fn property(ui: &AutomationRunner, key: &str) -> String {
    ui.driver()
        .root()
        .properties()
        .into_iter()
        .find(|(k, _)| *k == key)
        .expect("editor property")
        .1
}

fn command(ui: &mut AutomationRunner, line: &str) -> Result<(), String> {
    let line = line.trim();
    let (verb, args) = line.split_once(' ').unwrap_or((line, ""));
    match verb {
        "" | "#" => return Ok(()),
        "ctrl-click" | "shift-click" | "shift-drag" | "alt-click" | "alt-drag" => {
            use agg_gui_automation::ModifierKeys;
            let (key, action) = verb.split_once('-').unwrap();
            let modifier = match key {
                "ctrl" => ModifierKeys::CONTROL,
                "alt" => ModifierKeys::ALT,
                _ => ModifierKeys::SHIFT,
            };
            ui.press_modifier_keys(modifier);
            let result = command(ui, &format!("{action} {args}"));
            ui.release_modifier_keys(modifier);
            result?;
        }
        "selection" => println!("{}", property(ui, "selected_points")),
        "button" => {
            if !ui
                .driver()
                .root()
                .children()
                .iter()
                .any(|b| b.id() == Some(args))
            {
                return Err(format!("Unknown toolbar button {args}"));
            }
            ui.click_by_name(args);
        }
        "click" | "drag" => {
            let coords = args
                .split_whitespace()
                .map(str::parse::<i32>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            match (verb, coords.as_slice()) {
                ("click", [x, y]) => {
                    ui.set_mouse_cursor_position_in_window(*x, *y);
                    ui.mouse_down_at_pointer(MouseButton::Left)
                        .drop(MouseButton::Left);
                }
                ("drag", [x, y, a, b]) => {
                    ui.set_mouse_cursor_position_in_window(*x, *y);
                    ui.drag_to_position(*a, *b).drop(MouseButton::Left);
                }
                _ => return Err("Expected click x y or drag x y x y".to_owned()),
            }
        }
        "key" => {
            ui.type_text(args);
        }
        "paste" => {
            clipboard::set_text(args);
            ui.click_by_name("Paste SVG");
        }
        "path" => println!("{}", property(ui, "path")),
        "svg" => {
            ui.click_by_name("Copy SVG");
            println!("{}", clipboard::get_text().unwrap_or_default());
        }
        "png" => {
            let frame = ui.get_current_screen();
            std::fs::write(
                args,
                demo_ui::encode_png_rgba(&frame.pixels_flipped(), frame.width(), frame.height()),
            )
            .map_err(|e| e.to_string())?;
        }
        _ => return Err(format!("Unknown command {verb}")),
    }
    ui.driver_mut().pump(FrameKind::Forced);
    Ok(())
}

fn main() -> Result<(), String> {
    let _clipboard = clipboard::simulate();
    let mut ui = session();
    for line in io::stdin().lock().lines() {
        command(&mut ui, &line.map_err(|e| e.to_string())?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::svg_editor::Path;

    fn pixel(ui: &AutomationRunner, x: usize, y: usize) -> [u8; 4] {
        let i = (760 * y + x) * 4;
        ui.driver().current_screen().pixels()[i..i + 4]
            .try_into()
            .unwrap()
    }

    #[test]
    fn rubber_band_moves_two_corners_then_undo_restores_both() {
        let mut ui = session();
        for step in [
            "button Clear",
            "button Rectangle",
            "drag 210 140 550 340",
            "drag 600 380 180 305",
        ] {
            command(&mut ui, step).unwrap();
        }
        assert_eq!(property(&ui, "selected_points"), "2");
        let before = property(&ui, "path");
        command(&mut ui, "drag 210 340 240 320").unwrap();
        let old = Path::parse(&before).unwrap();
        let new = Path::parse(&property(&ui, "path")).unwrap();
        let (a, b) = (&old.contours[0], &new.contours[0]);
        assert_eq!(a.start, b.start);
        assert_eq!(a.anchor(1), b.anchor(1));
        for i in [2, 3] {
            assert!(b.anchor(i).x > a.anchor(i).x && b.anchor(i).y < a.anchor(i).y);
        }
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path"), before);
    }

    /// Two rectangles drawn apart: a click selects one, Shift the other too, any edge drags both,
    /// and Alt takes points back out, all with the keys and buttons the window sends.
    #[test]
    fn a_whole_selection_drags_from_an_edge_and_alt_takes_points_out() {
        let mut ui = session();
        for step in [
            "button Clear",
            "button Rectangle",
            "drag 120 120 300 310",
            "button Rectangle",
            "drag 430 130 610 350",
        ] {
            command(&mut ui, step).unwrap();
        }
        let before = property(&ui, "path");
        command(&mut ui, "key ^a").unwrap();
        command(&mut ui, "alt-drag 60 60 340 400").unwrap();
        assert_eq!(property(&ui, "selected_points"), "4");
        command(&mut ui, "alt-click 500 250").unwrap();
        assert_eq!(property(&ui, "selected_points"), "4");
        assert_eq!(property(&ui, "path"), before);

        command(&mut ui, "click 200 200").unwrap();
        assert_eq!(property(&ui, "selected_points"), "4");
        command(&mut ui, "shift-click 500 350").unwrap();
        assert_eq!(property(&ui, "selected_points"), "8");
        command(&mut ui, "drag 300 200 320 230").unwrap();
        let [old, new] = [&before, &property(&ui, "path")].map(|d| Path::parse(d).unwrap());
        let step = new.contours[0].start.x - old.contours[0].start.x;
        assert!(step > 0.);
        for (a, b) in old.contours.iter().zip(&new.contours) {
            for i in 0..4 {
                let (a, b) = (a.anchor(i), b.anchor(i));
                assert!((b.x - a.x - step).abs() < 1e-9);
                assert!((b.y - a.y - 1.5 * step).abs() < 1e-9);
            }
        }
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path"), before);
    }

    #[test]
    fn toggle_add_convert_and_delete_across_contours() {
        let mut ui = session();
        for step in [
            "button Clear",
            "button Rectangle",
            "drag 120 120 300 310",
            "button Rectangle",
            "drag 430 130 610 350",
            "click 120 120",
            "ctrl-click 300 120",
            "shift-drag 400 305 640 390",
        ] {
            command(&mut ui, step).unwrap();
        }
        assert_eq!(property(&ui, "selected_points"), "4");
        command(&mut ui, "ctrl-click 300 120").unwrap();
        assert_eq!(property(&ui, "selected_points"), "3");
        command(&mut ui, "button Matched").unwrap();
        assert_eq!(property(&ui, "point_mode"), "Matched");
        let curved = property(&ui, "path");
        assert_eq!(curved.matches('C').count(), 5);
        command(&mut ui, "button Sharp").unwrap();
        assert!(!property(&ui, "path").contains('C'));
        command(&mut ui, "key ^a").unwrap();
        assert_eq!(property(&ui, "selected_points"), "8");
        command(&mut ui, "key {DELETE}").unwrap();
        assert!(property(&ui, "path").is_empty());
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path").matches('M').count(), 2);
    }

    #[test]
    fn ellipse_seam_counts_once_and_mirrored_drag_stays_paired() {
        let mut ui = session();
        for step in [
            "button Clear",
            "button Ellipse",
            "drag 210 140 550 340",
            "button Mirror Left/Right",
            "drag 180 100 590 380",
        ] {
            command(&mut ui, step).unwrap();
        }
        assert_eq!(property(&ui, "selected_points"), "4");
        command(&mut ui, "drag 210 240 230 260").unwrap();
        let data = property(&ui, "path");
        let c = &Path::parse(&data).unwrap().contours[0];
        assert!((c.anchor(0).x + c.anchor(2).x - 100.).abs() < 1e-6);
        assert_eq!(c.start, c.anchor(4));
        command(&mut ui, "key {ESC}").unwrap();
        assert_eq!(property(&ui, "selected_points"), "0");
    }

    #[test]
    fn mirror_controls_survive_real_drags_and_toggles() {
        let mut ui = session();
        for step in include_str!("mirror.txt").lines() {
            command(&mut ui, step).unwrap();
        }
        let data = property(&ui, "path");
        assert_eq!(property(&ui, "point_mode"), "Matched");
        assert_eq!(data.matches('M').count(), 1, "{data}");
        assert_eq!(data.matches('C').count(), 4, "{data}");
        let c = &Path::parse(&data).unwrap().contours[0];
        let center = c.start.x + c.anchor(1).x;
        let height = c.start.y + c.anchor(3).y;
        assert!((center - 100.).abs() < 1e-5, "{data}");
        assert!((c.anchor(2).x + c.anchor(3).x - center).abs() < 1e-5);
        assert!((c.anchor(1).y + c.anchor(2).y - height).abs() < 1e-5);
        for step in [
            "button Mirror Left/Right",
            "button Mirror Left/Right",
            "button Mirror Top/Bottom",
            "button Mirror Top/Bottom",
        ] {
            command(&mut ui, step).unwrap();
            assert_eq!(property(&ui, "path"), data);
        }
        for mode in ["Aligned", "Free", "Sharp"] {
            command(&mut ui, &format!("button {mode}")).unwrap();
            assert_eq!(property(&ui, "point_mode"), mode);
        }
        assert!(!property(&ui, "path").contains('C'));
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path"), data);
    }

    #[test]
    fn numeric_drag_updates_mirror_as_one_undo_step() {
        let mut ui = session();
        for step in include_str!("mirror.txt").lines() {
            command(&mut ui, step).unwrap();
        }
        let before = property(&ui, "path");
        command(&mut ui, "drag 590 15 610 15").unwrap();
        let c = &Path::parse(&property(&ui, "path")).unwrap().contours[0];
        assert!((c.start.x - Path::parse(&before).unwrap().contours[0].start.x - 2.).abs() < 1e-6);
        assert!((c.start.x + c.anchor(1).x - 100.).abs() < 1e-6);
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path"), before);
    }

    #[test]
    fn point_modes_constrain_the_opposite_handle() {
        use agg_gui::svg_editor::Segment::Cubic;
        let mut ui = session();
        for step in [
            "button Clear",
            "button Pen",
            "click 155 140",
            "drag 390 320 470 320",
            "click 585 140",
            "key {ENTER}",
            "click 390 320",
            "button Matched",
            "drag 470 320 470 360",
        ] {
            command(&mut ui, step).unwrap();
        }
        let handles = |ui: &AutomationRunner| {
            let c = &Path::parse(&property(ui, "path")).unwrap().contours[0];
            let [Cubic(_, left, o), Cubic(right, _, _)] = c.segments[..] else {
                panic!("expected two curves")
            };
            (left, o, right)
        };
        let (left, o, right) = handles(&ui);
        assert!((left.x + right.x - 2. * o.x).abs() < 1e-8);
        assert!((left.y + right.y - 2. * o.y).abs() < 1e-8);
        command(&mut ui, "button Aligned").unwrap();
        command(&mut ui, "drag 470 360 510 320").unwrap();
        let (left, o, right) = handles(&ui);
        assert!((left.y - o.y).abs() < 1e-8 && (right.y - o.y).abs() < 1e-8);
        assert!(right.x - o.x > o.x - left.x);
        command(&mut ui, "button Free").unwrap();
        command(&mut ui, "drag 510 320 510 380").unwrap();
        assert_eq!(handles(&ui).0, left);
        command(&mut ui, "button Sharp").unwrap();
        assert_eq!(property(&ui, "path").matches('L').count(), 2);
    }

    #[test]
    fn merge_split_and_undo_through_the_canvas() {
        let mut ui = session();
        for step in [
            "button Clear",
            "button Rectangle",
            "drag 210 140 550 340",
            "button Mirror Left/Right",
            "drag 210 140 380 140",
        ] {
            command(&mut ui, step).unwrap();
        }
        let triangle = property(&ui, "path");
        assert_eq!(triangle.matches('L').count(), 2, "{triangle}");
        command(&mut ui, "drag 380 140 310 140").unwrap();
        let split = property(&ui, "path");
        assert_eq!(split.matches('L').count(), 3, "{split}");
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path"), triangle);
    }
    #[test]
    fn leaf_exchange_preserves_open_and_closed_curves() {
        let _clipboard = clipboard::simulate();
        let mut ui = session();
        for line in include_str!("leaf.txt").lines() {
            command(&mut ui, line).unwrap();
        }
        for step in ["button Copy SVG", "button Clear", "button Paste SVG"] {
            command(&mut ui, step).unwrap();
        }
        let leaf = Path::parse(&property(&ui, "path")).unwrap();
        assert_eq!(leaf.contours.len(), 2);
        assert!(leaf.contours[0].closed);
        assert!(!leaf.contours[1].closed);
        assert_eq!(leaf.contours[0].segments.len(), 4);
        assert_eq!(leaf.contours[1].segments.len(), 2);
    }

    #[test]
    fn paste_relative_path_and_transformed_svg_as_editable_geometry() {
        let _clipboard = clipboard::simulate();
        let mut ui = session();
        command(&mut ui, "paste m1 2h4v3q2 1 4 3t4 3z").unwrap();
        let data = property(&ui, "path");
        assert_eq!(data, "M1 2L5 2L5 5Q7 6 9 8Q11 10 13 11Z");
        command(&mut ui,r#"paste <svg xmlns="http://www.w3.org/2000/svg" width="40" height="50"><g transform="translate(3 4)"><path d="M0 0H4V6Z"/></g></svg>"#).unwrap();
        assert_eq!(property(&ui, "path"), "M3 46L7 46L7 40Z");
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path"), data);
    }

    #[test]
    fn draw_camera_with_lens_and_check_pixels_history_and_exchange() {
        let _clipboard = clipboard::simulate();
        let mut ui = session();
        for line in include_str!("camera.txt").lines() {
            command(&mut ui, line).unwrap();
        }
        let data = property(&ui, "path");
        assert_eq!(data.matches('M').count(), 3, "{data}");
        assert_eq!(data.matches('C').count(), 4, "{data}");
        let paper = pixel(&ui, 85, 190);
        assert_ne!(pixel(&ui, 230, 190), paper);
        assert_eq!(pixel(&ui, 380, 230), paper, "the lens is a hole");
        command(&mut ui, "button Outline").unwrap();
        assert_eq!(pixel(&ui, 230, 190), paper);
        assert_eq!(property(&ui, "path"), data);
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path").matches('M').count(), 2);
        command(&mut ui, "button Redo").unwrap();
        assert_eq!(property(&ui, "path"), data);
        command(&mut ui, "button Copy SVG").unwrap();
        let exported = clipboard::get_text().unwrap();
        assert_eq!(
            Path::from_svg(exported.as_bytes()).unwrap().contours.len(),
            3
        );
        command(&mut ui, "button Clear").unwrap();
        command(&mut ui, "button Paste SVG").unwrap();
        let imported = property(&ui, "path");
        assert_eq!(imported.matches('C').count(), 4);
        command(&mut ui, "paste broken").unwrap();
        assert_eq!(property(&ui, "path"), imported);
    }

    #[test]
    fn draw_open_cubic_edit_controls_cancel_and_undo() {
        let mut ui = session();
        for line in [
            "button Clear",
            "button Pen",
            "click 155 140",
            "drag 390 320 470 320",
            "click 585 140",
            "key {ENTER}",
        ] {
            command(&mut ui, line).unwrap();
        }
        let data = property(&ui, "path");
        assert_eq!(data.matches('C').count(), 2, "{data}");
        assert!(!data.contains('Z'));
        command(&mut ui, "click 390 320").unwrap();
        command(&mut ui, "drag 470 320 480 390").unwrap();
        assert_ne!(property(&ui, "path"), data);
        command(&mut ui, "button Undo").unwrap();
        assert_eq!(property(&ui, "path"), data);
        for line in ["button Pen", "click 240 240", "click 290 210", "key {ESC}"] {
            command(&mut ui, line).unwrap();
        }
        assert_eq!(property(&ui, "path"), data);
        assert_eq!(property(&ui, "tool"), "Select");
    }
}
