use super::*;
use crate::theme;
use std::ops::RangeInclusive;

pub enum Role {
    Button,
    Tab,
}
pub struct WidgetInfo {
    pub role: Role,
    pub label: String,
    pub enabled: bool,
    pub selected: bool,
}
impl WidgetInfo {
    pub fn labeled(role: Role, enabled: bool, label: impl ToString) -> Self {
        Self::selected(role, enabled, false, label)
    }
    pub fn selected(role: Role, enabled: bool, selected: bool, label: impl ToString) -> Self {
        Self {
            role,
            label: label.to_string(),
            enabled,
            selected,
        }
    }
}
pub enum Kind {
    Button,
    Target,
    Field {
        value: String,
        hint: String,
        multi: bool,
        masked: bool,
        frame: bool,
        size: f32,
    },
}
pub struct Control {
    pub id: Id,
    pub rect: Rect,
    pub clip: Rect,
    pub layer: LayerId,
    pub info: WidgetInfo,
    pub kind: Kind,
    pub opacity: f32,
}
impl Response {
    pub(super) fn control(&self, info: WidgetInfo, kind: Kind, opacity: f32) {
        if self.interact_rect.is_positive() {
            self.ctx.0.scene.lock().controls.push(Control {
                id: self.id,
                rect: self.rect,
                clip: self.interact_rect,
                layer: self.layer_id,
                info,
                kind,
                opacity,
            });
        }
    }
    pub fn widget_info(&self, info: impl FnOnce() -> WidgetInfo) {
        self.control(info(), Kind::Target, 1.);
    }
}
#[derive(Clone)]
pub struct RichText {
    pub text: String,
    pub font: FontId,
    pub color: Color32,
    line_height: Option<f32>,
    tracking: f32,
}
impl RichText {
    pub fn new(s: impl ToString) -> Self {
        Self {
            text: s.to_string(),
            font: FontId::proportional(13.5),
            color: theme::fg(),
            line_height: None,
            tracking: 0.,
        }
    }
    pub fn color(mut self, c: Color32) -> Self {
        self.color = c;
        self
    }
    pub fn font(mut self, f: FontId) -> Self {
        self.font = f;
        self
    }
    pub fn size(mut self, n: f32) -> Self {
        self.font.size = n;
        self
    }
    pub fn monospace(mut self) -> Self {
        self.font = FontId::monospace(12.5);
        self
    }
    pub fn line_height(mut self, h: Option<f32>) -> Self {
        self.line_height = h;
        self
    }
    fn job(self) -> text::LayoutJob {
        text::LayoutJob::single_section(
            self.text,
            TextFormat {
                font_id: self.font,
                color: self.color,
                line_height: self.line_height,
                extra_letter_spacing: self.tracking,
                ..Default::default()
            },
        )
    }
}
impl<T: ToString> From<T> for RichText {
    fn from(s: T) -> Self {
        Self::new(s)
    }
}
pub struct WidgetText(pub(super) text::LayoutJob);
impl From<Arc<Galley>> for WidgetText {
    fn from(g: Arc<Galley>) -> Self {
        Self((*g.job).clone())
    }
}
impl From<text::LayoutJob> for WidgetText {
    fn from(j: text::LayoutJob) -> Self {
        Self(j)
    }
}
impl From<RichText> for WidgetText {
    fn from(t: RichText) -> Self {
        Self(t.job())
    }
}
impl From<&str> for WidgetText {
    fn from(t: &str) -> Self {
        Self(RichText::new(t).job())
    }
}
impl From<&String> for WidgetText {
    fn from(t: &String) -> Self {
        Self::from(t.as_str())
    }
}
impl From<String> for WidgetText {
    fn from(t: String) -> Self {
        Self(RichText::new(t).job())
    }
}
pub trait Widget {
    fn draw(self, ui: &mut Ui, at: Option<Rect>) -> Response;
}
#[derive(Clone, Copy)]
pub enum TextWrapMode {
    Extend,
    Wrap,
    Truncate,
}
pub struct Label {
    job: text::LayoutJob,
    sense: Sense,
    selectable: bool,
    wrap: TextWrapMode,
}
impl Label {
    pub fn new(t: impl Into<WidgetText>) -> Self {
        Self {
            job: t.into().0,
            sense: Sense::hover(),
            selectable: true,
            wrap: TextWrapMode::Wrap,
        }
    }
    pub fn sense(mut self, s: Sense) -> Self {
        self.sense = s;
        self
    }
    pub fn extend(mut self) -> Self {
        self.wrap = TextWrapMode::Extend;
        self
    }
    pub fn selectable(mut self, b: bool) -> Self {
        self.selectable = b;
        self
    }
    pub fn truncate(mut self) -> Self {
        self.wrap = TextWrapMode::Truncate;
        self
    }
    pub fn wrap(mut self) -> Self {
        self.wrap = TextWrapMode::Wrap;
        self
    }
}
impl Widget for Label {
    fn draw(mut self, ui: &mut Ui, at: Option<Rect>) -> Response {
        let width = at
            .map_or_else(|| ui.available_width(), |r| r.width())
            .max(1.);
        match self.wrap {
            TextWrapMode::Truncate => self.job.wrap = text::TextWrapping::truncate_at_width(width),
            TextWrapMode::Wrap => self.job.wrap.max_width = width,
            TextWrapMode::Extend => self.job.wrap.max_width = f32::INFINITY,
        }
        let g = ui.painter().layout_job(self.job);
        let mut sense = self.sense;
        if self.selectable {
            sense.click = true;
        }
        let resp = ui.widget_rect(at, g.size(), sense);
        let r = resp.rect;
        let p = pos2(r.left(), r.center().y - g.size().y / 2.);
        if self.selectable && ui.is_rect_visible(r) {
            ui.ctx()
                .0
                .scene
                .lock()
                .labels
                .push((Rect::from_min_size(p, g.size()), g.clone()));
        }
        ui.painter().galley(p, g, theme::fg());
        resp
    }
}
impl Context {
    pub(super) fn finish_selection(&self) {
        let Some((mut start, mut end)) = self.memory(|m| m.selection_start.zip(m.selection_end))
        else {
            return;
        };
        if start.distance(end) < 3. {
            return;
        }
        if (start.y, start.x) > (end.y, end.x) {
            std::mem::swap(&mut start, &mut end);
        }
        let labels = std::mem::take(&mut self.0.scene.lock().labels);
        if !labels
            .iter()
            .any(|(r, _)| r.contains(start) || r.contains(end))
        {
            return;
        }
        let mut parts = Vec::new();
        let painter = self.layer_painter(LayerId::default());
        for (r, g) in labels {
            if r.bottom() < start.y || r.top() > end.y {
                continue;
            }
            let a = if r.contains(start) {
                g.cursor_from_pos(start - r.min)
            } else {
                text::CCursor::new(0)
            };
            let b = if r.contains(end) {
                g.cursor_from_pos(end - r.min)
            } else {
                text::CCursor::new(g.text().chars().count())
            };
            let selection = text::CCursorRange::two(a, b);
            if !selection.is_empty() {
                parts.push(selection.slice_str(g.text()).to_owned());
                paint_range(&painter, r.min, &g, selection);
            }
        }
        let text = parts.join("\n");
        if !text.is_empty() && self.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::C)) {
            self.copy_text(text.clone());
        }
        self.memory_mut(|m| m.selection = text);
    }
}
pub struct Button {
    label: RichText,
    fill: Option<Color32>,
    stroke: Stroke,
    radius: CornerRadius,
    min: Vec2,
    small: bool,
    frame: bool,
    selected: bool,
    wrap: TextWrapMode,
}
impl Button {
    pub fn new(t: impl Into<RichText>) -> Self {
        Self {
            label: t.into(),
            fill: None,
            stroke: Stroke::NONE,
            radius: 7.into(),
            min: Vec2::ZERO,
            small: false,
            frame: true,
            selected: false,
            wrap: TextWrapMode::Truncate,
        }
    }
    pub fn selectable(active: bool, t: impl Into<RichText>) -> Self {
        Self {
            selected: active,
            frame: false,
            ..Self::new(t)
        }
    }
    pub fn fill(mut self, c: Color32) -> Self {
        self.fill = Some(c);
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
    pub fn min_size(mut self, size: Vec2) -> Self {
        self.min = size;
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    pub fn frame(mut self, b: bool) -> Self {
        self.frame = b;
        self
    }
    pub fn wrap_mode(mut self, m: TextWrapMode) -> Self {
        self.wrap = m;
        self
    }
    pub fn truncate(self) -> Self {
        self.wrap_mode(TextWrapMode::Truncate)
    }
}
impl Widget for Button {
    fn draw(self, ui: &mut Ui, at: Option<Rect>) -> Response {
        let padding = if self.small {
            vec2(6., 2.)
        } else {
            ui.spacing().button_padding
        };
        let mut job = self.label.clone().job();
        let width =
            (at.map_or_else(|| ui.available_width(), |r| r.width()) - padding.x * 2.).max(10.);
        match self.wrap {
            TextWrapMode::Truncate => job.wrap = text::TextWrapping::truncate_at_width(width),
            TextWrapMode::Wrap => job.wrap.max_width = width,
            _ => {}
        }
        let g = ui.painter().layout_job(job);
        let mut size = (g.size() + padding * 2.).max(self.min);
        if !self.small {
            size.y = size.y.max(ui.spacing().interact_size.y);
        }
        let resp = ui
            .widget_rect(at, size, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let r = resp.rect;
        let native = self.frame
            && self.fill.is_none()
            && self.stroke == Stroke::NONE
            && self.label.color == theme::fg()
            && r.height() >= 22.;
        resp.control(
            WidgetInfo::selected(Role::Button, ui.enabled, self.selected, &self.label.text),
            if native { Kind::Button } else { Kind::Target },
            ui.opacity(),
        );
        if !native {
            let fill = self.fill.unwrap_or_else(|| {
                if self.selected {
                    theme::tint(30)
                } else if self.frame {
                    theme::surface_alt()
                } else {
                    Color32::TRANSPARENT
                }
            });
            let p = ui.painter();
            p.rect_filled(r, self.radius, fill);
            p.rect_filled(
                r,
                self.radius,
                crate::motion::hover_fill(ui.ctx(), &resp, 18),
            );
            if self.stroke != Stroke::NONE {
                p.rect_stroke(r, self.radius, self.stroke, StrokeKind::Inside);
            }
            p.galley(r.center() - g.size() * 0.5, g, self.label.color);
        }
        resp
    }
}
pub struct Checkbox<'a> {
    value: &'a mut bool,
    label: RichText,
    mixed: bool,
}
impl<'a> Checkbox<'a> {
    pub fn new(v: &'a mut bool, t: impl Into<RichText>) -> Self {
        Self {
            value: v,
            label: t.into(),
            mixed: false,
        }
    }
    pub fn indeterminate(mut self, b: bool) -> Self {
        self.mixed = b;
        self
    }
}
impl Widget for Checkbox<'_> {
    fn draw(self, ui: &mut Ui, at: Option<Rect>) -> Response {
        let s = ui.spacing().icon_width;
        let g = ui.painter().layout_job(self.label.clone().job());
        let mut resp = ui
            .widget_rect(
                at,
                vec2(g.size().x + s + 8., g.size().y.max(s + 4.)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            *self.value = !*self.value;
            resp.changed = true;
        }
        let r = resp.rect;
        let box_r = Rect::from_center_size(r.left_center() + vec2(s / 2., 0.), Vec2::splat(s));
        let p = ui.painter();
        if *self.value || self.mixed {
            p.rect_filled(box_r, 4, theme::primary());
            p.text(
                box_r.center(),
                Align2::CENTER_CENTER,
                if self.mixed { "−" } else { "✓" },
                FontId::proportional(12.),
                Color32::WHITE,
            );
        } else {
            p.rect_stroke(box_r, 4, Stroke::new(1., theme::sub()), StrokeKind::Inside);
        }
        p.galley(
            r.left_center() + vec2(s + 8., -g.size().y / 2.),
            g,
            theme::fg(),
        );
        resp.widget_info(|| {
            WidgetInfo::selected(Role::Button, ui.enabled, *self.value, self.label.text)
        });
        resp
    }
}
impl Ui {
    pub(super) fn widget_rect(&mut self, at: Option<Rect>, size: Vec2, sense: Sense) -> Response {
        match at {
            Some(r) => {
                let id = self.auto();
                self.interact(r, id, sense)
            }
            None => self.allocate_exact_size(size, sense).1,
        }
    }
    pub fn add(&mut self, w: impl Widget) -> Response {
        w.draw(self, None)
    }
    pub fn place(&mut self, r: Rect, w: impl Widget) -> Response {
        w.draw(self, Some(r))
    }
    pub fn put(&mut self, r: Rect, w: impl Widget) -> Response {
        self.advance(r);
        self.place(r, w)
    }
    pub fn add_enabled(&mut self, enabled: bool, w: impl Widget) -> Response {
        let old = (self.enabled, self.opacity());
        if !enabled {
            self.disable();
        }
        let response = self.add(w);
        self.enabled = old.0;
        self.set_opacity(old.1);
        response
    }
    pub fn label(&mut self, s: impl Into<WidgetText>) -> Response {
        self.add(Label::new(s))
    }
    pub fn heading(&mut self, s: impl ToString) -> Response {
        self.label(RichText::new(s).font(crate::semi(18.)))
    }
    pub fn small(&mut self, s: impl ToString) -> Response {
        self.label(RichText::new(s).size(11.5))
    }
    pub fn strong(&mut self, s: impl ToString) -> Response {
        self.label(RichText::new(s).font(crate::semi(13.5)))
    }
    pub fn colored_label(&mut self, c: Color32, s: impl ToString) -> Response {
        self.label(RichText::new(s).color(c))
    }
    pub fn button(&mut self, s: impl Into<RichText>) -> Response {
        self.add(Button::new(s))
    }
    pub fn small_button(&mut self, s: impl Into<RichText>) -> Response {
        self.add(Button::new(s).small())
    }
    pub fn checkbox(&mut self, v: &mut bool, s: impl Into<RichText>) -> Response {
        self.add(Checkbox::new(v, s))
    }
    pub fn toggle_value(&mut self, v: &mut bool, s: impl Into<RichText>) -> Response {
        let mut resp = self.selectable_label(*v, s);
        if resp.clicked() {
            *v = !*v;
            resp.changed = true;
        }
        resp
    }
    pub fn selectable_label(&mut self, b: bool, s: impl Into<RichText>) -> Response {
        self.add(Button::selectable(b, s))
    }
    pub fn selectable_value<T: PartialEq>(
        &mut self,
        v: &mut T,
        next: T,
        s: impl Into<RichText>,
    ) -> Response {
        let mut resp = self.selectable_label(*v == next, s);
        if resp.clicked() && *v != next {
            *v = next;
            resp.changed = true;
        }
        resp
    }
    pub fn hyperlink_to(&mut self, t: impl Into<RichText>, url: impl Into<String>) -> Response {
        let r = self.link(t);
        if r.clicked() {
            self.ctx().open_url(OpenUrl::new_tab(url));
        }
        r
    }
    pub fn link(&mut self, t: impl Into<RichText>) -> Response {
        self.add(
            Label::new(t.into().color(theme::primary()))
                .sense(Sense::click())
                .selectable(false),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
    }
    pub fn image(&mut self, (id, size): (TextureId, Vec2)) -> Response {
        let (r, resp) = self.allocate_exact_size(size, Sense::hover());
        self.painter().image(
            id,
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        resp
    }
    pub fn separator(&mut self) -> Response {
        let row = self.layout.row;
        let (r, resp) = self.allocate_exact_size(
            if row {
                vec2(1., 18.)
            } else {
                vec2(self.available_width(), 1.)
            },
            Sense::hover(),
        );
        self.painter().rect_filled(r, 0, theme::border_subtle());
        resp
    }
    pub fn spinner(&mut self) -> Response {
        self.add(Spinner::new())
    }
    pub fn collapsing<R>(
        &mut self,
        s: impl Into<RichText>,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        let id = self.next_auto_id();
        let mut open = self.data(|d| d.get_temp(id).unwrap_or(false));
        let mut label = s.into();
        label.text.insert_str(0, if open { "▾  " } else { "▸  " });
        if self.selectable_label(open, label).clicked() {
            open = !open;
            self.data_mut(|d| d.insert_temp(id, open));
        }
        open.then(|| self.indent(id, f).inner)
    }
}
pub struct Grid {
    salt: Id,
    columns: usize,
    spacing: Vec2,
}
impl Grid {
    pub fn new(s: impl Hash) -> Self {
        Self {
            salt: Id::unique(s),
            columns: 2,
            spacing: vec2(8., 6.),
        }
    }
    pub fn num_columns(mut self, n: usize) -> Self {
        self.columns = n;
        self
    }
    pub fn spacing(mut self, s: impl Into<Vec2>) -> Self {
        self.spacing = s.into();
        self
    }
    pub fn show<R>(self, ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        ui.push_id(self.salt, |ui| {
            ui.grid = Some((self.columns, 0));
            ui.spacing_mut().item_spacing = self.spacing;
            f(ui)
        })
    }
}
pub struct Slider<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    label: String,
}
impl<'a> Slider<'a> {
    pub fn new(value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            value,
            range,
            step: 0.1,
            label: String::new(),
        }
    }
    pub fn step_by(mut self, n: f64) -> Self {
        self.step = n as f32;
        self
    }
    pub fn text(mut self, s: &str) -> Self {
        self.label = s.into();
        self
    }
}
impl Widget for Slider<'_> {
    fn draw(self, ui: &mut Ui, at: Option<Rect>) -> Response {
        let mut resp = ui.widget_rect(
            at,
            vec2(ui.available_width().min(340.), 28.),
            Sense::click_and_drag(),
        );
        let r = resp.rect;
        let track = r.left() + 8.0..=(r.right() - 58.).max(r.left() + 24.);
        if (resp.clicked() || resp.dragged())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let v = remap_clamp(pos.x, track.clone(), self.range.clone());
            *self.value = (v / self.step).round() * self.step;
            resp.changed = true;
        }
        let p = ui.painter();
        let x = remap_clamp(*self.value, self.range, track.clone());
        let y = r.center().y;
        let bar = |to: f32| Rect::from_min_max(pos2(*track.start(), y - 2.), pos2(to, y + 2.));
        p.rect_filled(bar(*track.end()), 2, theme::tint(34));
        p.rect_filled(bar(x), 2, theme::primary());
        p.circle_filled(pos2(x, y), 8., theme::primary());
        p.circle_filled(pos2(x, y), 5., Color32::WHITE);
        let digits = if self.step >= 1. { 0 } else if self.step >= 0.1 { 1 } else { 2 };
        let value = Rect::from_min_max(pos2(r.right() - 44., y - 13.), pos2(r.right(), y + 13.));
        p.rect_filled(value, 7, theme::tint(12));
        let label = format!("{}{:.digits$}", self.label, self.value);
        p.text(value.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.5), theme::fg());
        resp
    }
}
pub struct DragValue<'a> {
    v: &'a mut u32,
    range: RangeInclusive<u32>,
    speed: u32,
}
impl<'a> DragValue<'a> {
    pub fn new(v: &'a mut u32) -> Self {
        Self {
            v,
            range: 0..=u32::MAX,
            speed: 1,
        }
    }
    pub fn range(mut self, r: RangeInclusive<u32>) -> Self {
        self.range = r;
        self
    }
    pub fn speed(mut self, n: u32) -> Self {
        self.speed = n;
        self
    }
}
impl Widget for DragValue<'_> {
    fn draw(self, ui: &mut Ui, at: Option<Rect>) -> Response {
        let mut r = ui
            .widget_rect(at, vec2(112., 26.), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if r.dragged() {
            *self.v = (*self.v as f32 + r.drag_delta().x * self.speed as f32)
                .clamp(*self.range.start() as f32, *self.range.end() as f32)
                as u32;
            r.changed = true;
        }
        ui.painter().rect_filled(r.rect, 5, theme::surface_alt());
        ui.painter().text(
            r.rect.center(),
            Align2::CENTER_CENTER,
            *self.v,
            FontId::monospace(13.),
            theme::fg(),
        );
        r
    }
}

