//! View › Before and After: the picture as it was, drawn over the canvas up to a line that can be
//! dragged across it. What "before" is, and the export of the comparison, are the engine's
//! ([`photocraft_engine::before_after_cmds`]).
//!
//! The old picture is rendered off the UI thread, reduced to what the zoom shows: the whole of it
//! once, and when the view is closer than that, the part in view again in more detail.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use craft::behavior::kurbo::{Point, Rect as Rect64};
use craft::behavior::{CanvasView, Cursor, CursorIcon, CursorPriority, HitLevel, HitPriority, HitShape, Metrics, PartKey, PointerButton, PressPhase, Sense};
use craft::ui::canvas::canvas_space;
use craft::ui::contract::{
    Access, Bind, BindMut, Common, Component, Cx, Edit as _, EditResponse, Focus as _, MeasureCx, Name, Numeric, PaintUi, PartsCx, Pointer as _, Props,
    Remember as _, Role, Show as _,
};
use craft::ui::primitives::{CheckerArea, PaintShape, StrokeWidth};
use craft::ui::runtime::env::Label;
use craft::ui::runtime::focus::KeyUse;
use craft::ui::style::{ComponentStyle, StyleColor, StyleCx};
use egui::{Color32, Pos2, Rect, Vec2};
use photocraft_doc::Document;
use photocraft_engine::before_after_cmds;
use photocraft_engine::display_color::CanvasDisplay;
use photocraft_geom::Rect as DRect;

use crate::PhotocraftApp;

/// The command.
pub(crate) const COMMAND: &str = "view.beforeAfter";
/// The longest side of the whole old picture as it is kept.
const WHOLE_SIDE: u32 = 2048;
/// The detail in view is rendered in steps of this many of its pixels, so a small pan needs nothing new.
const DETAIL_CELL: i32 = 256;

/// The line's place and the old picture as it is drawn.
#[derive(Default)]
pub(crate) struct BeforeAfter {
    /// The line's place, as a share of the document's width; the middle until it is first moved.
    at: Option<f64>,
    /// The old picture covers the canvas while the Quick Compare button is held.
    peek: bool,
    whole: Slot,
    detail: Slot,
}

/// A part of the old picture at a reduction, converted for a display.
#[derive(Clone)]
struct Wanted {
    doc: Arc<Document>,
    display: Option<Arc<CanvasDisplay>>,
    region: DRect,
    /// How many of its pixels make one, along each side.
    k: u32,
}

impl PartialEq for Wanted {
    fn eq(&self, other: &Self) -> bool {
        let display = |w: &Self| w.display.as_ref().map(|d| d.key);
        Arc::ptr_eq(&self.doc, &other.doc) && display(self) == display(other) && (self.region, self.k) == (other.region, other.k)
    }
}

impl Wanted {
    /// Renders it. The flag is whether it is opaque everywhere.
    fn render(&self) -> (egui::ColorImage, bool) {
        let (w, h) = (self.region.width().div_ceil(self.k).max(1), self.region.height().div_ceil(self.k).max(1));
        let buffer = photocraft_compose::render_reduced_rect(&self.doc, self.region, w, h);
        let image = super::display::display_image(self.display.as_deref(), &buffer);
        let opaque = image.pixels.iter().all(|c| c.a() == 255);
        (image, opaque)
    }
}

/// A picture on its way and the last one that came.
#[derive(Default)]
struct Slot {
    coming: Option<(Wanted, Receiver<(egui::ColorImage, bool)>)>,
    shown: Option<(Wanted, egui::TextureHandle, bool)>,
}

