//! What [`super::RadioGroup`] says of itself to a screen reader, and the
//! choice one asks for. The vocabulary is in `access/node.rs`.
//!
//! The group draws its options' dots itself, so each option is a virtual child
//! keyed by its index, and the `Label` children are folded into them. The
//! arrow keys work on the group as a whole, from the selected option, so that
//! one is the active child and no option lists `Focus`: moving on to another
//! without selecting it is not something the group can do.
//!
//! [`describe_options`] and [`clicked_option`] serve every widget that is such
//! a group: `segmented/access.rs` too.

use super::{row_h, RadioGroup, DOT_R, LEFT_INSET};
use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRole, AccessVirtualChild};
use crate::geometry::Rect;
use crate::widgets::access_toggled;

/// One option of a group, of which one is chosen.
pub(in crate::widgets) struct Choice<'a> {
    pub name: &'a str,
    /// Where it is in the group's widget.
    pub bounds: Rect,
    pub enabled: bool,
}

/// The node of a widget that is a radio group of `options`, each a part keyed
/// by its index, with the one at `selected` chosen. That one is the active
/// part unless it is off: nothing that is off has the focus.
pub(in crate::widgets) fn describe_options<'a>(
    options: impl Iterator<Item = Choice<'a>>,
    selected: usize,
) -> AccessNode {
    let mut node = AccessNode::new(AccessRole::RadioGroup).with_children_folded();
    for (i, option) in options.enumerate() {
        if i == selected && option.enabled {
            node.active_child = Some(i as u64);
        }
        node = node.with_virtual_child(AccessVirtualChild::new(
            i as u64,
            option.bounds,
            AccessNode::new(AccessRole::RadioButton)
                .with_name(option.name)
                .with_toggled(access_toggled(i == selected))
                .with_disabled(!option.enabled)
                .with_action(AccessActionKind::Click),
        ));
    }
    node
}

/// The option of a group of `count` that `action` on `part` chooses.
pub(in crate::widgets) fn clicked_option(
    action: &AccessAction,
    part: Option<u64>,
    count: usize,
) -> Option<usize> {
    let option = usize::try_from(part?).ok()?;
    (*action == AccessAction::Click && option < count).then_some(option)
}

impl RadioGroup {
    pub(super) fn describe_access(&self) -> AccessNode {
        let options = self.options.iter().enumerate().map(|(i, name)| Choice {
            name,
            bounds: self.option_rect(i),
            enabled: true,
        });
        describe_options(options, self.live_selected())
    }

    /// Choose the option `part` as a mouse press on it does.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let option = clicked_option(action, part, self.options.len());
        if let Some(i) = option {
            self.select(i);
        }
        option.is_some()
    }

    /// Where option `i` is, from its dot to the end of its label, as laid out.
    fn option_rect(&self, i: usize) -> Rect {
        let dot_end = LEFT_INSET + DOT_R * 2.0;
        let mut rect = if self.horizontal {
            self.hwrap_items
                .get(i)
                .map_or(Rect::default(), |item| item.4)
        } else {
            let cy = self.row_center_y(i, self.bounds.height);
            Rect::new(0.0, cy - row_h() * 0.5, dot_end, row_h())
        };
        // The label is measured with the live system font, which may be wider
        // than the one a wrapped slot was sized with.
        let label_end = self.children.get(i).map_or(0.0, |c| c.bounds().right());
        rect.width = rect.width.max(label_end - rect.x);
        rect
    }
}
