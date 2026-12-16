//! Standalone host for the shared editor, including keyboard commands,
//! clipboard SVG exchange, view navigation and gesture-sized undo steps.
mod multi;
use super::document::{Document, Edit, Mode, Slot};
use super::selection::{hit, Pick};
use super::*;
use crate::{widgets::Button, EventResult, Font, Rect, Size, Widget};
use std::collections::BTreeSet;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

const TOOLS: [Tool; 4] = [Tool::Select, Tool::Pen, Tool::Rectangle, Tool::Ellipse];
const AXES: [&str; 2] = ["Mirror Left/Right", "Mirror Top/Bottom"];
const ACTIONS: [&str; 14] = [
    "Sharp",
    "Matched",
    "Aligned",
    "Free",
    AXES[0],
    AXES[1],
    "Outline",
    "Fit",
    "Undo",
    "Redo",
    "Paste SVG",
    "Copy SVG",
    "Clear",
    "Fit curves",
];
const FOOT: f64 = 30.;
static NEXT: AtomicU64 = AtomicU64::new(0x5356_4700_0000);

#[derive(Default)]
struct State {
    editor: PathEditor,
    doc: Document,
    undo: Vec<Document>,
    redo: Vec<Document>,
    pick: Option<Pick>,
    points: BTreeSet<Slot>,
    /// One slot per contour of the shape a press on a fill took: its outline and holes. Read
    /// only while `pick` is a fill, which always sets it.
    shape: BTreeSet<Slot>,
    band: Option<multi::Band>,
    drag: Option<(Point, Document)>,
    coordinate_start: Option<Document>,
    pan: Option<Point>,
    ghost: Option<Point>,
    grid: Option<f64>,
    zoom: f64,
    origin: Point,
    message: String,
}