impl Slot {
    /// Takes the picture that came, and asks for `wanted` when it is another one. One is rendered at a
    /// time; the last stays until the next came.
    fn update(&mut self, ctx: &egui::Context, wanted: Option<Wanted>) {
        if let Some((asked, rx)) = &self.coming {
            match rx.try_recv() {
                Ok((image, opaque)) => {
                    let options = egui::TextureOptions { magnification: egui::TextureFilter::Nearest, ..egui::TextureOptions::LINEAR };
                    self.shown = Some((asked.clone(), ctx.load_texture("before-after", image, options), opaque));
                    self.coming = None;
                    ctx.request_repaint();
                }
                Err(TryRecvError::Disconnected) => self.coming = None,
                // The render thread can't wake the UI.
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
            }
        }
        let Some(wanted) = wanted else {
            self.shown = None;
            return;
        };
        if self.coming.is_none() && self.shown.as_ref().is_none_or(|(shown, ..)| *shown != wanted) {
            let (tx, rx) = std::sync::mpsc::channel();
            let job = wanted.clone();
            let work = move || drop(tx.send(job.render()));
            #[cfg(target_arch = "wasm32")]
            work();
            #[cfg(not(target_arch = "wasm32"))]
            if std::thread::Builder::new().name("photocraft-before-after".into()).spawn(work).is_err() {
                return;
            }
            self.coming = Some((wanted, rx));
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    /// The picture that came, when it is of `doc`.
    fn of(&self, doc: &Arc<Document>) -> Option<&(Wanted, egui::TextureHandle, bool)> {
        self.shown.as_ref().filter(|(shown, ..)| Arc::ptr_eq(&shown.doc, doc))
    }
}

/// The reduction the whole of a picture of `size` is kept at.
fn whole_reduction(size: (u32, u32)) -> u32 {
    size.0.max(size.1).div_ceil(WHOLE_SIDE).max(1).next_power_of_two()
}

/// The part of a picture of `size` to render in detail and its reduction, when one of its pixels is
/// `scale` screen pixels wide and `seen` of it is in view; `None` where the whole picture is as sharp.
fn detail(size: (u32, u32), scale: f64, seen: Rect64) -> Option<(DRect, u32)> {
    let whole = whole_reduction(size);
    let mut k = 1;
    while k < whole && f64::from(k * 2) * scale <= 1.0 {
        k *= 2;
    }
    let bounds = DRect::new(0, 0, size.0 as i32, size.1 as i32);
    while k < whole {
        let cell = DETAIL_CELL * k as i32;
        let down = |v: f64| ((v / f64::from(cell)).floor() as i32).saturating_mul(cell);
        let up = |v: f64| ((v / f64::from(cell)).ceil() as i32).saturating_mul(cell);
        let region = DRect::new(down(seen.x0), down(seen.y0), up(seen.x1), up(seen.y1)).intersect(&bounds);
        if region.is_empty() {
            return None;
        }
        if region.width().max(region.height()).div_ceil(k) <= super::MAX_TEXTURE {
            return Some((region, k));
        }
        k *= 2;
    }
    None
}

/// How the old picture lies over the document: its size, the document's, and the part of it that shows.
#[derive(Clone, Copy)]
struct Placed {
    old: (f64, f64),
    now: (f64, f64),
    part: [f64; 4],
}

impl Placed {
    fn new(old: &Document, now: &Document) -> Self {
        let size = |d: &Document| (d.size.width.max(1), d.size.height.max(1));
        let float = |(w, h): (u32, u32)| (f64::from(w), f64::from(h));
        Self { old: float(size(old)), now: float(size(now)), part: before_after_cmds::shown_part(size(old), size(now)) }
    }

    /// The document's point over the old picture's `(x, y)`.
    fn to_now(self, x: f64, y: f64) -> Point {
        let [l, t, r, b] = self.part;
        Point::new((x / self.old.0 - l) / (r - l) * self.now.0, (y / self.old.1 - t) / (b - t) * self.now.1)
    }

    /// The old picture's point under the document's `p`.
    fn to_old(self, p: Point) -> Point {
        let [l, t, r, b] = self.part;
        Point::new((p.x / self.now.0 * (r - l) + l) * self.old.0, (p.y / self.now.1 * (b - t) + t) * self.old.1)
    }

    /// The part of the old picture's `region` left of the line at `at`: in document units, and in shares of the region.
    fn quad(self, region: DRect, at: f64) -> Option<(Rect64, Rect)> {
        let a = self.to_now(f64::from(region.x0), f64::from(region.y0));
        let b = self.to_now(f64::from(region.x1), f64::from(region.y1));
        let all = Rect64::new(a.x, a.y, b.x, b.y);
        let shown = all.intersect(Rect64::new(0.0, 0.0, at * self.now.0, self.now.1));
        if shown.width() <= 0.0 || shown.height() <= 0.0 {
            return None;
        }
        let share = |x: f64, y: f64| egui::pos2(((x - all.x0) / all.width()) as f32, ((y - all.y0) / all.height()) as f32);
        Some((shown, Rect::from_min_max(share(shown.x0, shown.y0), share(shown.x1, shown.y1))))
    }
}

/// The line's place as it shows in `view` on a document `width` wide: where it was put, or at the edge of
/// the view it is out of, so it can always be reached.
fn in_view(at: f64, view: &CanvasView, width: f64) -> f64 {
    let seen = view.visible();
    let (from, to) = ((seen.x0 / width).clamp(0.0, 1.0), (seen.x1 / width).clamp(0.0, 1.0));
    // A little inside, where the handle is whole.
    let margin = (to - from) * 0.03;
    let (from, to) = (if from > 0.0 { from + margin } else { from }, if to < 1.0 { to - margin } else { to });
    at.clamp(from, to.max(from))
}

/// Whether the comparison shows on the canvas of document `idx`, and its old picture.
fn shown(app: &PhotocraftApp, idx: usize) -> Option<Arc<Document>> {
    if !(app.ui.view.before_after || app.before_after.peek) || app.session.active_index() != Some(idx) {
        return None;
    }
    before_after_cmds::before(app.session.active()?)
}

/// Whether there is an old picture to compare the active document with, and whether the line shows.
pub(crate) fn offered(app: &PhotocraftApp) -> Option<bool> {
    let st = app.session.active()?;
    before_after_cmds::before(st).map(|_| app.ui.view.before_after)
}

/// Shows the old picture over the whole canvas while `held`.
pub(crate) fn peek(app: &mut PhotocraftApp, ctx: &egui::Context, held: bool) {
    if app.before_after.peek != held {
        app.before_after.peek = held;
        ctx.request_repaint();
    }
}

/// The line's place.
fn end(app: &PhotocraftApp) -> f64 {
    app.before_after.at.unwrap_or(0.5)
}

/// Turns the comparison on or off (`{"on": bool}`, else the other way) and puts the line at `position` (0 to 1).
pub(crate) fn run(app: &mut PhotocraftApp, on: bool, position: Option<f64>) -> Result<serde_json::Value, String> {
    if on {
        let st = app.session.active().ok_or("No document is open")?;
        if before_after_cmds::before(st).is_none() {
            return Err("Choose what to compare with: click the box beside a step in the History panel.".into());
        }
    } else {
        app.before_after = BeforeAfter::default();
    }
    app.ui.view.before_after = on;
    if let Some(at) = position.filter(|v| v.is_finite() && on) {
        app.before_after.at = Some(at.clamp(0.0, 1.0));
    }
    Ok(serde_json::json!({"on": on, "position": app.before_after.at.unwrap_or(0.5)}))
}

/// The line's place while the comparison shows on the active document.
pub(crate) fn position(app: &PhotocraftApp) -> Option<f64> {
    shown(app, app.session.active_index()?).map(|_| app.before_after.at.unwrap_or(0.5))
}

/// Shows the line over the canvas of document `idx`, and moves it.
pub(crate) fn show_line(app: &mut PhotocraftApp, ui: &mut egui::Ui, rect: Rect, idx: usize) {
    let Some(space) = canvas_space(&craft::ui::runtime::env::Env::of(ui).view()) else { return };
    if app.before_after.peek || shown(app, idx).is_none() {
        return;
    }
    let size = app.session.documents()[idx].doc.size;
    let (w, h) = (f64::from(size.width.max(1)), f64::from(size.height.max(1)));
    let mut at = in_view(app.before_after.at.unwrap_or(0.5), &space.view, w);
    let before = at;
    BeforeAfterLine::new(tl!("Before and After"), Bind::bound(&mut at), (w, h)).show_at(ui, rect);
    if at != before {
        app.before_after.at = Some(at);
        ui.ctx().request_repaint();
    }
}

/// The old picture up to the line, for the picture slot of the canvas of document `idx`.
pub(crate) fn picture(app: &mut PhotocraftApp, ctx: &egui::Context, env: &craft::ui::runtime::env::Env, view: &CanvasView, idx: usize) -> Vec<egui::Shape> {
    let Some(old) = shown(app, idx) else { return Vec::new() };
    let now = Arc::clone(&app.session.documents()[idx].doc);
    let placed = Placed::new(&old, &now);
    let at = if app.before_after.peek { 1.0 } else { in_view(end(app), view, placed.now.0) };
    let display = super::display::canvas_display(app, &old, crate::monitor_status::view_display(app, ctx)).0;
    let size = (old.size.width.max(1), old.size.height.max(1));
    let wanted = |region: DRect, k: u32| Wanted { doc: Arc::clone(&old), display: display.clone(), region, k };
    let whole = wanted(DRect::new(0, 0, size.0 as i32, size.1 as i32), whole_reduction(size));
    // How many screen pixels one of the old picture's is wide.
    let step = view.to_screen(placed.to_now(1.0, 0.0)) - view.to_screen(placed.to_now(0.0, 0.0));
    let scale = f64::from(step.length() * ctx.pixels_per_point());
    let seen = view.visible();
    let (a, b) = (placed.to_old(seen.origin()), placed.to_old(Point::new(seen.x1, seen.y1)));
    let seen = Rect64::new(a.x, a.y, b.x, b.y).intersect(Rect64::new(0.0, 0.0, f64::from(size.0), f64::from(size.1)));
    let close = detail(size, scale, seen).map(|(region, k)| wanted(region, k));

    // Its cells are in screen pixels, as the canvas's own are.
    let checker = super::document_display::checkerboard(app).map(|mut checker| {
        checker.size = checker.size.map(|size| size / ctx.pixels_per_point());
        checker
    });
    let slots = &mut app.before_after;
    slots.whole.update(ctx, Some(whole));
    slots.detail.update(ctx, close);
    let close = slots.detail.of(&old);
    let covers = |region: DRect| {
        f64::from(region.x0) <= seen.x0 && f64::from(region.y0) <= seen.y0 && f64::from(region.x1) >= seen.x1 && f64::from(region.y1) >= seen.y1
    };
    let whole = slots.whole.of(&old).filter(|_| close.is_none_or(|(wanted, ..)| !covers(wanted.region)));
    let mut shapes = Vec::new();
    for (wanted, texture, opaque) in whole.into_iter().chain(close) {
        let Some((area, uv)) = placed.quad(wanted.region, at) else { continue };
        let corners = view.quad(area);
        if !opaque {
            shapes.push(match &checker {
                Some(checker) => checker.shape(ctx, &env.tokens, CheckerArea::Quad(corners), corners[0]),
                None => egui::Shape::convex_polygon(corners.to_vec(), Color32::WHITE, egui::Stroke::NONE),
            });
        }
        let mut mesh = egui::Mesh::with_texture(texture.id());
        for (pos, uv) in corners.into_iter().zip([uv.left_top(), uv.right_top(), uv.right_bottom(), uv.left_bottom()]) {
            mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: Color32::WHITE });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        shapes.push(egui::Shape::mesh(mesh));
    }
    shapes
}

/// What the canvas shows of the comparison, for its version (`region_versions::canvas`).
pub(crate) fn canvas_key(app: &PhotocraftApp) -> Option<(u64, usize)> {
    let idx = app.session.active_index()?;
    let old = shown(app, idx)?;
    // Past the far edge, so it is another view than the line put there.
    let at = if app.before_after.peek { 2.0 } else { end(app) };
    Some((at.to_bits(), Arc::as_ptr(&old) as usize))
}

/// The part: the line, with its handle.
const LINE: PartKey = PartKey::new("before-after");
/// The handle's radius, in shares of the reach of a press.
const KNOB: f32 = 0.8;

/// The style of the line: the reach of a press, and the overlay's two colours.
#[derive(Clone, Debug, PartialEq, ComponentStyle)]
#[non_exhaustive]
pub struct BeforeAfterLineStyle {
    #[style(metrics)]
    metrics: Metrics,
    hit: f32,
    stroke: StyleColor,
    halo: StyleColor,
}

/// The line between the old picture and the new one: a level drag moves it, and so do the Left and Right
/// arrow keys, by 1 % of the document (Shift 10 %). The value is its place as a share of the document's width.
#[derive(Component, Props)]
#[component(canvas_control)]
pub struct BeforeAfterLine<'a> {
    #[common]
    common: Common,
    at: Bind<'a, f64>,
    size: (f64, f64),
}

