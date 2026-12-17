//! How points join and leave a selection: a box adding what it covers, a click toggling one point.
//! `gesture.rs` decides which. A host may store one point of the drawing twice, as a closed contour
//! that ends in a curve does with its start; the user sees one point, so whichever copy the
//! selection holds counts as that point here.
use std::collections::{BTreeMap, BTreeSet};

/// The second names of points, each with the first name of the same point. Read once for a whole
/// selection, which can be thousands of points.
pub(super) struct Repeats<Id>(BTreeMap<Id, Id>);

impl<Id: Copy + Ord> Repeats<Id> {
    pub(super) fn new(repeats: Vec<(Id, Id)>) -> Self {
        Self(repeats.into_iter().collect())
    }

    /// The one name that stands for the point `id` names.
    fn point(&self, id: Id) -> Id {
        self.0.get(&id).copied().unwrap_or(id)
    }

    fn points(&self, ids: &[Id]) -> BTreeSet<Id> {
        ids.iter().map(|&id| self.point(id)).collect()
    }

    /// How many points `ids` names.
    pub(super) fn count(&self, ids: &[Id]) -> usize {
        self.points(ids).len()
    }

    /// Whether every one of `points` is among `selected`.
    pub(super) fn all_selected(&self, selected: &[Id], points: &[Id]) -> bool {
        self.points(points).is_subset(&self.points(selected))
    }

    /// Adds those of `points` that are not selected yet, each point once.
    pub(super) fn add(&self, selected: &mut Vec<Id>, points: &[Id]) {
        let mut already = self.points(selected);
        for &id in points {
            if already.insert(self.point(id)) {
                selected.push(id);
            }
        }
    }

    /// Takes the point `id` names out of the selection, or puts it in.
    pub(super) fn toggle(&self, selected: &mut Vec<Id>, id: Id) {
        let point = self.point(id);
        let before = selected.len();
        selected.retain(|&other| self.point(other) != point);
        if selected.len() == before {
            selected.push(id);
        }
    }
}
