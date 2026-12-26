use super::*;
use crate::theme;
#[derive(Clone, Copy)]
pub struct Frame {
    fill: Color32,
    stroke: Stroke,
    radius: CornerRadius,
    pub(super) margin: Margin,
    shadow: Shadow,
}
impl Frame {
    pub const NONE: Self = Self {
        fill: Color32::TRANSPARENT,
        stroke: Stroke::NONE,
        radius: CornerRadius::ZERO,
        margin: Margin::ZERO,
        shadow: Shadow::NONE,
    };
    pub fn new() -> Self {
        Self::NONE
    }
    pub fn popup(_: &Style) -> Self {
        Self::new()
            .fill(theme::surface())
            .stroke(Stroke::new(1., theme::border()))
            .corner_radius(10)
            .inner_margin(7)
            .shadow(Shadow {
                offset: [0, 5],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(55),
            })
    }
    pub fn fill(mut self, c: Color32) -> Self {
        self.fill = c;
        self
    }
    pub fn stroke(mut self, s: impl Into<Stroke>) -> Self {
        self.stroke = s.into();
        self
    }
    pub fn corner_radius(mut self, r: impl Into<CornerRadius>) -> Self {
        self.radius = r.into();
        self
    }
    pub fn inner_margin(mut self, m: impl Into<Margin>) -> Self {
        self.margin = m.into();
        self
    }
    pub fn shadow(mut self, s: Shadow) -> Self {
        self.shadow = s;
        self
    }
    pub(super) fn paint(&self, p: &Painter, r: Rect) {
        if self.shadow.color != Color32::TRANSPARENT {
            let shadow = self.shadow;
            for step in 0..5 {
                let d = shadow.spread as f32 + step as f32 * shadow.blur as f32 / 10.;
                p.rect_filled(
                    r.translate(vec2(shadow.offset[0] as f32, shadow.offset[1] as f32))
                        .expand(d),
                    self.radius,
                    shadow.color.gamma_multiply(0.2),
                );
            }
        }
        p.rect_filled(r, self.radius, self.fill);
        if !self.stroke.is_empty() {
            p.rect_stroke(r, self.radius, self.stroke, StrokeKind::Inside);
        }
    }
    pub fn show<R>(self, ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let layer = ui.layer_id();
        let start = ui.ctx().0.scene.lock().shapes(layer).len();
        let r = ui.available_rect_before_wrap() - self.margin;
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let inner = f(&mut u);
        let r = u.min_rect() + self.margin;
        let end = ui.ctx().0.scene.lock().shapes(layer).len();
        self.paint(u.painter(), r);
        let mut scene = ui.ctx().0.scene.lock();
        scene.shapes(layer)[start..].rotate_left(end - start);
        drop(scene);
        ui.advance(r);
        let response = ui.interact(r, u.id, Sense::hover());
        InnerResponse { inner, response }
    }
}
pub mod scroll_area {
    pub enum ScrollBarVisibility {
        AlwaysHidden,
    }
}
#[derive(Default, Clone, Copy)]
struct ScrollState {
    /// Distance the wheel still has to travel.
    glide: Vec2,
    offset: Vec2,
    max: Vec2,
    /// On the way to the end of content that grew.
    follow: bool,
}
pub struct ScrollArea {
    axes: [bool; 2],
    salt: Option<Id>,
    max_h: f32,
    min_h: f32,
    auto: [bool; 2],
    bottom: bool,
    offset: Option<f32>,
    margin: Margin,
    hide: bool,
}
impl ScrollArea {
    pub fn both() -> Self {
        Self {
            axes: [true, true],
            salt: None,
            max_h: f32::INFINITY,
            min_h: 0.,
            auto: [true, true],
            bottom: false,
            offset: None,
            margin: Margin::ZERO,
            hide: false,
        }
    }
    pub fn vertical() -> Self {
        Self {
            axes: [false, true],
            ..Self::both()
        }
    }
    pub fn horizontal() -> Self {
        Self {
            axes: [true, false],
            ..Self::both()
        }
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.salt = Some(Id::unique(s));
        self
    }
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_h = h;
        self
    }
    pub fn min_scrolled_height(mut self, h: f32) -> Self {
        self.min_h = h;
        self
    }
    pub fn auto_shrink(mut self, b: [bool; 2]) -> Self {
        self.auto = b;
        self
    }
    pub fn stick_to_bottom(mut self, b: bool) -> Self {
        self.bottom = b;
        self
    }
    pub fn vertical_scroll_offset(mut self, y: f32) -> Self {
        self.offset = Some(y);
        self
    }
    pub fn content_margin(mut self, m: Margin) -> Self {
        self.margin = m;
        self
    }
    pub fn scroll_bar_visibility(mut self, _: scroll_area::ScrollBarVisibility) -> Self {
        self.hide = true;
        self
    }
    pub fn show_rows<R>(
        self,
        ui: &mut Ui,
        h: f32,
        n: usize,
        f: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R,
    ) -> InnerResponse<R> {
        self.show(ui, |ui| {
            let step = h + ui.spacing().item_spacing.y;
            let y = ui.pos.y;
            let start = (((ui.clip_rect().top() - y) / step).floor().max(0.) as usize).min(n);
            let end = ((((ui.clip_rect().bottom() - y) / step).ceil().max(0.) as usize) + 1)
                .min(n)
                .max(start);
            ui.add_space(step * start as f32);
            ui.skip_ahead_auto_ids(start);
            let result = f(ui, start..end);
            ui.set_min_height(step * n as f32);
            result
        })
    }
    pub fn show<R>(self, ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let id = self
            .salt
            .map(|s| ui.scope_id().with(s))
            .unwrap_or_else(|| ui.auto())
            .with("scroll");
        let mut view = ui.available_rect_before_wrap();
        view.max.y = view.top() + view.height().min(self.max_h).max(self.min_h);
        let mut state = ui.data(|d| d.get_temp::<ScrollState>(id).unwrap_or_default());
        if let Some(y) = self.offset {
            state.glide.y = 0.;
            state.offset.y = y;
            state.follow = false;
        }
        let stick = self.bottom && (state.follow || (state.max.y - state.offset.y).abs() < 2.);
        state.follow = false;
        let last = state.offset;
        let bars = ui.spacing().scroll;
        let mut r = view.translate(-last) - self.margin;
        if self.axes[1] {
            r.max.x -= bars.floating_allocated_width;
        }
        if self.axes[0] {
            r.max.y -= bars.floating_allocated_width;
        }
        let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(r));
        child.shrink_clip_rect(view);
        let inner = f(&mut child);
        let content = (child.min_rect().max - r.min).max(Vec2::ZERO)
            + self.margin.sum()
            + vec2(
                if self.axes[1] {
                    bars.floating_allocated_width
                } else {
                    0.
                },
                if self.axes[0] {
                    bars.floating_allocated_width
                } else {
                    0.
                },
            );
        let hovered = ui.rect_contains_pointer(view);
        let reveal = ui.ctx().memory_mut(|m| m.scroll_to.take());
        for axis in 0..2 {
            let size = content[axis];
            if self.auto[axis] {
                view.max[axis] = view.max[axis].min(view.min[axis] + size);
            } else if !self.axes[axis] {
                view.max[axis] = view.min[axis] + size.max(view.size()[axis]);
            }
            if !self.axes[axis] {
                continue;
            }
            let extent = view.size()[axis].max(0.);
            let max = (size - extent).max(0.);
            let grew = state.max[axis] != max;
            state.max[axis] = max;
            if axis == 1 && stick {
                // New lines push the text up evenly. Larger jumps are other content.
                const LINES: f32 = 140.;
                let left = max - state.offset.y;
                let still = crate::appearance::motion_scale() <= 0. || grew && left > LINES;
                if left <= 0.5 || still || left > LINES * 3. {
                    state.offset.y = max;
                } else {
                    let dt = ui.input(|i| i.stable_dt).clamp(0.004, 0.05);
                    state.offset.y += (left * (1. - (-dt * 16.).exp())).max(0.3).min(left);
                    state.follow = true;
                    ui.ctx().request_repaint();
                }
            }
            state.offset[axis] -= child.scroll_delta[axis];
            if child.scroll_delta[axis] != 0. || reveal.is_some() {
                state.follow = false;
            }
            if hovered && max > 0. {
                ui.input_mut(|input| {
                    let src = if axis == 0 && !self.axes[1] && input.scroll.x == 0. {
                        1
                    } else {
                        axis
                    };
                    let delta = input.scroll[src];
                    let old = state.offset[axis];
                    let goal = (old + state.glide[axis] - delta).clamp(0., max);
                    if goal != (old + state.glide[axis]).clamp(0., max) {
                        input.scroll[src] = 0.;
                        if axis == 1 && delta > 0. {
                            state.follow = false;
                        }
                        // A wheel notch glides. Touchpad deltas are already smooth.
                        if delta.abs() >= 24. {
                            state.glide[axis] = goal - old;
                        } else {
                            state.glide[axis] = 0.;
                            state.offset[axis] = goal;
                        }
                    }
                });
            }
            if state.glide[axis] != 0. {
                let dt = ui.input(|i| i.stable_dt).clamp(0.004, 0.05);
                let step = if state.glide[axis].abs() < 0.5 {
                    state.glide[axis]
                } else {
                    state.glide[axis] * (1. - (-dt * 20.).exp())
                };
                state.offset[axis] += step;
                state.glide[axis] -= step;
                ui.ctx().request_repaint();
            }
            if let Some((target, align)) = reveal {
                let delta = if let Some(a) = align {
                    let k = a.to_factor();
                    target.min[axis] - view.min[axis] + (target.size()[axis] - extent) * k
                } else {
                    (target.min[axis] - view.min[axis]).min(0.)
                        + (target.max[axis] - view.max[axis]).max(0.)
                };
                state.offset[axis] += delta;
            }
            // Lists scroll without a bar. Code keeps one, since lines run off both edges.
            let bar = self.axes == [true, true] || theme::high_contrast();
            if max > 0. && extent > 2. && bar && !self.hide {
                let other = 1 - axis;
                let len = (extent * extent / size)
                    .max(bars.handle_min_length)
                    .min(extent * 0.95);
                let travel = extent - len;
                let mut bar = view;
                bar.max[other] -= bars.bar_outer_margin;
                bar.min[other] = bar.max[other] - bars.floating_width;
                bar.min[axis] += travel * (state.offset[axis] / max).clamp(0., 1.);
                bar.max[axis] = bar.min[axis] + len;
                let resp = ui.interact(bar.expand(2.), id.with(axis), Sense::drag());
                if resp.dragged() {
                    state.follow = false;
                    state.glide = Vec2::ZERO;
                    state.offset[axis] += resp.drag_delta()[axis] * max / travel;
                }
                let opacity = if resp.dragged() || resp.hovered() {
                    0.86
                } else if hovered {
                    0.6
                } else {
                    bars.dormant_handle_opacity
                };
                ui.painter()
                    .rect_filled(bar, 4, theme::sub().gamma_multiply(opacity));
            }
            state.offset[axis] = state.offset[axis].clamp(0., max);
        }
        if state.offset != last {
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| d.insert_temp(id, state));
        ui.advance(view);
        InnerResponse {
            inner,
            response: ui.interact(view, id, Sense::hover()),
        }
    }
}
#[derive(Clone, Copy)]
pub enum RectAlign {
    BottomStart,
    BottomEnd,
    TopEnd,
    RightStart,
}
impl RectAlign {
    pub const BOTTOM_END: Self = Self::BottomEnd;
    pub const TOP_END: Self = Self::TopEnd;
}
pub enum PopupCloseBehavior {
    CloseOnClick,
    CloseOnClickOutside,
}
pub enum PopupKind {
    Tooltip,
}
pub struct Popup {
    anchor: Response,
    id: Id,
    width: f32,
    gap: f32,
    align: RectAlign,
    frame: Frame,
    close: PopupCloseBehavior,
    tooltip: bool,
    sense: Sense,
}
impl Popup {
    /// Tells the menu that `ui` draws about a card next to it.
    pub fn beside(ui: &Ui, card: Rect) {
        let id = ui.layer_id().id;
        ui.ctx().data_mut(|data| data.insert_temp(id.with("beside"), Some(card)));
    }
    pub fn default_response_id(r: &Response) -> Id {
        r.id.with("popup")
    }
    pub fn menu(r: &Response) -> Self {
        Self {
            anchor: r.clone(),
            id: Self::default_response_id(r),
            width: 220.,
            gap: 4.,
            align: RectAlign::BottomStart,
            frame: Frame::popup(&r.ctx.global_style()),
            close: PopupCloseBehavior::CloseOnClick,
            tooltip: false,
            sense: Sense::click(),
        }
    }
    pub fn from_toggle_button_response(r: &Response) -> Self {
        Self::menu(r)
    }
    pub fn from_response(r: &Response) -> Self {
        Self {
            tooltip: true,
            ..Self::menu(r)
        }
    }
    pub fn kind(mut self, k: PopupKind) -> Self {
        self.tooltip = matches!(k, PopupKind::Tooltip);
        self
    }
    pub fn sense(mut self, s: Sense) -> Self {
        self.sense = s;
        self
    }
    pub fn id(mut self, id: Id) -> Self {
        self.id = id;
        self
    }
    pub fn align(mut self, a: RectAlign) -> Self {
        self.align = a;
        self
    }
    pub fn gap(mut self, g: f32) -> Self {
        self.gap = g;
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn frame(mut self, f: Frame) -> Self {
        self.frame = f;
        self
    }
    pub fn close_behavior(mut self, c: PopupCloseBehavior) -> Self {
        self.close = c;
        self
    }
    pub fn open_id(ctx: &Context, id: Id) {
        ctx.memory_mut(|m| {
            m.popup = Some(id);
            m.popup_opened = true;
        });
        ctx.request_repaint();
    }
    pub fn is_any_open(ctx: &Context) -> bool {
        ctx.memory(|m| m.popup.is_some())
    }
    pub fn is_id_open(ctx: &Context, id: Id) -> bool {
        ctx.memory(|m| m.popup == Some(id))
    }
    pub fn is_open(&self) -> bool {
        self.tooltip || Self::is_id_open(&self.anchor.ctx, self.id)
    }
    pub fn show<R>(self, f: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        let ctx = &self.anchor.ctx;
        let rect = self.anchor.rect;
        let id = self.id;
        if self.anchor.clicked() && !self.tooltip {
            if self.is_open() {
                ctx.memory_mut(|m| m.popup = None);
                return None;
            }
            Self::open_id(ctx, id);
        }
        if !self.is_open() {
            return None;
        }
        let screen = ctx.content_rect();
        // A choice in the menu can resize the button it hangs from. The menu stays where it opened,
        // so that the next click still hits what the user aims at.
        let rect = if self.tooltip {
            rect
        } else {
            let frame = ctx.cumulative_frame_nr();
            ctx.data_mut(|data| {
                let fresh = || (frame, screen.size(), rect);
                let opened = data.get_temp_mut_or_insert_with(id.with("opened_at"), fresh);
                if opened.0 + 1 < frame || opened.1 != screen.size() {
                    *opened = fresh();
                }
                opened.0 = frame;
                opened.2
            })
        };
        let layer = LayerId::new(
            if self.tooltip {
                Order::Tooltip
            } else {
                Order::Foreground
            },
            id,
        );
        let last = ctx.memory(|m| m.previous.iter().find(|(l, _)| *l == layer).map(|(_, r)| *r));
        // A card next to the menu takes part in clicks and in the width, but does not move the menu.
        let size = last.map_or(vec2(self.width, 100.), |r| {
            let own = ctx.data(|data| data.get_temp::<f32>(id.with("own_height")));
            vec2(r.width(), own.unwrap_or(r.height()))
        });
        let mut p = match self.align {
            RectAlign::BottomStart => rect.left_bottom() + vec2(0., self.gap),
            RectAlign::BottomEnd => rect.right_bottom() + vec2(-size.x, self.gap),
            RectAlign::TopEnd => rect.right_top() - vec2(size.x, size.y + self.gap),
            RectAlign::RightStart => rect.right_top() + vec2(self.gap, 0.),
        };
        if p.y + size.y > screen.bottom() && rect.top() > size.y {
            p.y = rect.top() - size.y - self.gap.max(8.);
        }
        p = p
            .min(screen.max - size - Vec2::splat(5.))
            .max(screen.min + Vec2::splat(5.));
        let mut ui = Ui::root(
            ctx.clone(),
            Rect::from_min_size(p, vec2(self.width, (screen.bottom() - p.y - 4.).max(20.))),
            layer,
        );
        ui.set_clip_rect(screen);
        // The click that opens a menu must not also pick the row that appears under the pointer.
        let released = (!self.tooltip && ctx.memory(|m| m.popup_opened))
            .then(|| ctx.input_mut(|i| std::mem::take(&mut i.pointer.released)));
        let min_inner_w = (self.width - self.frame.margin.sum().x).max(0.);
        let result = self.frame.show(&mut ui, |ui| {
            if !self.tooltip && min_inner_w > 0. {
                ui.set_min_width(min_inner_w);
            }
            f(ui)
        });
        if let Some(released) = released {
            ctx.input_mut(|i| i.pointer.released = released);
        }
        let own = result.response.rect;
        let beside = ctx.data_mut(|data| {
            data.insert_temp(id.with("own_height"), own.height());
            let beside = data.get_temp::<Option<Rect>>(id.with("beside")).flatten();
            data.insert_temp(id.with("beside"), None::<Rect>);
            beside
        });
        let r = beside.map_or(own, |beside| own.union(beside));
        ctx.memory_mut(|m| {
            m.areas.retain(|(l, _)| *l != layer);
            m.areas.push((layer, r));
        });
        if last != Some(r) {
            ctx.request_repaint();
        }
        let dismiss = ctx.input(|i| {
            i.key_pressed(Key::Escape)
                || (i.pointer.released
                    && (matches!(self.close, PopupCloseBehavior::CloseOnClick)
                        || !i.pointer.pos.is_some_and(|p| r.contains(p))))
        });
        if !self.tooltip && ctx.memory(|m| m.close || (!m.popup_opened && dismiss)) {
            ctx.memory_mut(|m| {
                m.popup = None;
                m.close = false;
            });
            ctx.request_repaint();
        }
        Some(result)
    }
}
impl Response {
    pub fn on_hover_ui(self, f: impl FnOnce(&mut Ui)) -> Self {
        let dragging = self.ctx.input(|i| i.pointer.dragging);
        if self.hovered() && !dragging && !Popup::is_any_open(&self.ctx) {
            Popup::from_response(&self).width(260.).show(f);
        }
        self
    }
    pub fn on_disabled_hover_text(mut self, s: impl Into<RichText>) -> Self {
        self.hover = self
            .ctx
            .pointer_hover_pos()
            .is_some_and(|p| self.interact_rect.contains(p));
        self.on_hover_text(s)
    }
    pub fn on_hover_text(self, s: impl Into<RichText>) -> Self {
        if self.hovered() {
            let now = self.ctx.input(|i| i.time);
            let frame = self.ctx.cumulative_frame_nr();
            let elapsed = self.ctx.data_mut(|d| {
                let stamp = d.get_temp_mut_or_insert_with(self.id.with("tip"), || (frame, now));
                if stamp.0 + 1 < frame {
                    stamp.1 = now;
                }
                stamp.0 = frame;
                now - stamp.1
            });
            if elapsed >= 0.45 {
                return self.on_hover_ui(|ui| {
                    ui.label(s.into());
                });
            }
            self.ctx
                .request_repaint_after(std::time::Duration::from_secs_f64(0.46 - elapsed));
        }
        self
    }
    pub fn context_menu<R>(&self, f: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        let id = self.id.with("context");
        if self.hover && self.ctx.input(|i| i.pointer.right) {
            Popup::open_id(&self.ctx, id);
        }
        let mut a = self.clone();
        a.clicked = false;
        Popup::menu(&a).id(id).show(f)
    }
}
pub struct Area {
    id: Id,
    order: Order,
    anchor: Align2,
    offset: Vec2,
}
impl Area {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            order: Order::Foreground,
            anchor: Align2::LEFT_TOP,
            offset: Vec2::ZERO,
        }
    }
    pub fn order(mut self, o: Order) -> Self {
        self.order = o;
        self
    }
    pub fn anchor(mut self, a: Align2, d: Vec2) -> Self {
        self.anchor = a;
        self.offset = d;
        self
    }
    pub fn fixed_pos(mut self, p: Pos2) -> Self {
        self.offset = p.to_vec2();
        self
    }
    pub fn show<R>(self, ctx: &Context, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let screen = ctx.content_rect();
        let layer = LayerId::new(self.order, self.id);
        let last = ctx.memory(|m| m.previous.iter().find(|(l, _)| *l == layer).map(|(_, r)| *r));
        let size = last
            .map_or(vec2(480., 300.), |r| r.size())
            .min(screen.size());
        let p = (self.anchor.align_size_within_rect(size, screen).min + self.offset)
            .min(screen.max - size)
            .max(screen.min);
        let mut ui = Ui::root(ctx.clone(), Rect::from_min_max(p, screen.max), layer);
        ui.set_clip_rect(screen);
        let inner = f(&mut ui);
        let r = ui.min_rect();
        ctx.memory_mut(|m| {
            m.areas.retain(|(l, _)| *l != layer);
            m.areas.push((layer, r));
        });
        if last != Some(r) {
            ctx.request_repaint();
        }
        InnerResponse {
            inner,
            response: ui.interact(r, self.id, Sense::hover()),
        }
    }
}
pub struct Modal {
    area: Area,
    frame: Frame,
    backdrop: Color32,
}
pub struct ModalResponse<R> {
    pub inner: R,
    close: bool,
}
impl<R> ModalResponse<R> {
    pub fn should_close(&self) -> bool {
        self.close
    }
}
impl Modal {
    pub fn default_area(id: Id) -> Area {
        Area::new(id).anchor(Align2::CENTER_CENTER, Vec2::ZERO)
    }
    pub fn new(id: Id) -> Self {
        Self {
            area: Self::default_area(id),
            frame: Frame::popup(&Style::default()).inner_margin(16),
            backdrop: Color32::from_black_alpha(105),
        }
    }
    pub fn area(mut self, a: Area) -> Self {
        self.area = a;
        self
    }
    pub fn frame(mut self, f: Frame) -> Self {
        self.frame = f;
        self
    }
    pub fn backdrop_color(mut self, c: Color32) -> Self {
        self.backdrop = c;
        self
    }
    pub fn show<R>(self, ctx: &Context, f: impl FnOnce(&mut Ui) -> R) -> ModalResponse<R> {
        let layer = LayerId::new(Order::Foreground, self.area.id);
        ctx.memory_mut(|m| {
            m.modal = Some(layer);
            m.close = false;
        });
        ctx.layer_painter(layer)
            .rect_filled(ctx.content_rect(), 0, self.backdrop);
        let result = self.area.show(ctx, |ui| self.frame.show(ui, f).inner);
        let r = result.response.rect;
        let close = ctx.memory(|m| m.close)
            || ctx.input(|i| {
                i.key_pressed(Key::Escape)
                    || (i.pointer.pressed && i.pointer.pos.is_some_and(|p| !r.contains(p)))
            });
        ModalResponse {
            inner: result.inner,
            close,
        }
    }
}
pub struct ComboBox {
    salt: Id,
    label: String,
    width: f32,
}
impl ComboBox {
    pub fn from_id_salt(s: impl Hash) -> Self {
        Self {
            salt: Id::unique(s),
            label: String::new(),
            width: 150.,
        }
    }
    pub fn selected_text(mut self, s: impl ToString) -> Self {
        self.label = s.to_string();
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn show_ui<R>(self, ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        let response =
            ui.allocate_exact_size(vec2(self.width.min(ui.available_width()), 30.), Sense::hover()).0;
        let response = crate::settings_ui::select(ui, response, &format!("{:?}", self.salt), None, &self.label);
        let max_h = (ui.ctx().content_rect().height() - 48.).clamp(120., 520.);
        Popup::menu(&response)
            .id(ui.scope_id().with(self.salt))
            .width(self.width)
            .show(|ui| ScrollArea::vertical().max_height(max_h).show(ui, f).inner)
    }
}
impl Ui {
    pub fn menu_button<R>(
        &mut self,
        t: impl Into<RichText>,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        let r = self.button(t);
        Popup::menu(&r).show(f)
    }
}

pub struct SubMenu;
impl SubMenu {
    pub fn new() -> Self {
        Self
    }
    pub fn show<R>(
        self,
        ui: &mut Ui,
        anchor: &Response,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        let key = ui.scope_id().with("submenu");
        if anchor.hovered() {
            ui.data_mut(|d| d.insert_temp(key, anchor.id));
        }
        if ui.data(|d| d.get_temp::<Id>(key)) != Some(anchor.id) {
            return None;
        }
        Popup::from_response(anchor)
            .align(RectAlign::RightStart)
            .gap(0.)
            .show(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_finishes_a_field() {
        let ctx = Context::default();
        let id = Id::unique("field");
        let frame = |key: Option<Key>| {
            let event = |key| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let input = RawInput { events: key.map(event).into_iter().collect(), ..Default::default() };
            let mut done = false;
            let mut scene = ctx.run_ui(input, |ui| {
                let r = Rect::from_min_size(Pos2::ZERO, vec2(80., 20.));
                done = ui.interact(r, id, Sense::click()).lost_focus();
            });
            scene.textures_delta.clear();
            done
        };
        assert!(!frame(Some(Key::Enter)));
        ctx.memory_mut(|m| m.request_focus(id));
        assert!(!frame(None));
        assert!(frame(Some(Key::Enter)));
        assert!(!frame(None));
        ctx.memory_mut(|m| m.focus = None);
        frame(None);
        assert!(!frame(Some(Key::Enter)));
    }

    #[test]
    fn an_open_menu_stays_when_its_button_changes_size() {
        let ctx = Context::default();
        let id = Id::unique("sized");
        let frame = |width: f32, window: f32, open: bool| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(window, 600.))),
                ..Default::default()
            };
            let mut left = 0.;
            let mut scene = ctx.run_ui(input, |ui| {
                if open {
                    Popup::open_id(ui.ctx(), id);
                } else {
                    ui.ctx().memory_mut(|m| m.popup = None);
                }
                // The button keeps its right edge, like the model button does.
                let r = Rect::from_min_size(pos2(400. - width, 100.), vec2(width, 20.));
                let anchor = ui.interact(r, Id::unique("model"), Sense::click());
                let shown = Popup::menu(&anchor).id(id).show(|ui| ui.label("Priority"));
                left = shown.map_or(0., |shown| shown.response.rect.left());
            });
            scene.textures_delta.clear();
            left
        };
        assert_eq!(frame(120., 800., true), 280.);
        assert_eq!(frame(200., 800., true), 280.);
        // A new window size or opening it again places it anew.
        assert_eq!(frame(200., 900., true), 200.);
        frame(200., 900., false);
        frame(200., 900., false);
        assert_eq!(frame(150., 900., true), 250.);
    }

    #[test]
    fn a_card_beside_a_menu_does_not_move_it() {
        let ctx = Context::default();
        let id = Id::unique("beside");
        let top = |card: f32| {
            let mut top = 0.;
            for _ in 0..3 {
                let screen = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
                let input = RawInput { screen_rect: Some(screen), ..Default::default() };
                let mut output = ctx.run_ui(input, |ui| {
                    let button = ui.interact(Rect::from_min_size(pos2(20., 560.), vec2(60., 24.)), id, Sense::click());
                    Popup::open_id(ui.ctx(), Popup::default_response_id(&button));
                    Popup::menu(&button).show(|ui| {
                        let (list, _) = ui.allocate_exact_size(vec2(200., 300.), Sense::hover());
                        Popup::beside(ui, Rect::from_min_max(list.right_bottom() - vec2(0., card), list.right_bottom() + vec2(200., 0.)));
                        top = list.top();
                    });
                });
                output.textures_delta.clear();
            }
            top
        };
        let low = top(200.);
        assert_eq!(low, top(520.));
        assert!(low > 200.);
    }

    #[test]
    fn opening_a_menu_does_not_pick_the_row_under_the_pointer() {
        let ctx = Context::default();
        let at = pos2(20., 292.);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let click = [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![]];
        let (mut picked, mut open) = (0, false);
        for (i, events) in click.into_iter().enumerate() {
            let input = RawInput {
                time: Some(i as f64 * 0.1),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 300.))),
                events,
                ..Default::default()
            };
            let mut scene = ctx.run_ui(input, |ui| {
                let r = Rect::from_min_size(pos2(0., 280.), vec2(80., 20.));
                let anchor = ui.interact(r, Id::unique("anchor"), Sense::click());
                open = Popup::menu(&anchor)
                    .show(|ui| {
                        let r = Rect::from_min_size(Pos2::ZERO, vec2(400., 300.));
                        picked += i32::from(ui.interact(r, Id::unique("row"), Sense::click()).clicked());
                    })
                    .is_some();
            });
            scene.textures_delta.clear();
        }
        assert_eq!((picked, open), (0, true));
    }
}