impl<'a> BeforeAfterLine<'a> {
    /// The line named `label` at `at` over a document of `size`.
    pub fn new(label: impl Into<Label>, at: Bind<'a, f64>, size: (f64, f64)) -> Self {
        BeforeAfterLine { common: Common::new(), at, size }.label(label)
    }

    /// The ends of the line in `view`, and the middle of what is in view of it.
    fn ends(&self, view: &CanvasView, at: f64) -> (Pos2, Pos2, Pos2) {
        let x = at * self.size.0;
        let (a, b) = (view.to_screen(Point::new(x, 0.0)), view.to_screen(Point::new(x, self.size.1)));
        let (from, to) = clipped(a, b, view.rect);
        (a, b, from + (to - from) * 0.5)
    }
}

/// The part of the segment from `a` to `b` in `rect`; all of it where it misses the rect.
fn clipped(a: Pos2, b: Pos2, rect: Rect) -> (Pos2, Pos2) {
    let d = b - a;
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for (start, along, lo, hi) in [(a.x, d.x, rect.left(), rect.right()), (a.y, d.y, rect.top(), rect.bottom())] {
        if along.abs() > f32::EPSILON {
            let (p, q) = ((lo - start) / along, (hi - start) / along);
            from = from.max(p.min(q));
            to = to.min(p.max(q));
        }
    }
    if from < to { (a + d * from, a + d * to) } else { (a, b) }
}