impl State {
    fn selected_point(&self) -> Option<Point> {
        let pick = self.pick?;
        let c = self.doc.path.contours.get(pick.contour)?;
        if pick.index > c.segments.len() {
            return None;
        }
        match pick.part {
            selection::Part::Anchor => Some(c.anchor(pick.index)),
            selection::Part::First => match *c.segments.get(pick.index)? {
                Segment::Cubic(h, _, _) | Segment::Quadratic(h, _) => Some(h),
                _ => None,
            },
            selection::Part::Second => match *c.segments.get(pick.index)? {
                Segment::Cubic(_, h, _) => Some(h),
                _ => None,
            },
            selection::Part::Body => None,
        }
    }
    /// The curve handles on screen are those of the picked contour, or of every contour of a
    /// picked fill's shape.
    fn shows_handles(&self, contour: usize) -> bool {
        self.pick.is_some_and(|p| {
            p.contour == contour
                || (p.part == selection::Part::Body && self.shape.contains(&(contour, 0)))
        })
    }
    fn coordinate(&mut self, axis: usize, value: f64) {
        let (Some(pick), Some(from)) = (self.pick, self.selected_point()) else {
            return;
        };
        if !value.is_finite() {
            return;
        }
        let mut to = from;
        if axis == 0 {
            to.x = value;
        } else {
            to.y = value;
        }
        let old = self.doc.clone();
        self.doc
            .edit(pick, Edit::Drag(from, to, 1e-8), &self.points);
        if old.path.contours[pick.contour].segments.len()
            != self.doc.path.contours[pick.contour].segments.len()
        {
            self.select(None);
        }
        if self.coordinate_start.is_none() {
            self.record(old);
        }
        crate::animation::request_draw();
    }
    fn screen(&self) -> Vec<Contour> {
        self.doc
            .path
            .contours
            .iter()
            .map(|c| {
                c.map(|p| {
                    Point::new(
                        self.origin.x + p.x * self.zoom,
                        self.origin.y + p.y * self.zoom,
                    )
                })
            })
            .collect()
    }
    fn local(&self, p: Point) -> Point {
        Point::new(
            (p.x - self.origin.x) / self.zoom,
            (p.y - self.origin.y) / self.zoom,
        )
    }
    fn fit(&mut self, w: f64, h: f64) {
        let (lo, hi) = self
            .doc
            .path
            .bounds()
            .unwrap_or((Point::ORIGIN, Point::new(100., 100.)));
        let extent = (hi.x - lo.x).max(hi.y - lo.y);
        self.zoom = ((w - 64.).max(1.) / (hi.x - lo.x)).min((h - 64.).max(1.) / (hi.y - lo.y));
        if extent == 0. {
            self.zoom = 1.;
        }
        self.origin = Point::new(
            (w - (hi.x + lo.x) * self.zoom) * 0.5,
            FOOT + (h - (hi.y + lo.y) * self.zoom) * 0.5,
        );
    }
    fn record(&mut self, old: Document) {
        if old != self.doc {
            if self.undo.len() == 100 {
                self.undo.remove(0);
            }
            self.undo.push(old);
            self.redo.clear();
        }
    }
    fn replace(&mut self, path: Path) {
        self.editor.choose(Tool::Select);
        self.select(None);
        self.drag = None;
        let old = std::mem::replace(&mut self.doc, Document::new(path));
        self.record(old);
        self.zoom = 0.;
    }
    fn command(&mut self, label: &str) {
        self.ghost = None;
        self.message.clear();
        if let Some(tool) = TOOLS.into_iter().find(|t| t.label() == label) {
            self.editor.choose(tool);
            self.select(None);
        } else {
            match label {
                name if Mode::named(name).is_some() => {
                    if let Some(pick) = self.pick {
                        let old = self.doc.clone();
                        if self.points.is_empty() {
                            self.select(Some(self.doc.anchor_pick(pick)));
                        }
                        self.doc.edit(
                            pick,
                            Edit::Convert(Mode::named(name).unwrap()),
                            &self.points,
                        );
                        self.record(old);
                    }
                }
                name if AXES.contains(&name) => {
                    let old = self.doc.clone();
                    let pick = self.doc.toggle(usize::from(name == AXES[1]), self.pick);
                    if self.doc.path != old.path {
                        self.select(pick);
                    }
                    self.record(old);
                }
                "Outline" => self.editor.outline = !self.editor.outline,
                "Fit curves" => {
                    let old = self.doc.clone();
                    if self.doc.axes != [None, None] {
                        self.message = "Turn off mirroring before fitting curves".into();
                    } else if self.doc.fit_curves(&self.points, 0.5 / self.zoom.max(1e-6)) {
                        self.select(None);
                        self.record(old);
                    } else {
                        self.message = "Select three or more consecutive samples on a bend".into();
                    }
                }
                "Fit" => {
                    self.editor.choose(Tool::Select);
                    self.zoom = 0.;
                }
                "Clear" => self.replace(Path::default()),
                "Undo" | "Redo" => {
                    if self.editor.in_progress() {
                        self.editor.choose(Tool::Select);
                        return;
                    }
                    self.select(None);
                    let (source, target) = if label == "Undo" {
                        (&mut self.undo, &mut self.redo)
                    } else {
                        (&mut self.redo, &mut self.undo)
                    };
                    if let Some(path) = source.pop() {
                        target.push(std::mem::replace(&mut self.doc, path));
                        self.zoom = 0.;
                    }
                }
                "Copy SVG" => {
                    crate::clipboard::set_text(&self.doc.path.svg());
                    self.message = "Copied SVG".into();
                }
                "Paste SVG" => {
                    let text = crate::clipboard::get_text().unwrap_or_default();
                    match parse(&text) {
                        Ok(path) => self.replace(path),
                        Err(e) => self.message = format!("Cannot paste SVG. {e}"),
                    }
                }
                "Delete" => {
                    if let Some(pick) = self.pick.take() {
                        let old = self.doc.clone();
                        let points = if pick.part == selection::Part::Body {
                            &self.shape
                        } else {
                            &self.points
                        };
                        self.doc.edit(pick, Edit::Delete, points);
                        self.points.clear();
                        self.record(old);
                    }
                }
                _ => {}
            }
        }
        crate::animation::request_draw();
    }
}

