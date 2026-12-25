//! The accessibility tree on its way to the platform's screen readers, and
//! their requests on the way back.
//!
//! [`agg_gui::access`] says what is in the window in agg-gui's own types.
//! AccessKit speaks NSAccessibility, UI Automation and AT-SPI. This module
//! joins the two, and is the only place the shell names an AccessKit type:
//! none reaches the crate's public API.
//!
//! - `accessibility/mapping.rs`: agg-gui's nodes as AccessKit's, and
//!   AccessKit's requests as agg-gui's actions.
//! - `accessibility/publisher.rs`: what to send and when, without a window.
//! - `accessibility/bridge.rs`: [`AccessBridge`], the window's adapter around
//!   the publisher. `shell_loop.rs` and `shell_window.rs` call it.
//! - `accessibility/off.rs`: the same calls doing nothing, for a build without
//!   the `accessibility` feature, so the loop is one code path.

#[cfg(feature = "accessibility")]
mod bridge;
#[cfg(feature = "accessibility")]
mod mapping;
#[cfg(not(feature = "accessibility"))]
mod off;
#[cfg(feature = "accessibility")]
mod publisher;

#[cfg(feature = "accessibility")]
pub(crate) use bridge::AccessBridge;
#[cfg(not(feature = "accessibility"))]
pub(crate) use off::AccessBridge;

#[cfg(all(test, feature = "accessibility"))]
mod tests;