/// The place of the line as a share, from the press: how far off the line it was.
#[derive(Clone, Copy, Debug, Default)]
struct Grip(Option<f64>);

impl Component for BeforeAfterLine<'_> {
    const ROLE: Role = Role::GROUP;
    const OVERLAYS: bool = false;
    const KEYS: KeyUse = KeyUse::CANVAS.with_moves();
    type Style = BeforeAfterLineStyle;
    type Output = EditResponse<f64>;

    fn style(cx: &StyleCx<'_>, _: BeforeAfterLineStyleKey) -> BeforeAfterLineStyle {
        BeforeAfterLineStyle {
            metrics: Metrics::new(),
            hit: cx.tokens.size.hit.target,
            stroke: cx.color(cx.tokens.color.overlay.stroke),
            halo: cx.color(cx.tokens.color.overlay.halo),
        }
    }

    fn measure(&mut self, _: &MeasureCx<'_, Self>) -> Vec2 {
        Vec2::ZERO
    }

    fn bind(&mut self) -> Option<BindMut<'_, f64>> {
        Some(self.at.reborrow())
    }

    fn parts(&mut self, _: Rect, cx: &mut PartsCx<'_, Self>) {
        let (Some(space), Some(at)) = (canvas_space(&cx.env), cx.value().copied()) else { return };
        let (_, _, knob) = self.ends(&space.view, at);
        // Only the handle takes a press, so the tools still work right beside the line.
        cx.part(LINE, HitShape::circle(knob, cx.style.hit)).sense(Sense::DRAG | Sense::TAKE_FOCUS).priority(HitPriority::new(HitLevel::Handle, 0)).focusable();
    }

    fn update(&mut self, cx: &mut Cx<'_, Self>) {
        let (Some(space), Some(at)) = (canvas_space(&cx.env), cx.value().copied()) else { return };
        let share = |pos: Pos2| space.view.to_doc(pos).x / self.size.0;
        if let Some(result) = cx.part_if_declared(LINE) {
            let (press, hovered) = (result.press, result.hovered);
            let mut grip = (*cx.press_slot::<Grip>()).unwrap_or_default();
            if hovered {
                cx.cursor(Cursor::System(CursorIcon::ResizeHorizontal), CursorPriority::Part);
            }
            match press.phase {
                PressPhase::Down { start, .. } if start.button == PointerButton::Primary => grip = Grip(Some(at - share(start.origin))),
                PressPhase::DragStart { pos, .. } | PressPhase::Drag { pos, .. } => {
                    if let Some(off) = grip.0 {
                        if matches!(press.phase, PressPhase::DragStart { .. }) {
                            cx.begin();
                        }
                        cx.propose((share(pos) + off).clamp(0.0, 1.0));
                        cx.cursor(Cursor::System(CursorIcon::ResizeHorizontal), CursorPriority::Drag);
                    }
                }
                PressPhase::Release { pos, click, .. } => {
                    if let Some(off) = grip.0.filter(|_| !click) {
                        cx.propose((share(pos) + off).clamp(0.0, 1.0));
                        cx.commit();
                    }
                    grip = Grip(None);
                }
                PressPhase::Cancel { .. } => grip = Grip(None),
                _ => {}
            }
            *cx.press_slot::<Grip>() = Some(grip);
        }
        if let Some((direction, mods)) = cx.intents().take_nudge() {
            let step = if mods.shift { 0.1 } else { 0.01 };
            let along = space.view.unmap_vec(direction).x;
            let next = if along.abs() < f64::EPSILON { at } else { (at + step * along.signum()).clamp(0.0, 1.0) };
            if next != at {
                cx.set(next);
            }
        }
    }

    fn access(&self, access: &mut Access, cx: &Cx<'_, Self>) {
        let Some(at) = cx.value().copied() else { return };
        let node = access.node(LINE, Role::SLIDER);
        node.name = Name::Text(tl!("Before and After").to_string());
        node.numeric = Some(Numeric::new(at * 100.0, 0.0..=100.0).step(1.0));
    }

    fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
        let (Some(space), Some(at)) = (canvas_space(&cx.env), cx.value().copied()) else { return };
        let style = &cx.style;
        let (a, b, knob) = self.ends(&space.view, at);
        let radius = style.hit * KNOB;
        // Along the line, and across it.
        let along = (b - a).normalized();
        let across = Vec2::new(along.y, -along.x);
        let point = |x: f32, y: f32| knob + (across * x + along * y) * radius;
        let draw = ui.draw();
        draw.clipped(cx.rect, |draw| {
            let line = PaintShape::Path(vec![a, b]);
            draw.stroke(&line, StrokeWidth::Thick, style.halo);
            draw.stroke(&line, StrokeWidth::Hairline, style.stroke);
            let disc = PaintShape::Circle(knob, radius);
            draw.fill(&disc, style.stroke);
            draw.stroke(&disc, StrokeWidth::Hairline, style.halo);
            for side in [-1.0, 1.0] {
                let head = vec![point(side * 0.62, 0.0), point(side * 0.24, -0.34), point(side * 0.24, 0.34)];
                draw.fill(&PaintShape::Polygon(head), style.halo);
            }
        });
    }

    fn finish(self, cx: Cx<'_, Self>) -> EditResponse<f64> {
        cx.edit_response()
    }
}

#[cfg(test)]
#[path = "before_after_tests.rs"]
mod tests;
