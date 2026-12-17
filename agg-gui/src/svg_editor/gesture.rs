//! What a press on the path editor's canvas, the moves after it, its release and Escape do. It is
//! the same for every editor, so it is decided here once: [`Gesture`] holds the press in progress
//! and drives the editor through [`GestureHost`] (`gesture/host.rs`). The rubber band is
//! `gesture/band.rs`, how points join and leave a selection `gesture/point_set.rs`, and what lies
//! under a press that missed every point `geometry.rs` and `nesting.rs`.
//!
//! The rules themselves, in a table, are the documentation of [`Gesture`].
//!
//! The machine reads the drawing only at a press and a release, never on a move, and works out
//! which holes go with which outline only where the answer is used: at a click on a shape, and at
//! a press on a fill whose outline is all selected.
mod band;
mod host;
mod point_set;
#[cfg(test)]
mod tests;

use super::{hit_shape, shape_contours, MouseButton, Point, ShapeHit};
use crate::Modifiers;
use band::is_travel;
pub use band::{Band, BandMode, DRAG_THRESHOLD};
pub use host::{GestureHost, Grab, Grabbed, Names, Outlines, Travel, ViewMove};
use point_set::Repeats;

/// How far from an edge a press still takes hold of it, in logical pixels.
const EDGE_REACH: f64 = 5.;

/// What the button that is down has hold of.
#[derive(Clone, Debug)]
enum Held<Id> {
    /// Nothing: the press did all it does at once, or the gesture was called off.
    Nothing,
    View(ViewMove),
    Band {
        band: Band,
        /// The selection a replacing band cleared as it started, while its names are good.
        cleared: Option<Vec<Id>>,
    },
    Points {
        grab: Grab<Id>,
        /// The press was on an edge or a fill and has not travelled, so letting go is a click.
        click: bool,
        /// For an edge that was not part of the selection, the selection from before the press.
        before: Option<Vec<Id>>,
    },
}

/// The press in progress on a path editor's canvas, if there is one, and what it comes to.
///
/// What the left button does is decided at the press, from what is under it and the keys held, and
/// holds for the whole gesture:
///
/// ```text
/// on            no key                                  Shift                Alt
/// a point       select it and drag it, or the whole     box adds,            box removes,
///               selection it is already part of         click toggles it     click does nothing
/// an edge       drag its two points, or the whole       box adds,            box removes,
///               selection they are already part of;     click toggles the    click does nothing
///               click selects the shape it is a         shape
///               side of
/// a fill whose  drag the selection;                     box adds,            box removes,
/// shape is all  click selects that shape                click toggles the    click does nothing
/// selected                                              shape
/// any other     box selects;                            box adds,            box removes,
/// fill          click selects that shape                click toggles the    click does nothing
///                                                       shape
/// empty canvas  box selects;                            box adds,            box removes,
///               click selects nothing                   click does nothing   click does nothing
/// ```
///
/// A shape is a filled outline and the holes cut in it, or an open line
/// ([`shape_contours`]). The inside of a hole is empty canvas, and whatever lies in one is a shape
/// of its own. An edge is within reach from a few pixels off, so from far enough away a thin shape
/// has no fill to press: that is why a click on an edge means what a click on the fill does. With
/// the edges of two shapes in reach, the click is on the one a drag would have moved.
///
/// A point is one the canvas draws: a curve's handle is only there to press while it is on show. A
/// press on an edge or a fill that travels no further than [`DRAG_THRESHOLD`] is a click, and only
/// its release selects the shape, so nothing but the two points of the edge shows as selected on
/// the way to dragging it. They are selected only while the edge is held, so that the next drag of
/// one of them does not take the other along. A pressed point moves at once, with no threshold.
///
/// Control, or Command on a Mac, comes before Shift and Alt: on a point it toggles the point,
/// elsewhere it pans, or zooms with Alt too. The other buttons pan, or zoom with Control. With
/// Shift and Alt both held the box removes. A double click on an edge, with no key held, adds a
/// point there, which is then the one point selected and the one a drag moves.
///
/// Escape ([`Gesture::call_off`]) and a lost mouse capture call off the gesture in progress: a drag
/// puts the drawing back, and a box or a drag of an edge puts back the selection from before it.
/// The button may still be down; nothing it does after that means anything, its release included.
///
/// # Keeping one
///
/// The editor keeps the gesture as a field and is also the host its methods drive, so it takes the
/// gesture out for a call and puts it back after:
/// `let mut g = self.gesture.take(); g.motion(self, at); self.gesture = g;`.
///
/// While it is out, nothing the host asks of the field can be answered: it reads as holding
/// nothing, and a [`Self::let_go`] on it is lost. So a host that has to catch up with its document
/// does that, and lets go if it must, before it takes the gesture out, and never from inside a
/// [`GestureHost`] method. A debug build panics on it.
#[derive(Clone, Debug)]
pub struct Gesture<Id> {
    held: Option<Held<Id>>,
    pressed: Point,
    last: Point,
    /// This is what [`Self::take`] left behind.
    out: bool,
}

