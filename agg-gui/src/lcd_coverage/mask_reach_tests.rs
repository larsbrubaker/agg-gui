//! Tests that a placed text mask never reaches past
//! [`super::mask::text_mask_reach_px`], the bound `TextArea`'s strip repaint
//! (`widgets/text_area/band.rs`) sizes its rows by. The mask builder and the
//! bound share their geometry in `mask.rs`; these tests catch the two
//! drifting apart, for stacked marks, scripts with marks above and below,
//! fallback glyphs, fractional sizes and both hinting settings.

use std::sync::Arc;

use super::mask::text_mask_reach_px;
use super::rasterize_text_lcd_cached;
use crate::text::Font;

fn load(bytes: &[u8]) -> Font {
    Font::from_slice(bytes).expect("font")
}

fn fonts() -> Vec<(&'static str, Arc<Font>)> {
    let emoji = Arc::new(load(include_bytes!(
        "../../../demo/assets/NotoEmoji-Regular.ttf"
    )));
    vec![
        (
            "Questrial",
            Arc::new(load(include_bytes!("../../../demo/assets/Questrial.ttf"))),
        ),
        (
            "Courgette",
            Arc::new(load(include_bytes!("../../../demo/assets/Courgette.ttf"))),
        ),
        (
            "Tahoma",
            Arc::new(load(include_bytes!(
                "../../../demo/assets/Tahoma-Regular.ttf"
            ))),
        ),
        (
            "Pacifico",
            Arc::new(load(include_bytes!("../../../demo/assets/Pacifico.ttf"))),
        ),
        (
            "Cascadia with an emoji fallback",
            Arc::new(
                load(include_bytes!("../../../demo/assets/CascadiaCode.ttf")).with_fallback(emoji),
            ),
        ),
    ]
}

const TEXTS: &[&str] = &[
    "\u{c5}gjy",
    "a\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}",
    "a\u{323}\u{323}\u{323}\u{323}\u{323}\u{323}\u{323}\u{323}",
    "x\u{e01}\u{e47}\u{e48}\u{e49}\u{e4a} \u{e1b}\u{e31}\u{e49} \u{e0e}\u{e38} \u{e0d}\u{e39}",
    "\u{628}\u{650}\u{651}\u{633}\u{652}\u{645}\u{650} \u{671}\u{644}\u{644}\u{64e}\u{651}\u{670}\u{647}\u{650}",
    "\u{1F600} \u{2728}",
];

/// Every mask row, placed on a whole device row as `LcdGfxCtx::fill_text`
/// places it under a baseline at any fractional device y, lies within the
/// reach of the baseline.
#[test]
fn a_placed_text_mask_stays_within_its_reach() {
    let hinting = crate::font_settings::hinting_enabled();
    for hint in [true, false] {
        crate::font_settings::set_hinting_enabled(hint);
        for (name, font) in fonts() {
            for size in [9.0, 13.0, 16.25, 19.5, 26.0, 40.3] {
                let (above, below) = text_mask_reach_px(&font, size);
                for text in TEXTS {
                    let m = rasterize_text_lcd_cached(&font, text, size);
                    for tenth in 0..10 {
                        let baseline = 100.0 + f64::from(tenth) / 10.0;
                        let bottom = (baseline - m.baseline_y_in_mask).round();
                        let top = bottom + f64::from(m.height);
                        let what = format!("{name} {size} px, hinting {hint}, {text:?}");
                        assert!(top - baseline <= above, "{what}: top row past the reach");
                        assert!(
                            baseline - bottom <= below,
                            "{what}: bottom row past the reach"
                        );
                    }
                }
            }
        }
    }
    crate::font_settings::set_hinting_enabled(hinting);
}
