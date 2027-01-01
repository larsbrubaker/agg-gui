//! The font the on-screen keyboard draws its key labels in.
//!
//! The keyboard paints outside the widget tree, so it has no font of its
//! own. It uses the app's UI font ([`set_system_font`]), and in an app that
//! installed none, the font of the focused text widget: each one hands over
//! its own as it paints ([`offer`]), which comes before the keyboard in the
//! frame. Without it the keys of such an app come up blank.
//!
//! [`set_system_font`]: crate::font_settings::set_system_font

use std::cell::RefCell;
use std::sync::Arc;

use crate::text::Font;

thread_local! {
    static FIELD_FONT: RefCell<Option<Arc<Font>>> = const { RefCell::new(None) };
}

/// A focused text widget is painting its text in `font`. Kept until another
/// one paints, as a field's picture is reused while nothing in it changes.
pub(crate) fn offer(font: &Arc<Font>) {
    FIELD_FONT.with(|f| *f.borrow_mut() = Some(Arc::clone(font)));
}

/// The font for the key labels: the system font, else the focused field's.
pub(crate) fn current() -> Option<Arc<Font>> {
    crate::font_settings::current_system_font().or_else(|| FIELD_FONT.with(|f| f.borrow().clone()))
}

/// Forget the field's font.
#[cfg(test)]
pub(super) fn reset() {
    FIELD_FONT.with(|f| *f.borrow_mut() = None);
}