impl<Id> Default for Gesture<Id> {
    fn default() -> Self {
        Self {
            held: None,
            pressed: Point::ORIGIN,
            last: Point::ORIGIN,
            out: false,
        }
    }
}

impl<Id: Copy + Ord> Gesture<Id> {
    /// Takes the gesture out of the editor that keeps it, to drive that editor with it. It has to
    /// be put back after the call.
    pub fn take(&mut self) -> Self {
        self.assert_not_out();
        let left = Self {
            out: true,
            ..Self::default()
        };
        std::mem::replace(self, left)
    }

    fn assert_not_out(&self) {
        debug_assert!(
            !self.out,
            "the gesture is out, driving its host: ask it before taking it out or after putting it back"
        );
    }

    /// Whether a button is down that went down on the canvas. A move is then the gesture's, even
    /// when nothing comes of it; otherwise it is only the mouse passing over.
    pub fn is_held(&self) -> bool {
        self.assert_not_out();
        self.held.is_some()
    }

    /// Whether the press in progress can still change the selection or move points: the view and
    /// the document are best left alone until it is over.
    pub fn is_editing(&self) -> bool {
        self.assert_not_out();
        matches!(self.held, Some(Held::Band { .. } | Held::Points { .. }))
    }

    /// The rubber band, to paint.
    pub fn band(&self) -> Option<&Band> {
        self.assert_not_out();
        match &self.held {
            Some(Held::Band { band, .. }) => Some(band),
            _ => None,
        }
    }

    /// A button went down at `at`.
    pub fn press<H: GestureHost<Id = Id>>(
        &mut self,
        host: &mut H,
        at: Point,
        button: MouseButton,
        keys: &Modifiers,
    ) {
        self.assert_not_out();
        self.finish_before_another(host);
        self.pressed = at;
        self.last = at;
        let control = keys.ctrl || keys.meta;
        let held = if button != MouseButton::Left {
            Held::View(if control {
                ViewMove::Zoom
            } else {
                ViewMove::Pan
            })
        } else if control {
            if let Some(point) = host.point_at(at) {
                toggle_point(host, point);
                Held::Nothing
            } else if keys.alt {
                Held::View(ViewMove::Zoom)
            } else {
                Held::View(ViewMove::Pan)
            }
        } else if keys.alt {
            // Shift and Alt only ever change the selection, so nothing is taken hold of whatever
            // the press landed on
            start_band(host, at, BandMode::Remove)
        } else if keys.shift {
            start_band(host, at, BandMode::Add)
        } else {
            take_hold(host, at)
        };
        if let Held::Points { grab, .. } = &held {
            host.begin_drag(grab);
        }
        self.held = Some(held);
    }

    /// The mouse is at `at`. Returns whether the move belongs to a press in progress.
    pub fn motion<H: GestureHost<Id = Id>>(&mut self, host: &mut H, at: Point) -> bool {
        self.assert_not_out();
        let travel = Travel {
            pressed: self.pressed,
            from: self.last,
            to: at,
        };
        match &mut self.held {
            None => return false,
            Some(Held::Nothing) => {}
            Some(Held::View(how)) => {
                if travel.from != at {
                    host.move_view(*how, travel);
                }
            }
            Some(Held::Band { band, .. }) => {
                band.extend_to(at);
                crate::animation::request_draw();
            }
            Some(Held::Points { grab, click, .. }) => {
                if *click && !is_travel(self.pressed, at) {
                    // The last position stays at the press, so the move that makes it a drag
                    // brings the whole travel with it.
                    return true;
                }
                *click = false;
                if travel.from != at {
                    if let Some(renamed) = host.drag(grab, travel) {
                        grab.leader = renamed;
                    }
                }
            }
        }
        self.last = at;
        true
    }

    /// The button went up at `at`: a drag is one undo step, and a box or a click changes the
    /// selection.
    pub fn release<H: GestureHost<Id = Id>>(&mut self, host: &mut H, at: Point) {
        self.motion(host, at);
        match self.held.take() {
            None | Some(Held::Nothing | Held::View(_)) => {}
            Some(Held::Band { band, .. }) => finish_band(host, band, self.pressed),
            Some(Held::Points {
                grab,
                click,
                before,
            }) => {
                host.end_drag(&grab);
                let clicked = if click {
                    shape_at(host, self.pressed)
                } else {
                    None
                };
                if let Some(shape) = clicked {
                    host.set_selection(shape);
                } else if before.is_some() {
                    host.set_selection(Vec::new());
                }
            }
        }
    }

