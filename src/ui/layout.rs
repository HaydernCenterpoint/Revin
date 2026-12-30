use super::*;
use crate::theme;
#[derive(Clone)]
pub struct Painter {
    pub(super) ctx: Context,
    pub(super) layer: LayerId,
    pub(super) clip: Rect,
    pub(super) opacity: f32,
}
impl Painter {
    pub(crate) fn context(&self) -> &Context {
        &self.ctx
    }

    pub(crate) fn visible_ink(&self, bounds: Rect, ink: Color32) -> Option<Color32> {
        let ink = ink.gamma_multiply(self.opacity);
        (ink.a() > 0 && self.clip.intersects(bounds)).then_some(ink)
    }

    pub fn pixels_per_point(&self) -> f32 {
        self.ctx.pixels_per_point()
    }
    pub fn extend(&self, shapes: impl IntoIterator<Item = Shape>) {
        for shape in shapes {
            self.add(shape);
        }
    }
    pub fn pointer_hover_pos(&self) -> Option<Pos2> {
        self.ctx.pointer_hover_pos()
    }
    pub fn with_clip_rect(&self, r: Rect) -> Self {
        Self {
            clip: self.clip.intersect(r),
            ..self.clone()
        }
    }
    pub fn add(&self, shape: impl Into<Shape>) {
        let mut shape = shape.into();
        if self.opacity <= 0. || !self.clip.intersects(shape.visual_bounding_rect()) {
            return;
        }
        if self.opacity < 1. {
            match &mut shape {
                Shape::Text(t) => t.opacity_factor *= self.opacity,
                _ => {
                    let opacity = self.opacity;
                    epaint::shape_transform::adjust_colors(&mut shape, move |c| {
                        *c = c.gamma_multiply(opacity)
                    })
                }
            }
        }
        let mut s = self.ctx.0.scene.lock();
        let mut item = ClippedShape::new(self.clip, shape);
        if let Some(t) = s.transforms.get(&self.layer) {
            item.transform_after_tessellation = *t;
        }
        s.shapes(self.layer).push(item);
    }
    pub fn rect_filled(&self, r: Rect, radius: impl Into<CornerRadius>, color: Color32) {
        if r.is_positive() && color != Color32::TRANSPARENT {
            let radius = crate::appearance::corners(r, radius.into());
            self.add(Shape::rect_filled(r, radius, color))
        }
    }
    pub fn rect_stroke(
        &self,
        r: Rect,
        radius: impl Into<CornerRadius>,
        stroke: impl Into<Stroke>,
        kind: StrokeKind,
    ) {
        let radius = crate::appearance::corners(r, radius.into());
        self.add(Shape::rect_stroke(r, radius, stroke, kind))
    }
    pub fn line_segment(&self, p: [Pos2; 2], s: impl Into<Stroke>) {
        self.add(Shape::line_segment(p, s))
    }
    pub fn hline(&self, x: impl Into<Rangef>, y: f32, s: impl Into<Stroke>) {
        self.add(Shape::hline(x, y, s))
    }
    pub fn vline(&self, x: f32, y: impl Into<Rangef>, s: impl Into<Stroke>) {
        self.add(Shape::vline(x, y, s))
    }
    pub fn circle_filled(&self, c: Pos2, r: f32, color: Color32) {
        self.add(Shape::circle_filled(c, r, color))
    }
    pub fn circle_stroke(&self, c: Pos2, r: f32, s: impl Into<Stroke>) {
        self.add(Shape::circle_stroke(c, r, s))
    }
    pub fn image(&self, id: TextureId, r: Rect, uv: Rect, tint: Color32) {
        self.add(Shape::image(id, r, uv, tint))
    }
    pub fn layout_job(&self, j: text::LayoutJob) -> Arc<Galley> {
        self.ctx.fonts_mut(|f| f.layout_job(j))
    }
    pub fn layout(&self, s: String, font: FontId, color: Color32, w: f32) -> Arc<Galley> {
        self.ctx.fonts_mut(|f| f.layout(s, font, color, w))
    }
    pub fn layout_no_wrap(&self, s: String, font: FontId, color: Color32) -> Arc<Galley> {
        self.layout(s, font, color, f32::INFINITY)
    }
    pub fn galley(&self, p: Pos2, g: Arc<Galley>, color: Color32) {
        self.add(Shape::galley(p, g, color))
    }
    pub fn text(
        &self,
        pos: Pos2,
        align: Align2,
        s: impl ToString,
        font: FontId,
        color: Color32,
    ) -> Rect {
        let g = self.layout_no_wrap(s.to_string(), font, color);
        let r = align.anchor_size(pos, g.size());
        self.galley(r.min, g, color);
        r
    }
}
#[derive(Clone, Copy, Default)]
pub struct Sense {
    pub(super) click: bool,
    pub(super) drag: bool,
}
impl Sense {
    pub const CLICK: Self = Self {
        click: true,
        drag: false,
    };
    pub fn hover() -> Self {
        Self::default()
    }
    pub fn click() -> Self {
        Self::CLICK
    }
    pub fn drag() -> Self {
        Self {
            drag: true,
            click: false,
        }
    }
    pub fn click_and_drag() -> Self {
        Self {
            drag: true,
            click: true,
        }
    }
}
#[derive(Clone)]
pub struct Response {
    pub ctx: Context,
    pub id: Id,
    pub rect: Rect,
    pub interact_rect: Rect,
    pub layer_id: LayerId,
    pub(crate) hover: bool,
    pub(crate) clicked: bool,
    pub(crate) changed: bool,
    pub(crate) dragging: bool,
    pub(crate) stopped: bool,
}
impl Response {
    pub fn clicked(&self) -> bool {
        self.clicked
    }
    pub fn double_clicked(&self) -> bool {
        self.clicked && self.ctx.input(|i| i.pointer.double)
    }
    pub fn hovered(&self) -> bool {
        self.hover
    }
    pub fn contains_pointer(&self) -> bool {
        self.hover
    }
    pub fn changed(&self) -> bool {
        self.changed
    }
    pub fn dragged(&self) -> bool {
        self.dragging
    }
    pub fn drag_delta(&self) -> Vec2 {
        self.ctx.input(|i| i.pointer.delta())
    }
    pub fn drag_started_by(&self, b: PointerButton) -> bool {
        self.dragging && b == PointerButton::Primary && self.ctx.input(|i| i.pointer.drag_started)
    }
    pub fn drag_stopped(&self) -> bool {
        self.stopped
    }
    pub fn interact_pointer_pos(&self) -> Option<Pos2> {
        self.ctx.pointer_hover_pos()
    }
    pub fn hover_pos(&self) -> Option<Pos2> {
        self.ctx.pointer_hover_pos().filter(|_| self.hover)
    }
    pub fn request_focus(&self) {
        self.ctx.memory_mut(|m| m.request_focus(self.id))
    }
    pub fn has_focus(&self) -> bool {
        self.ctx.memory(|m| m.has_focus(self.id))
    }
    /// Whether the user left the field, or finished it with Enter. The keyboard stays there then.
    pub fn lost_focus(&self) -> bool {
        self.ctx
            .memory(|m| m.last_focus == Some(self.id) && !m.has_focus(self.id))
            || self.has_focus() && self.ctx.input(|i| i.key_pressed(Key::Enter))
    }
    pub fn on_hover_cursor(self, c: CursorIcon) -> Self {
        if self.hover {
            self.ctx.set_cursor_icon(c);
        }
        self
    }
    pub fn scroll_to_me(&self, align: Option<Align>) {
        self.ctx
            .memory_mut(|m| m.scroll_to = Some((self.rect, align)))
    }
}
impl Context {
    #[cfg(test)]
    pub fn read_response(&self, id: Id) -> Option<Response> {
        let r = *self.0.scene.lock().hits.get(&id)?;
        Some(
            Ui::root(self.clone(), self.content_rect(), LayerId::default()).interact(
                r,
                id,
                Sense::hover(),
            ),
        )
    }
}
pub struct InnerResponse<T> {
    pub inner: T,
    pub response: Response,
}
#[derive(Clone, Copy)]
pub struct ScrollStyle {
    pub handle_min_length: f32,
    pub bar_outer_margin: f32,
    pub dormant_handle_opacity: f32,
    pub bar_width: f32,
    pub floating_width: f32,
    pub floating_allocated_width: f32,
}
#[derive(Clone, Copy)]
pub struct Spacing {
    pub item_spacing: Vec2,
    pub button_padding: Vec2,
    pub interact_size: Vec2,
    pub icon_width: f32,
    pub scroll: ScrollStyle,
}
#[derive(Clone, Copy)]
pub struct Style {
    pub spacing: Spacing,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            spacing: Spacing {
                item_spacing: vec2(8., 6.),
                button_padding: vec2(10., 5.),
                interact_size: vec2(32., 24.),
                icon_width: 16.,
                scroll: ScrollStyle {
                    handle_min_length: 24.,
                    bar_outer_margin: 5.,
                    dormant_handle_opacity: if theme::high_contrast() { 0.7 } else { 0.36 },
                    bar_width: 10.,
                    floating_width: 5.,
                    floating_allocated_width: 0.,
                },
            },
        }
    }
}
#[derive(Clone, Copy)]
pub struct Layout {
    pub(super) row: bool,
    reverse: bool,
    align: Align,
    wrap: bool,
}
impl Layout {
    pub fn top_down(align: Align) -> Self {
        Self {
            row: false,
            reverse: false,
            align,
            wrap: false,
        }
    }
    pub fn right_to_left(align: Align) -> Self {
        Self {
            row: true,
            reverse: true,
            align,
            wrap: false,
        }
    }
}
#[derive(Default)]
pub struct UiBuilder {
    salt: Option<Id>,
    rect: Option<Rect>,
}
impl UiBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.salt = Some(Id::unique(s));
        self
    }
    pub fn max_rect(mut self, r: Rect) -> Self {
        self.rect = Some(r);
        self
    }
}
pub struct Ui {
    pub(super) painter: Painter,
    pub(super) id: Id,
    seq: usize,
    pub(super) bounds: Rect,
    pub(super) used: Rect,
    pub(super) pos: Pos2,
    style: Style,
    pub(super) layout: Layout,
    pub(super) enabled: bool,
    pub(super) grid: Option<(usize, usize)>,
    pub(super) scroll_delta: Vec2,
}
impl Ui {
    pub(super) fn root(ctx: Context, r: Rect, layer: LayerId) -> Self {
        let mut painter = ctx.layer_painter(layer);
        painter.clip = r;
        Self {
            painter,
            id: layer.id,
            seq: 0,
            bounds: r,
            used: Rect::NOTHING,
            pos: r.min,
            style: Style::default(),
            layout: Layout::top_down(Align::Min),
            enabled: true,
            grid: None,
            scroll_delta: Vec2::ZERO,
        }
    }
    pub fn ctx(&self) -> &Context {
        &self.painter.ctx
    }
    pub fn painter(&self) -> &Painter {
        &self.painter
    }
    pub fn layer_id(&self) -> LayerId {
        self.painter.layer
    }
    pub fn scope_id(&self) -> Id {
        self.id
    }
    pub fn next_auto_id(&self) -> Id {
        self.id.with(self.seq)
    }
    pub(super) fn auto(&mut self) -> Id {
        let id = self.next_auto_id();
        self.seq += 1;
        id
    }
    pub fn skip_ahead_auto_ids(&mut self, n: usize) {
        self.seq += n;
    }
    pub fn make_persistent_id(&self, s: impl Hash) -> Id {
        self.id.with(s)
    }
    pub fn style(&self) -> &Style {
        &self.style
    }
    pub fn spacing(&self) -> &Spacing {
        &self.style.spacing
    }
    pub fn spacing_mut(&mut self) -> &mut Spacing {
        &mut self.style.spacing
    }
    pub fn fonts_mut<R>(&self, f: impl FnOnce(&mut FontsView<'_>) -> R) -> R {
        self.ctx().fonts_mut(f)
    }
    pub fn input<R>(&self, f: impl FnOnce(&Input) -> R) -> R {
        self.ctx().input(f)
    }
    pub fn input_mut<R>(&self, f: impl FnOnce(&mut Input) -> R) -> R {
        self.ctx().input_mut(f)
    }
    pub fn data<R>(&self, f: impl FnOnce(&Data) -> R) -> R {
        self.ctx().data(f)
    }
    pub fn data_mut<R>(&self, f: impl FnOnce(&mut Data) -> R) -> R {
        self.ctx().data_mut(f)
    }
    pub fn memory<R>(&self, f: impl FnOnce(&Memory) -> R) -> R {
        self.ctx().memory(f)
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
    pub fn disable(&mut self) {
        self.enabled = false;
        self.multiply_opacity(0.5);
    }
    pub fn opacity(&self) -> f32 {
        self.painter.opacity
    }
    pub fn set_opacity(&mut self, o: f32) {
        self.painter.opacity = o.clamp(0., 1.)
    }
    pub fn multiply_opacity(&mut self, o: f32) {
        self.set_opacity(self.opacity() * o)
    }
    pub fn pixels_per_point(&self) -> f32 {
        self.ctx().pixels_per_point()
    }
    pub fn clip_rect(&self) -> Rect {
        self.painter.clip
    }
    pub fn set_clip_rect(&mut self, r: Rect) {
        self.painter.clip = r
    }
    pub fn shrink_clip_rect(&mut self, r: Rect) {
        self.painter.clip = self.painter.clip.intersect(r)
    }
    pub fn is_rect_visible(&self, r: Rect) -> bool {
        self.clip_rect().intersects(r) && self.opacity() > 0.
    }
    pub fn rect_contains_pointer(&self, r: Rect) -> bool {
        self.ctx()
            .pointer_hover_pos()
            .is_some_and(|p| r.intersect(self.clip_rect()).contains(p))
            && self.ctx().memory(|m| {
                m.blocked
                    .is_none_or(|l| l == self.layer_id() || self.layer_id().order > l.order)
            })
    }
    pub fn interact(&self, r: Rect, id: Id, s: Sense) -> Response {
        let ctx = self.ctx();
        let hit = r.intersect(self.clip_rect());
        let hover = self.enabled && self.rect_contains_pointer(r);
        let captured = s.drag && {
            let pressed = ctx.input(|i| {
                i.pointer.pressed && i.pointer.start.is_some_and(|p| hit.contains(p))
            });
            ctx.memory_mut(|m| {
                if pressed {
                    m.captured.insert(id);
                }
                m.captured.contains(&id)
            })
        };
        let (clicked, dragging, stopped) = ctx.input(|i| {
            let p = &i.pointer;
            let started = p.start.is_some_and(|p| hit.contains(p));
            let drag_active = p.dragging || (!s.click && p.down);
            let drag_ended = p.was_dragging || !s.click;
            (
                s.click
                    && self.enabled
                    && ((hover && started && p.released && !p.was_dragging)
                        || i.events.contains(&Event::Activate(id))),
                captured && self.enabled && drag_active && p.down,
                captured && self.enabled && drag_ended && p.released,
            )
        });
        if s.click || s.drag {
            ctx.0.scene.lock().hits.insert(id, hit);
        }
        Response {
            ctx: ctx.clone(),
            id,
            rect: r,
            interact_rect: hit,
            layer_id: self.layer_id(),
            hover,
            clicked,
            dragging,
            stopped,
            changed: false,
        }
    }
    pub fn close(&self) {
        self.ctx().memory_mut(|m| m.close = true);
        self.ctx().request_repaint();
    }
    pub fn new_child(&mut self, b: UiBuilder) -> Ui {
        let r = b.rect.unwrap_or_else(|| self.available_rect_before_wrap());
        let id = b
            .salt
            .map(|s| self.id.with(s))
            .unwrap_or_else(|| self.auto());
        let mut u = Self::root(self.ctx().clone(), r, self.layer_id());
        u.painter = self.painter.clone();
        u.style = self.style;
        u.id = id;
        u.enabled = self.enabled;
        u
    }
    pub fn max_rect(&self) -> Rect {
        self.bounds
    }
    pub fn min_rect(&self) -> Rect {
        if self.used == Rect::NOTHING {
            Rect::from_min_size(self.bounds.min, Vec2::ZERO)
        } else {
            self.used
        }
    }
    pub fn min_size(&self) -> Vec2 {
        self.min_rect().size()
    }
    pub fn next_widget_position(&self) -> Pos2 {
        self.pos
    }
    pub fn cursor(&self) -> Rect {
        self.available_rect_before_wrap()
    }
    pub fn available_rect_before_wrap(&self) -> Rect {
        let mut r = self.bounds;
        if self.layout.reverse {
            r.max.x = self.pos.x;
        } else {
            r.min.x = self.pos.x;
        }
        r.min.y = self.pos.y;
        r.max = r.max.max(r.min);
        r
    }
    pub fn available_width(&self) -> f32 {
        self.available_rect_before_wrap().width()
    }
    pub fn available_height(&self) -> f32 {
        self.available_rect_before_wrap().height()
    }
    pub fn set_max_width(&mut self, w: f32) {
        self.bounds.max.x = self.bounds.min.x + w.max(0.);
    }
    pub fn set_min_width(&mut self, w: f32) {
        self.used = self
            .used
            .union(Rect::from_min_size(self.bounds.min, vec2(w, 0.)));
    }
    pub fn set_width(&mut self, w: f32) {
        self.set_max_width(w);
        self.set_min_width(w)
    }
    pub fn set_min_height(&mut self, h: f32) {
        self.used = self
            .used
            .union(Rect::from_min_size(self.bounds.min, vec2(0., h)));
    }
    pub fn add_space(&mut self, d: f32) {
        if self.layout.row {
            self.pos.x += if self.layout.reverse { -d } else { d };
        } else {
            self.pos.y += d;
        }
        self.used.extend_with(self.pos);
    }
    pub fn end_row(&mut self) {
        self.pos = pos2(
            self.bounds.left(),
            self.used.bottom().max(self.pos.y) + self.spacing().item_spacing.y,
        );
        if let Some(g) = &mut self.grid {
            g.1 = 0;
        }
    }
    pub(super) fn next_rect(&mut self, mut size: Vec2) -> Rect {
        if !size.x.is_finite() {
            size.x = self.available_width();
        }
        if !size.y.is_finite() {
            size.y = self.available_height();
        }
        if self.layout.wrap && size.x > self.available_width() && self.pos.x > self.bounds.left() {
            self.end_row();
        }
        let mut origin = self.pos;
        if self.layout.reverse {
            origin.x -= size.x;
        }
        if !self.layout.row {
            origin.x += (self.available_width() - size.x).max(0.) * self.layout.align.to_factor();
        } else {
            origin.y += (self.available_height().min(self.spacing().interact_size.y) - size.y)
                .max(0.)
                * self.layout.align.to_factor();
        }
        Rect::from_min_size(origin, size.max(Vec2::ZERO))
    }
    pub(super) fn advance(&mut self, r: Rect) {
        self.used = self.used.union(r);
        let gap = self.spacing().item_spacing;
        if let Some((cols, ix)) = &mut self.grid {
            *ix += 1;
            self.pos.x =
                self.bounds.min.x + (self.bounds.width() + gap.x) * *ix as f32 / *cols as f32;
        } else if self.layout.row {
            self.pos.x = if self.layout.reverse {
                r.left() - gap.x
            } else {
                r.right() + gap.x
            };
        } else {
            self.pos.y = r.bottom() + gap.y;
        }
    }
    pub fn allocate_exact_size(&mut self, size: Vec2, s: Sense) -> (Rect, Response) {
        let r = self.next_rect(size);
        (r, self.allocate_rect(r, s))
    }
    pub fn allocate_rect(&mut self, r: Rect, s: Sense) -> Response {
        self.advance(r);
        let id = self.auto();
        self.interact(r, id, s)
    }
    pub fn scroll_to_rect(&self, r: Rect, align: Option<Align>) {
        self.ctx().memory_mut(|m| m.scroll_to = Some((r, align)));
    }
    pub fn scope_builder<R>(
        &mut self,
        b: UiBuilder,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let mut child = self.new_child(b);
        let inner = f(&mut child);
        let rect = child.min_rect();
        self.advance(rect);
        InnerResponse {
            inner,
            response: self.interact(rect, child.id, Sense::hover()),
        }
    }
    pub fn scope<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let layout = self.layout;
        self.scope_builder(UiBuilder::new(), |u| {
            u.layout = layout;
            if layout.reverse {
                u.pos.x = u.bounds.right();
            }
            f(u)
        })
    }
    pub fn push_id<R>(&mut self, s: impl Hash, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.scope_builder(UiBuilder::new().id_salt(s), f)
    }
    pub fn with_layout<R>(&mut self, l: Layout, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.scope_builder(UiBuilder::new(), |u| {
            u.layout = l;
            if l.reverse {
                u.pos.x = u.bounds.right();
            }
            f(u)
        })
    }
    pub fn horizontal<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.with_layout(
            Layout {
                reverse: false,
                ..Layout::right_to_left(Align::Center)
            },
            f,
        )
    }
    pub fn horizontal_top<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.with_layout(
            Layout {
                reverse: false,
                ..Layout::right_to_left(Align::Min)
            },
            f,
        )
    }
    pub fn horizontal_wrapped<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.with_layout(
            Layout {
                reverse: false,
                wrap: true,
                ..Layout::right_to_left(Align::Center)
            },
            f,
        )
    }
    pub fn vertical<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.with_layout(Layout::top_down(Align::Min), f)
    }
    pub fn vertical_centered<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.with_layout(Layout::top_down(Align::Center), f)
    }
    pub fn centered_and_justified<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let r = self.available_rect_before_wrap();
        self.vertical_centered(|u| {
            u.add_space((r.height() - 24.).max(0.) * 0.5);
            f(u)
        })
    }
    pub fn indent<R>(&mut self, id: impl Hash, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let mut r = self.available_rect_before_wrap();
        r.min.x += 18.;
        self.scope_builder(UiBuilder::new().id_salt(id).max_rect(r), f)
    }
    pub fn allocate_ui<R>(&mut self, size: Vec2, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.allocate_ui_with_layout(size, Layout::top_down(Align::Min), f)
    }
    pub fn allocate_ui_with_layout<R>(
        &mut self,
        size: Vec2,
        l: Layout,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let r = self.next_rect(size);
        self.scope_builder(UiBuilder::new().max_rect(r), |u| {
            u.layout = l;
            u.used = r;
            f(u)
        })
    }
    pub fn add_enabled_ui<R>(
        &mut self,
        enabled: bool,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.scope(|u| {
            if !enabled {
                u.disable();
            }
            f(u)
        })
    }
    pub fn columns<R>(&mut self, n: usize, f: impl FnOnce(&mut [Ui]) -> R) -> R {
        let gap = self.spacing().item_spacing.x;
        let w = (self.available_width() + gap) / n as f32 - gap;
        let mut cols: Vec<_> = (0..n)
            .map(|i| {
                let r = Rect::from_min_size(
                    self.pos + vec2(i as f32 * (w + gap), 0.),
                    vec2(w, self.available_height()),
                );
                self.new_child(UiBuilder::new().max_rect(r))
            })
            .collect();
        let result = f(&mut cols);
        self.advance(
            cols.iter()
                .fold(Rect::NOTHING, |r, u| r.union(u.min_rect())),
        );
        result
    }
}
