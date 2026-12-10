//! The slot maths and the slide ease that drag-reorder widgets share:
//! [`ReorderList`](crate::widgets::ReorderList) (rows along Y) and
//! [`DocumentTabs`](crate::widgets::DocumentTabs) (tabs along X).
//!
//! Everything here works along one axis, measured from the start of the run
//! of items (a list's top, a strip's left edge): each item has a size along
//! that axis, items follow one another with a fixed gap, and the lifted item
//! lands in the slot whose start is nearest its own start. The widgets keep
//! their own gesture handling; only these numbers are common.

/// Distance (px) under which a sliding item snaps to its slot.
pub(crate) const SNAP_DISTANCE: f64 = 0.5;

/// The step assumed for a slide's first layout, which has no previous
/// layout to time from.
pub(crate) const FIRST_SLIDE_SECS: f64 = 1.0 / 60.0;

/// The longest step one slide accounts for, so a stalled frame does not
/// jump the items.
pub(crate) const MAX_SLIDE_SECS: f64 = 0.1;

/// The landing index for the item of `sizes[from]` lifted to start at
/// `lifted_start`: the slot, among the other items in order, whose start is
/// nearest it.
pub(crate) fn landing_index(sizes: &[f64], gap: f64, from: usize, lifted_start: f64) -> usize {
    let mut best = 0;
    let mut best_distance = f64::INFINITY;
    let mut slot_start = 0.0;
    let others = sizes
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != from)
        .map(|(_, &s)| s);
    let mut slot = 0;
    for size in others.map(Some).chain(std::iter::once(None)) {
        let distance = (slot_start - lifted_start).abs();
        if distance < best_distance {
            best_distance = distance;
            best = slot;
        }
        if let Some(size) = size {
            slot_start += size + gap;
            slot += 1;
        }
    }
    best
}

/// The starts (indexed like `sizes`) of every item when item `from` moves
/// to index `target`; `from`'s entry is its slot.
pub(crate) fn starts_with_gap_at(sizes: &[f64], gap: f64, from: usize, target: usize) -> Vec<f64> {
    let mut starts = vec![0.0; sizes.len()];
    let mut cursor = 0.0;
    let mut slot = 0;
    for (i, &size) in sizes.iter().enumerate() {
        if i == from {
            continue;
        }
        if slot == target {
            starts[from] = cursor;
            cursor += sizes[from] + gap;
        }
        starts[i] = cursor;
        cursor += size + gap;
        slot += 1;
    }
    if slot == target && from < sizes.len() {
        starts[from] = cursor;
    }
    starts
}

/// The fraction of the remaining distance a slide closes in `dt` seconds
/// with time constant `tau`: `1 - e^(-dt / tau)`.
pub(crate) fn slide_fraction(dt: f64, tau: f64) -> f64 {
    1.0 - (-dt / tau).exp()
}

/// One slide step of an item shown at `shown` toward `target`, closing
/// fraction `k` of the distance. Returns the new position and whether it is
/// still on its way (it snaps within [`SNAP_DISTANCE`]).
pub(crate) fn ease_toward(shown: f64, target: f64, k: f64) -> (f64, bool) {
    let next = shown + (target - shown) * k;
    if (target - next).abs() < SNAP_DISTANCE {
        (target, false)
    } else {
        (next, true)
    }
}