    /// Escape: a drag puts the drawing back, and a box, or a press on an edge, the selection from
    /// before it. The rest of the press does nothing, its release included. Returns whether there
    /// was anything to call off; when there was not, Escape is the host's.
    pub fn call_off<H: GestureHost<Id = Id>>(&mut self, host: &mut H) -> bool {
        if !self.is_editing() {
            return false;
        }
        match self.held.replace(Held::Nothing) {
            // one that adds or removes has not touched the selection yet
            Some(Held::Band {
                cleared: Some(cleared),
                ..
            }) => host.set_selection(cleared),
            Some(Held::Points { grab, before, .. }) => {
                if host.cancel_drag(&grab) == Names::Lost {
                    // neither the selection nor the one from before the press still names what the
                    // user picked, and a stranger would be worse than nothing
                    host.set_selection(Vec::new());
                } else if let Some(before) = before {
                    host.set_selection(before);
                }
            }
            _ => {}
        }
        crate::animation::request_draw();
        true
    }

    /// The mouse went elsewhere with the button down, and its release will not arrive.
    pub fn capture_lost<H: GestureHost<Id = Id>>(&mut self, host: &mut H) {
        self.call_off(host);
        self.held = None;
    }

    /// The selection is replaced while a button may be down, as Select All does, or the points
    /// are replaced or renumbered, as an import or another view adding a point does. The host has
    /// to call this then, before it or, for a change it only finds out about, before the next
    /// event goes to the gesture: the names the gesture holds may mean other points now. A drag
    /// ends where it is, as one undo step, and the release is no click. A box goes on: its release
    /// selects what it covers whatever was selected meanwhile, and calling it off leaves the
    /// selection as the host has it.
    ///
    /// An edit from elsewhere that only moves points needs none of this: a drag can go on, and
    /// [`GestureHost::cancel_drag`] says what calling it off then comes to.
    pub fn let_go<H: GestureHost<Id = Id>>(&mut self, host: &mut H) {
        self.assert_not_out();
        match &mut self.held {
            Some(Held::Points { grab, .. }) => {
                host.end_drag(grab);
                self.held = Some(Held::Nothing);
            }
            Some(Held::Band { cleared, .. }) => *cleared = None,
            _ => {}
        }
    }

    /// A press while one is held: another button joined it, or its release never arrived. What a
    /// drag moved stays, as one undo step, and anything else is called off.
    fn finish_before_another<H: GestureHost<Id = Id>>(&mut self, host: &mut H) {
        if matches!(self.held, Some(Held::Points { click: false, .. })) {
            self.release(host, self.last);
        } else {
            self.capture_lost(host);
        }
    }
}

/// An edge or a fill under the mouse, and the shape it belongs to.
struct Pressed<Id> {
    outlines: Outlines<Id>,
    /// The contour that was found: for an edge the one it is a side of, for a fill the outline.
    contour: usize,
    /// For an edge, its two ends.
    edge: Option<Vec<Id>>,
}

impl<Id: Copy + Ord> Pressed<Id> {
    /// The edge or fill at `at`, the edge first.
    fn find<H: GestureHost<Id = Id>>(host: &H, at: Point) -> Option<Self> {
        let outlines = host.outlines()?;
        let hit = hit_shape(&outlines.contours, at, EDGE_REACH)?;
        let (contour, anchors) = match hit {
            ShapeHit::Body { contour } => (contour, None),
            ShapeHit::Edge { .. } => {
                let (contour, ends) = hit.anchors(&outlines.contours);
                (contour, Some(ends))
            }
        };
        let names = outlines.anchors.get(contour)?;
        let edge = match anchors {
            None => None,
            Some(ends) => {
                let mut ends = ends
                    .into_iter()
                    .map(|i| names.get(i).copied())
                    .collect::<Option<Vec<_>>>()?;
                // the one anchor of a curve that closes on itself is both its ends
                ends.dedup();
                Some(ends)
            }
        };
        Some(Self {
            outlines,
            contour,
            edge,
        })
    }

    fn contour_anchors(&self) -> &[Id] {
        self.outlines
            .anchors
            .get(self.contour)
            .map_or(&[], Vec::as_slice)
    }

    /// The contours of the whole shape, its outline and then its holes.
    fn shape(&self) -> Vec<usize> {
        shape_contours(&self.outlines.contours, self.contour)
    }

    /// The anchors of the contours `shape` lists, each once.
    fn anchors(&self, shape: &[usize]) -> Vec<Id> {
        shape
            .iter()
            .filter_map(|&contour| self.outlines.anchors.get(contour))
            .flatten()
            .copied()
            .collect()
    }
}