fn parse(text: &str) -> Result<Path, String> {
    if text.trim_start().starts_with('<') {
        Path::from_svg(text.as_bytes())
    } else {
        Path::parse(text)
    }
}

/// A self-contained path editor. The toolbar names and the canvas's
/// `path`, `tool` and `outline` properties are available to automation.
pub struct Standalone {
    state: Rc<RefCell<State>>,
    children: Vec<Box<dyn Widget>>,
    bounds: Rect,
    top: f64,
    coordinates: [Rc<Cell<f64>>; 2],
    show_coordinates: Rc<Cell<bool>>,
    font: Arc<Font>,
    focus: u64,
}

impl SvgEditor {
    pub fn new(font: Arc<Font>) -> Self {
        let state = Rc::new(RefCell::new(State::default()));
        let mut children: Vec<Box<dyn Widget>> = vec![];
        for name in TOOLS.into_iter().map(Tool::label).chain(ACTIONS) {
            let (action, active, enabled) = (state.clone(), state.clone(), state.clone());
            let (tip, paint) = icons::icon(name);
            children.push(Box::new(
                Button::new("", font.clone())
                    .with_icon_painter(paint)
                    .with_tooltip(tip)
                    .with_name(name)
                    .with_font_size(13.)
                    .with_compact()
                    .with_subtle()
                    .with_active_fn(move || {
                        let s = active.borrow();
                        s.point_mode().is_some_and(|m| m.label() == name)
                            || AXES
                                .iter()
                                .enumerate()
                                .any(|(i, &n)| n == name && s.doc.axes[i].is_some())
                            || name == s.editor.tool().label()
                            || (name == "Outline" && s.editor.outline)
                    })
                    .with_enabled_fn(move || {
                        let s = enabled.borrow();
                        match name {
                            name if Mode::named(name).is_some() => {
                                s.pick.is_some_and(|p| p.part != selection::Part::Body)
                                    && s.drag.is_none()
                            }
                            "Undo" => !s.undo.is_empty() || s.editor.in_progress(),
                            "Redo" => !s.redo.is_empty(),
                            "Copy SVG" | "Clear" => !s.doc.path.contours.is_empty(),
                            _ => true,
                        }
                    })
                    .on_click(move || action.borrow_mut().command(name)),
            ));
        }
        let show_coordinates = Rc::new(Cell::new(false));
        let coordinates = [Rc::new(Cell::new(0.)), Rc::new(Cell::new(0.))];
        for (axis, name) in ["X", "Y"].into_iter().enumerate() {
            let action = state.clone();
            let field = crate::widgets::DragValue::new(0., f64::MIN, f64::MAX, font.clone())
                .with_value_cell(coordinates[axis].clone())
                .with_speed(0.1)
                .with_decimals(3)
                .with_suffix(format!(" {name}"))
                .with_name(name)
                .with_tooltip(format!(
                    "{name} coordinate. Click to type or drag to adjust."
                ))
                .on_change(move |v| action.borrow_mut().coordinate(axis, v));
            children.push(Box::new(crate::widgets::Conditional::new(
                show_coordinates.clone(),
                Box::new(field),
            )));
        }
        Self::with_host(Standalone {
            state,
            coordinates,
            show_coordinates,
            children,
            font,
            bounds: Rect::default(),
            top: 0.,
            focus: NEXT.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// Start a document without recording an undo step. Invalid input leaves it alone.
    pub fn load(&self, text: &str) -> Result<(), String> {
        let path = parse(text)?;
        let grid = self.host.state.borrow().grid;
        *self.host.state.borrow_mut() = State {
            grid,
            doc: Document::new(path),
            ..Default::default()
        };
        crate::animation::request_draw();
        Ok(())
    }
    /// Optional grid in SVG units. A multi-point drag snaps its leader once.
    pub fn set_grid(&self, step: Option<f64>) {
        self.host.state.borrow_mut().grid = step.filter(|v| v.is_finite() && *v > 0.);
    }

    pub fn path(&self) -> Path {
        self.host.state.borrow().doc.path.clone()
    }
}

impl Widget for Standalone {
    fn type_name(&self) -> &'static str {
        "SvgEditor"
    }
    fn id(&self) -> Option<&str> {
        Some("SVG Editor")
    }
    fn properties(&self) -> Vec<(&'static str, String)> {
        let s = self.state.borrow();
        vec![
            ("path", s.doc.path.data()),
            ("tool", s.editor.tool().label().into()),
            ("outline", s.editor.outline.to_string()),
            ("mirror_x", s.doc.axes[0].is_some().to_string()),
            ("mirror_y", s.doc.axes[1].is_some().to_string()),
            ("point_mode", s.point_mode().map_or("", Mode::label).into()),
            ("selected_points", s.points.len().to_string()),
            ("message", s.message.clone()),
        ]
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn focus_id(&self) -> Option<u64> {
        Some(self.focus)
    }
    fn layout(&mut self, size: Size) -> Size {
        let mut x = 6.;
        let mut y = size.height - 34.;
        let point = self.state.borrow().selected_point();
        self.show_coordinates
            .set(point.is_some() && size.width >= 230.);
        if let Some(p) = point {
            self.coordinates[0].set(p.x);
            self.coordinates[1].set(p.y);
        }
        let count = TOOLS.len() + ACTIONS.len();
        for (index, child) in self.children.iter_mut().enumerate() {
            if index >= count {
                let w = 105.;
                child.layout(Size::new(w, 24.));
                child.set_bounds(Rect::new(
                    (size.width - 220.).max(0.) + (index - count) as f64 * 110.,
                    3.,
                    w.min(size.width / 2.),
                    24.,
                ));
                continue;
            }
            if matches!(index, 4 | 8 | 10 | 12 | 14 | 16) {
                x += 8.;
            }
            let w = 30.;
            child.layout(Size::new(w, 28.));
            if x > 6. && x + w > size.width - 5. {
                x = 6.;
                y -= 32.;
            }
            child.set_bounds(Rect::new(x, y, w, 28.));
            x += w + 4.;
        }
        self.top = y - 6.;
        size
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let mut s = self.state.borrow_mut();
        let w = self.bounds.width;
        let h = (self.top - FOOT).max(1.);
        if s.zoom == 0. {
            s.fit(w, h);
        }
        let ink = Color::from_rgb8(35, 51, 72);
        let accent = Color::from_rgb8(0, 134, 167);
        ctx.set_fill_color(Color::from_rgb8(237, 241, 246));
        ctx.begin_path();
        ctx.rect(0., 0., w, self.bounds.height);
        ctx.fill();
        ctx.save();
        ctx.clip_rect(0., FOOT, w, h);
        ctx.set_fill_color(Color::from_rgb8(252, 253, 255));
        ctx.begin_path();
        ctx.rect(0., FOOT, w, h);
        ctx.fill();
        ctx.set_stroke_color(Color { a: 0.55, ..accent });
        ctx.set_line_width(1.);
        ctx.begin_path();
        for (axis, center) in s.doc.axes.iter().enumerate() {
            if let Some(center) = center {
                let x = s.origin.x + center * s.zoom;
                let y = s.origin.y + center * s.zoom;
                for d in (0..w.max(h + FOOT) as usize).step_by(9) {
                    let d = d as f64;
                    if axis == 0 {
                        ctx.move_to(x, d);
                        ctx.line_to(x, d + 5.);
                    } else {
                        ctx.move_to(d, y);
                        ctx.line_to(d + 5., y);
                    }
                }
            }
        }
        ctx.stroke();
        let contours = s.screen();
        s.editor.paint(ctx, &contours, ink, accent, 1.8);
        for (i, c) in contours.iter().enumerate() {
            c.paint_nodes(
                ctx,
                s.shows_handles(i),
                |k| s.points.contains(&(i, k)),
                ink,
                accent,
            );
        }
        s.editor.paint_draft(ctx, accent);
        if let Some(p) = s.ghost {
            ctx.set_stroke_color(Color { a: 0.55, ..accent });
            ctx.set_line_width(1.5);
            ctx.begin_path();
            ctx.circle(p.x, p.y, 5.);
            ctx.stroke();
        }
        if let Some(band) = &s.band {
            band.paint(ctx, accent);
        }
        ctx.restore();
        let count = format!(
            "{} points selected    \u{2022}    Drag to move    \u{2022}    Delete to remove",
            s.points.len()
        );
        let hint=match s.editor.tool(){
            Tool::Select if s.points.len()>1=>count.as_str(),
            Tool::Select=>"Drag an edge or fill · Double-click to split    \u{2022}    Ctrl-click toggles points    \u{2022}    Ctrl-drag pans",
            Tool::Pen=>"Click for corners, drag for curves    \u{2022}    Click start to close    \u{2022}    Enter for open    \u{2022}    Esc cancels",
            _=>"Drag across the canvas to draw    \u{2022}    Esc cancels",
        };
        ctx.set_font(self.font.clone());
        ctx.set_font_size(13.);
        ctx.set_fill_color(ink);
        if self.show_coordinates.get() {
            let bg = ctx.visuals().widget_bg;
            ctx.set_fill_color(bg);
            ctx.begin_path();
            ctx.rounded_rect(w - 223., 0., 223., 30., 5.);
            ctx.fill();
            ctx.set_fill_color(ink);
            if w < 620. {
                return;
            }
        }
        ctx.fill_text(
            if s.message.is_empty() {
                hint
            } else {
                &s.message
            },
            10.,
            9.,
        );
    }
    // A numeric drag streams changes. Capture one undo step for the whole
    // gesture, while typed values are still committed individually.
    fn preview_event(&mut self, event: &Event) -> EventResult {
        let mut s = self.state.borrow_mut();
        match event {
            Event::MouseDown { pos, .. } if pos.y < FOOT && self.show_coordinates.get() => {
                s.coordinate_start = Some(s.doc.clone());
            }
            Event::MouseUp { .. } | Event::MouseCaptureLost | Event::FocusLost => {
                if let Some(old) = s.coordinate_start.take() {
                    s.record(old);
                }
            }
            _ => {}
        }
        EventResult::Ignored
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        let mut state = self.state.borrow_mut();
        let s = &mut *state;
        match event {
            Event::MouseWheel { pos, delta_y, .. }
                if !s.editor.in_progress() && s.drag.is_none() && s.band.is_none() =>
            {
                let p = s.local(*pos);
                s.zoom = (s.zoom * 1.15_f64.powf(delta_y.signum())).clamp(1e-6, 1e6);
                s.origin = Point::new(pos.x - p.x * s.zoom, pos.y - p.y * s.zoom);
            }

            _ => return EventResult::Ignored,
        }
        crate::animation::request_draw();
        EventResult::Consumed
    }
}
impl EditorHost for Standalone {
    fn intercept(&mut self, event: &Event) -> Option<EventResult> {
        let mut state = self.state.borrow_mut();
        let s = &mut *state;
        if !matches!(event, Event::MouseMove { .. }) {
            if s.ghost.take().is_some() {
                crate::animation::request_draw();
            }
            s.message.clear();
        }
        if matches!(event, Event::MouseCaptureLost) {
            s.cancel_gesture();
            return Some(EventResult::Ignored);
        }
        if (s.drag.is_some() || s.band.is_some()) && matches!(event, Event::KeyDown { .. }) {
            if matches!(
                event,
                Event::KeyDown {
                    key: Key::Escape,
                    ..
                }
            ) {
                s.cancel_gesture();
            }
            return Some(EventResult::Consumed);
        }

        None
    }
    fn draft_input(&mut self, event: &Event) -> Response {
        self.state.borrow_mut().editor.input(event)
    }
    fn append(&mut self, c: Contour) {
        let mut state = self.state.borrow_mut();
        let s = &mut *state;
        let old = s.doc.clone();
        let c = c.map(|p| s.local(p));
        s.doc.append(c);
        s.record(old);
    }
    fn press(&mut self, pos: Point, button: MouseButton, m: &crate::Modifiers) {
        self.state
            .borrow_mut()
            .press(pos, button, m.ctrl || m.meta, m.shift);
    }
    fn motion(&mut self, pos: Point) -> bool {
        let mut state = self.state.borrow_mut();
        let s = &mut *state;
        if s.band.is_some() {
            s.update_band(pos);
            return true;
        }
        if let Some(p) = s.pan {
            s.origin = offset(s.origin, p, pos);
            s.pan = Some(pos);
        } else if let (Some(pick), Some((p, base))) = (s.pick, &s.drag) {
            s.doc = base.clone();
            let mut to = s.local(pos);
            if let Some(step) = s.grid {
                let anchor = s
                    .selected_point()
                    .unwrap_or_else(|| base.path.contours[pick.contour].start);
                let q = offset(anchor, *p, to);
                to = offset(
                    *p,
                    anchor,
                    Point::new((q.x / step).round() * step, (q.y / step).round() * step),
                );
            }
            let points = if pick.part == selection::Part::Body {
                &s.shape
            } else {
                &s.points
            };
            s.doc.edit(pick, Edit::Drag(*p, to, 4. / s.zoom), points);
        } else {
            let screen = s.screen();
            let ghost = if s.editor.tool() == Tool::Select
                && hit(&screen, pos, |c| s.shows_handles(c)).is_none()
            {
                match hit_shape(&screen, pos, 5.) {
                    Some(ShapeHit::Edge {
                        contour,
                        segment,
                        t,
                    }) => {
                        let c = &screen[contour];
                        let seg = c
                            .segments
                            .get(segment)
                            .copied()
                            .unwrap_or(Segment::Line(c.start));
                        Some(seg.split(c.anchor(segment), t).0.end())
                    }
                    _ => None,
                }
            } else {
                None
            };
            if ghost != s.ghost {
                s.ghost = ghost;
                crate::animation::request_draw();
            }
            return false;
        }
        true
    }
    fn release(&mut self, pos: Point) {
        let mut state = self.state.borrow_mut();
        let s = &mut *state;
        if s.band.is_some() {
            s.update_band(pos);
            s.band = None;
        }
        s.pan = None;
        if let Some((_, old)) = s.drag.take() {
            if s.pick.is_some_and(|p| {
                old.path.contours[p.contour].segments.len()
                    != s.doc.path.contours[p.contour].segments.len()
            }) {
                s.select(None);
            }
            s.record(old);
        }
    }
    fn command(&mut self, cmd: EditorCommand) -> bool {
        use EditorCommand::*;
        let mut s = self.state.borrow_mut();
        match cmd {
            SelectAll => s.select_all(),
            Cancel => s.select(None),
            Delete => s.command("Delete"),
            Copy => s.command("Copy SVG"),
            Paste => s.command("Paste SVG"),
            Undo => s.command("Undo"),
            Redo => s.command("Redo"),
            FitCurves => s.command("Fit curves"),
        }
        true
    }
}

#[cfg(test)]
mod tests;
