//! What the gesture machine (`gesture.rs`) asks of the editor it drives: where things are on the
//! canvas, the selection, and the edits. A host answers and obeys; which of these happens when,
//! and what it does to the selection, is the machine's alone.
use super::super::{Contour, Point};
use std::fmt::Debug;

/// The contours of the drawing as they are on the canvas, with the host's names for their anchors.
#[derive(Clone, Debug)]
pub struct Outlines<Id> {
    /// In the canvas's logical pixels.
    pub contours: Vec<Contour>,
    /// For each contour the name of each of its anchors, in order and each once: a closed contour's
    /// return to its start is left out.
    pub anchors: Vec<Vec<Id>>,
}

/// What a press took hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grabbed {
    /// An anchor, or a curve handle that was on show.
    Point,
    /// An edge, by its two ends.
    Edge,
    /// The fill of a shape that is selected whole.
    Fill,
}

/// A press that moves points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grab<Id> {
    /// The point that leads: the one snapping lands on the grid, while the rest keep their places
    /// around it. It is the pressed point, an end of the pressed edge, or the first anchor of the
    /// contour whose fill was pressed. A host that mirrors can have an edge or a fill led by this
    /// point's image instead, when that is on the half that was pressed ([`Travel::pressed`]).
    pub leader: Id,
    /// Whether everything selected moves with it. Otherwise the leader is the one point selected,
    /// and moves as a point on its own does: the handle opposite it swings or not as its corner's
    /// mode has it, and an anchor may merge with another.
    pub whole_selection: bool,
    pub on: Grabbed,
}

/// Where a held press has been, on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Travel {
    /// Where the button went down.
    pub pressed: Point,
    /// Where the last call left off. The first call of a drag starts at the press, so a host may
    /// add up these steps, or start each time from the drawing as it was and use `pressed`.
    pub from: Point,
    pub to: Point,
}

/// What a press on the view does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMove {
    /// The drawing goes with the mouse.
    Pan,
    /// The drawing grows as the mouse goes up and shrinks as it goes down, about the point that
    /// was pressed.
    Zoom,
}

/// What is true of the selected points' names after [`GestureHost::cancel_drag`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    /// They still name what they named when the drag began.
    Kept,
    /// They may name other points now: the drag had merged or split points and the drawing that
    /// came back numbers them otherwise, or an edit from elsewhere has renumbered them. Nothing is
    /// then left selected.
    Lost,
}

/// An editor whose canvas follows the gestures of [`Gesture`](super::Gesture).
///
/// Positions are in the canvas's logical pixels. Each method is called a few times in one event at
/// most and never once per point, so a host may read its document afresh in each.
pub trait GestureHost {
    /// The host's own name for an anchor or a curve handle. Their order decides nothing a user
    /// sees.
    type Id: Copy + Ord + Debug;

    /// The selected anchors and handles.
    fn selection(&self) -> Vec<Self::Id>;

    /// Makes `points` the selection and tells whoever else shows it. Their order is the order they
    /// were picked in. A host that cannot hold every one of them keeps those it can: the machine
    /// reads the selection back rather than remembering it.
    fn set_selection(&mut self, points: Vec<Self::Id>);

    /// The point the canvas draws at `at`, or within the host's reach of it. A handle is there only
    /// while it is on show.
    fn point_at(&self, at: Point) -> Option<Self::Id>;

    /// The contours on the canvas, or `None` when the drawing is one they cannot express: its edges
    /// and fills are then not there to press. A host that may answer `None` writes its own
    /// [`Self::anchors`], or a box selects nothing in such a drawing.
    fn outlines(&self) -> Option<Outlines<Self::Id>>;

    /// Every anchor, with where it is on the canvas: what a box can select. Handles are not in
    /// it, because a box would then select handles that are not on show. This reads them off
    /// [`Self::outlines`], so it finds none where there are none.
    fn anchors(&self) -> Vec<(Self::Id, Point)> {
        let Some(outlines) = self.outlines() else {
            return Vec::new();
        };
        outlines
            .contours
            .iter()
            .zip(&outlines.anchors)
            .flat_map(|(contour, names)| {
                names
                    .iter()
                    .enumerate()
                    .map(|(i, &name)| (name, contour.anchor(i)))
            })
            .collect()
    }

    /// Where each of `points` is on the canvas, anchors and handles alike; `None` for a name that
    /// no longer means a point.
    fn positions(&self, points: &[Self::Id]) -> Vec<Option<Point>>;

    /// The contour each of `points` belongs to, counted as [`Self::outlines`] counts them. A handle
    /// belongs to the contour it shapes.
    fn contours_of(&self, points: &[Self::Id]) -> Vec<Option<usize>>;

    /// The points stored twice, as (second name, first name). Both names count as one point.
    fn repeats(&self) -> Vec<(Self::Id, Self::Id)> {
        Vec::new()
    }

    /// Adds a point to the edge at `at` as one undo step and returns its name, or `None` when there
    /// is no edge in reach. The machine selects the point.
    fn insert_point(&mut self, at: Point) -> Option<Self::Id>;

    /// A press took hold of `grab`. The drawing as it is now is what [`Self::cancel_drag`] puts
    /// back. The press may still turn out to be a click, with no [`Self::drag`] at all.
    fn begin_drag(&mut self, grab: &Grab<Self::Id>);

    /// Moves what `grab` holds, with the host's own snapping, locks and mirroring. A move that
    /// merges or splits points can change their names: the host then puts its selection on the
    /// leader's new name itself, and returns it.
    fn drag(&mut self, grab: &Grab<Self::Id>, travel: Travel) -> Option<Self::Id>;

    /// The button was let go, or the host ended the drag: whatever it moved is one undo step.
    fn end_drag(&mut self, grab: &Grab<Self::Id>);

    /// The drag is called off, and the drawing goes back to what it was when it began. A host whose
    /// document has been edited from elsewhere since then has nothing to put back: it keeps the
    /// drawing, and what the drag moved is one undo step. An edit that renumbered the points should
    /// have ended the drag ([`Gesture::let_go`](super::Gesture::let_go)); a host that only finds it
    /// out here answers [`Names::Lost`].
    fn cancel_drag(&mut self, grab: &Grab<Self::Id>) -> Names;

    /// Moves the view.
    fn move_view(&mut self, how: ViewMove, travel: Travel);
}