/// A left press with no key held: takes hold of what is under it, adds a point, or starts a band.
fn take_hold<H: GestureHost>(host: &mut H, at: Point) -> Held<H::Id> {
    if let Some(point) = host.point_at(at) {
        let selection = host.selection();
        let repeats = Repeats::new(host.repeats());
        let whole = repeats.count(&selection) > 1 && repeats.all_selected(&selection, &[point]);
        if !whole {
            host.set_selection(vec![point]);
        }
        return hold_point(point, whole);
    }
    if crate::event::is_double_click() {
        if let Some(point) = host.insert_point(at) {
            host.set_selection(vec![point]);
            return hold_point(point, false);
        }
    }

    if let Some(pressed) = Pressed::find(host, at) {
        let selection = host.selection();
        let repeats = Repeats::new(host.repeats());
        let hold = |leader, on, before| Held::Points {
            grab: Grab {
                leader,
                whole_selection: true,
                on,
            },
            click: true,
            before,
        };
        if let Some(ends) = &pressed.edge {
            if let Some(&leader) = ends.first() {
                let before = if repeats.all_selected(&selection, ends) {
                    None
                } else {
                    host.set_selection(ends.clone());
                    Some(selection)
                };
                return hold(leader, Grabbed::Edge, before);
            }
        } else if let Some(&leader) = pressed.contour_anchors().first() {
            // the holes are only worth finding once the outline is all selected
            if repeats.all_selected(&selection, pressed.contour_anchors())
                && repeats.all_selected(&selection, &pressed.anchors(&pressed.shape()))
            {
                return hold(leader, Grabbed::Fill, None);
            }
        }
    }
    start_band(host, at, BandMode::Replace)
}

fn hold_point<Id>(leader: Id, whole_selection: bool) -> Held<Id> {
    Held::Points {
        grab: Grab {
            leader,
            whole_selection,
            on: Grabbed::Point,
        },
        click: false,
        before: None,
    }
}

/// Starts a rubber band. One that replaces the selection clears it at once, which is also all that
/// a click on empty canvas does.
fn start_band<H: GestureHost>(host: &mut H, at: Point, mode: BandMode) -> Held<H::Id> {
    let mut cleared = None;
    if mode == BandMode::Replace {
        cleared = Some(host.selection());
        host.set_selection(Vec::new());
    }
    Held::Band {
        band: Band::new(mode, at),
        cleared,
    }
}

/// The selection takes what the band covers, or, when it never travelled, what a click with the
/// same keys means.
fn finish_band<H: GestureHost>(host: &mut H, band: Band, pressed: Point) {
    crate::animation::request_draw();
    if !band.is_box() {
        match band.mode() {
            BandMode::Replace => {
                let shape = shape_at(host, pressed).unwrap_or_default();
                host.set_selection(shape);
            }
            BandMode::Add => toggle_at(host, pressed),
            BandMode::Remove => {}
        }
        return;
    }
    let mut selection = match band.mode() {
        // the press cleared it, but a key such as Select All may have filled it again since
        BandMode::Replace => Vec::new(),
        BandMode::Add | BandMode::Remove => host.selection(),
    };
    if band.mode() == BandMode::Remove {
        // a selected handle is on show, so the box takes it out too
        let mut places = host.positions(&selection).into_iter();
        selection.retain(|_| !places.next().flatten().is_some_and(|p| band.covers(p)));
    } else {
        let covered: Vec<_> = host
            .anchors()
            .into_iter()
            .filter(|&(_, p)| band.covers(p))
            .map(|(id, _)| id)
            .collect();
        Repeats::new(host.repeats()).add(&mut selection, &covered);
    }
    host.set_selection(selection);
}

/// The anchors of the shape whose edge or fill is at `at`.
fn shape_at<H: GestureHost>(host: &H, at: Point) -> Option<Vec<H::Id>> {
    let pressed = Pressed::find(host, at)?;
    Some(pressed.anchors(&pressed.shape()))
}

fn toggle_point<H: GestureHost>(host: &mut H, point: H::Id) {
    let mut selection = host.selection();
    Repeats::new(host.repeats()).toggle(&mut selection, point);
    host.set_selection(selection);
}

/// A Shift click: toggles the point there, or else the shape. A shape that is all selected goes
/// out, its selected handles too; otherwise all of its anchors come in.
fn toggle_at<H: GestureHost>(host: &mut H, at: Point) {
    if let Some(point) = host.point_at(at) {
        toggle_point(host, point);
        return;
    }
    let Some(pressed) = Pressed::find(host, at) else {
        return;
    };
    let shape = pressed.shape();
    let anchors = pressed.anchors(&shape);
    let mut selection = host.selection();
    let repeats = Repeats::new(host.repeats());
    if repeats.all_selected(&selection, &anchors) {
        let mut contours = host.contours_of(&selection).into_iter();
        selection.retain(|_| {
            !contours
                .next()
                .flatten()
                .is_some_and(|c| shape.contains(&c))
        });
    } else {
        repeats.add(&mut selection, &anchors);
    }
    host.set_selection(selection);
}