pub struct Spinner {
    size: f32,
    color: Color32,
}
impl Spinner {
    pub fn new() -> Self {
        Self {
            size: 18.,
            color: theme::sub(),
        }
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
    pub fn color(mut self, c: Color32) -> Self {
        self.color = c;
        self
    }
    pub fn paint_at(self, ui: &Ui, r: Rect) {
        if !ui.is_rect_visible(r) {
            return;
        }
        let time = ui.input(|i| i.time);
        crate::art::revin_loader_at(ui.painter(), r.center(), self.size, self.color, time);
        ui.ctx().request_repaint();
    }
}
impl Widget for Spinner {
    fn draw(self, ui: &mut Ui, at: Option<Rect>) -> Response {
        let resp = ui.widget_rect(at, Vec2::splat(self.size), Sense::hover());
        self.paint_at(ui, resp.rect);
        resp
    }
}
pub struct CollapsingHeader {
    title: String,
    id: Id,
}
impl CollapsingHeader {
    pub fn new(t: impl ToString) -> Self {
        let title = t.to_string();
        Self {
            id: Id::unique(&title),
            title,
        }
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.id = Id::unique(s);
        self
    }
    pub fn show<R>(self, ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        ui.push_id(self.id, |ui| ui.collapsing(self.title, f)).inner
    }
}
