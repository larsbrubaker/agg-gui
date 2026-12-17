//! The line of text under the canvas: what the tool in hand does, in as few words as teach it. It
//! fits the gallery's window, beside the X and Y fields once something is selected; a narrower canvas
//! gets the first few parts of it.
use super::Tool;

/// As much of the hint for `tool`, with `selected` points shown selected, as fits in `room`.
/// `width` measures text.
pub(super) fn hint(tool: Tool, selected: usize, room: f64, width: impl Fn(&str) -> f64) -> String {
    let mut parts = match (tool, selected) {
        (Tool::Select, 0) => vec![
            "Click a shape or drag a box to select".to_owned(),
            "Drag a point or edge".to_owned(),
            "Double-click an edge to add a point".to_owned(),
            "Ctrl-drag pans".to_owned(),
        ],
        (Tool::Select, n) => vec![
            format!("{n} {} selected", if n == 1 { "point" } else { "points" }),
            "Drag moves".to_owned(),
            "Shift adds".to_owned(),
            "Alt removes".to_owned(),
            "Delete erases".to_owned(),
        ],
        (Tool::Pen, _) => vec![
            "Click for corners, drag for curves".to_owned(),
            "Click start to close".to_owned(),
            "Enter for open".to_owned(),
            "Esc cancels".to_owned(),
        ],
        (Tool::Rectangle | Tool::Ellipse, _) => vec![
            "Drag across the canvas to draw".to_owned(),
            "Esc cancels".to_owned(),
        ],
    };
    loop {
        let line = parts.join("  \u{2022}  ");
        if width(&line) <= room || parts.pop().is_none() {
            return line;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::measure_advance;

    fn select_hint(selected: usize, room: f64) -> String {
        let font = crate::fonts::standard_ui_font();
        hint(Tool::Select, selected, room, |text| {
            measure_advance(&font, text, 13.)
        })
    }

    /// The gallery opens the editor 740 wide, and the fields take the right 223 of that.
    #[test]
    fn the_select_hints_fit_the_gallery_window() {
        for (selected, room, last) in [
            (0, 720., "Ctrl-drag pans"),
            (1, 497., "Delete erases"),
            (12_345, 497., "Delete erases"),
        ] {
            let text = select_hint(selected, room);
            assert!(text.ends_with(last), "{text:?}");
        }
        assert!(select_hint(1, 497.).starts_with("1 point selected"));
    }

    #[test]
    fn a_narrow_canvas_drops_the_last_parts_whole() {
        assert_eq!(select_hint(8, 110.), "8 points selected");
        assert!(select_hint(8, 300.).ends_with("Shift adds"));
        assert_eq!(select_hint(8, 20.), "");
    }
}
