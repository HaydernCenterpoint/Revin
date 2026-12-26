use super::*;
use crate::theme;
use text::{CCursor, CCursorRange};
pub mod text {
    pub use epaint::text::{cursor::CCursor, *};
    #[derive(Clone, Copy, Default, PartialEq, Debug)]
    pub struct CCursorRange {
        pub primary: CCursor,
        pub secondary: CCursor,
    }
    impl CCursorRange {
        pub fn one(c: CCursor) -> Self {
            Self::two(c, c)
        }
        pub fn two(secondary: CCursor, primary: CCursor) -> Self {
            Self { primary, secondary }
        }
        pub fn is_empty(self) -> bool {
            self.primary.index == self.secondary.index
        }
        pub fn as_sorted_char_range(self) -> CharRange {
            let a = self.primary.index;
            let b = self.secondary.index;
            a.min(b)..a.max(b)
        }
        pub fn bytes(self, s: &str) -> std::ops::Range<usize> {
            let r = self.as_sorted_char_range();
            let byte = |i: usize| s.char_indices().nth(i).map_or(s.len(), |(n, _)| n);
            byte(r.start.0)..byte(r.end.0)
        }
        pub fn slice_str(self, s: &str) -> &str {
            &s[self.bytes(s)]
        }
    }
}
pub(super) fn paint_range(p: &Painter, origin: Pos2, g: &Galley, selection: CCursorRange) {
    let range = selection.as_sorted_char_range();
    let a = g.layout_from_cursor(CCursor::new(range.start.0));
    let b = g.layout_from_cursor(CCursor::new(range.end.0));
    for ix in a.row..=b.row {
        let Some(row) = g.rows.get(ix) else { continue };
        let mut rect = row.rect().translate(origin.to_vec2());
        if ix == a.row {
            rect.min.x = origin.x + g.pos_from_layout_cursor(&a).left();
        }
        if ix == b.row {
            rect.max.x = origin.x + g.pos_from_layout_cursor(&b).left();
        }
        p.rect_filled(rect, 1, theme::primary().gamma_multiply(0.32));
    }
}
pub trait TextBuffer {
    fn as_str(&self) -> &str;
    fn editable(&mut self) -> Option<&mut String>;
}
impl TextBuffer for String {
    fn as_str(&self) -> &str {
        self
    }
    fn editable(&mut self) -> Option<&mut String> {
        Some(self)
    }
}
impl TextBuffer for &str {
    fn as_str(&self) -> &str {
        self
    }
    fn editable(&mut self) -> Option<&mut String> {
        None
    }
}
#[derive(Clone, Default)]
pub struct CursorState(Option<CCursorRange>);
impl CursorState {
    pub fn set_char_range(&mut self, r: Option<CCursorRange>) {
        self.0 = r
    }
    pub fn char_range(&self) -> Option<CCursorRange> {
        self.0
    }
}
#[derive(Clone, Default)]
pub struct EditState {
    pub cursor: CursorState,
}
impl EditState {
    pub fn store(&self, ctx: &Context, id: Id) {
        ctx.data_mut(|d| d.insert_temp(id, self.clone()));
    }
}
pub mod text_edit {
    use super::*;
    pub struct TextEditOutput {
        pub response: Response,
        pub cursor_range: Option<CCursorRange>,
        pub state: EditState,
        pub galley: Arc<Galley>,
        pub galley_pos: Pos2,
    }
}
type Layouter<'a> = dyn FnMut(&Ui, &dyn TextBuffer, f32) -> Arc<Galley> + 'a;
pub struct TextEdit<'a> {
    text: &'a mut dyn TextBuffer,
    id: Option<Id>,
    salt: Option<Id>,
    multiline: bool,
    masked: bool,
    font: FontId,
    color: Color32,
    hint: String,
    frame: Frame,
    width: f32,
    rows: usize,
    min: Vec2,
    align: Align2,
    code: bool,
    layout: Option<&'a mut Layouter<'a>>,
    enter: Option<KeyboardShortcut>,
}
impl<'a> TextEdit<'a> {
    pub fn singleline(text: &'a mut dyn TextBuffer) -> Self {
        Self {
            text,
            id: None,
            salt: None,
            multiline: false,
            masked: false,
            font: FontId::proportional(13.5),
            color: theme::fg(),
            hint: String::new(),
            frame: Frame::new()
                .fill(theme::surface_alt())
                .inner_margin(Margin::symmetric(8, 5))
                .corner_radius(6),
            width: 240.,
            rows: 1,
            min: Vec2::ZERO,
            align: Align2::LEFT_CENTER,
            code: false,
            layout: None,
            enter: None,
        }
    }
    pub fn password(text: &'a mut String) -> Self {
        Self { masked: true, ..Self::singleline(text) }
    }
    pub fn multiline(t: &'a mut dyn TextBuffer) -> Self {
        Self {
            multiline: true,
            rows: 4,
            align: Align2::LEFT_TOP,
            enter: Some(KeyboardShortcut::new(Modifiers::NONE, Key::Enter)),
            ..Self::singleline(t)
        }
    }
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }
    pub fn id_salt(mut self, id: impl Hash) -> Self {
        self.salt = Some(Id::unique(id));
        self
    }
    pub fn font(mut self, font: FontId) -> Self {
        self.font = font;
        self
    }
    pub fn text_color(mut self, c: Color32) -> Self {
        self.color = c;
        self
    }
    pub fn hint_text(mut self, hint: impl Into<WidgetText>) -> Self {
        self.hint = hint.into().0.text;
        self
    }
    pub fn background_color(mut self, c: Color32) -> Self {
        self.frame = self.frame.fill(c);
        self
    }
    pub fn frame(mut self, f: Frame) -> Self {
        self.frame = f;
        self
    }
    pub fn align(mut self, a: Align2) -> Self {
        self.align = a;
        self
    }
    pub fn desired_width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn desired_rows(mut self, n: usize) -> Self {
        self.rows = n;
        self
    }
    pub fn min_size(mut self, size: Vec2) -> Self {
        self.min = size;
        self
    }
    pub fn margin(mut self, m: impl Into<Margin>) -> Self {
        self.frame = self.frame.inner_margin(m);
        self
    }
    pub fn code_editor(mut self) -> Self {
        self.code = true;
        self
    }
    pub fn layouter(mut self, l: &'a mut Layouter<'a>) -> Self {
        self.layout = Some(l);
        self
    }
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn return_key(mut self, k: Option<KeyboardShortcut>) -> Self {
        self.enter = k;
        self
    }
    pub fn load_state(ctx: &Context, id: Id) -> Option<EditState> {
        ctx.data(|d| d.get_temp(id))
    }
    pub fn show(self, ui: &mut Ui) -> text_edit::TextEditOutput {
        self.render(ui, None)
    }
    fn render(mut self, ui: &mut Ui, at: Option<Rect>) -> text_edit::TextEditOutput {
        let auto = ui.auto();
        let id = self
            .id
            .or_else(|| self.salt.map(|s| ui.scope_id().with(s)))
            .unwrap_or(auto);
        let mut state = Self::load_state(ui.ctx(), id).unwrap_or_default();
        let mut range = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(self.text.as_str().chars().count())));
        let mut changed = false;
        let focus = ui.memory(|m| m.has_focus(id));
        // Passwords must never go through the plain-text painter or edit history.
        let native = self.masked || (!self.code && ui.ctx().0.wake.is_some());
        if let Some(value) = ui.data_mut(|d| {
            d.get_temp_mut_or_insert_with(id.with("field"), Option::<String>::default)
                .take()
        }) && let Some(text) = self.text.editable()
            && *text != value
        {
            *text = value;
            changed = true;
        }
        if focus
            && !native
            && let Some(text) = self.text.editable()
        {
            let events = ui.input(|i| i.events.clone());
            for event in events {
                changed |= edit_event(ui.ctx(), id, text, &mut range, event, self.enter, self.code);
            }
        }
        let margin = self.frame.margin;
        let w = at
            .map_or_else(|| self.width.min(ui.available_width()), |r| r.width())
            .max(self.min.x);
        let inner_width = (w - margin.sum().x).max(1.);
        let hint = self.text.as_str().is_empty() && !self.hint.is_empty();
        let g = if let Some(l) = self.layout.take() {
            l(ui, self.text, inner_width)
        } else {
            ui.painter().layout(
                if native {
                    String::new()
                } else if hint {
                    self.hint.clone()
                } else {
                    self.text.as_str().to_owned()
                },
                self.font.clone(),
                if hint { theme::sub() } else { self.color },
                if self.multiline {
                    inner_width
                } else {
                    f32::INFINITY
                },
            )
        };
        let mut size =
            vec2(w, self.rows as f32 * self.font.size * 1.4 + margin.sum().y).max(self.min);
        if self.code {
            size = size.max(g.size() + margin.sum());
        }
        let r = at.unwrap_or_else(|| {
            let r = ui.next_rect(size);
            ui.advance(r);
            r
        });
        let mut resp = ui
            .interact(r, id, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Text);
        resp.changed = changed;
        if resp.clicked() || resp.dragged() {
            resp.request_focus();
        }
        let inner = r - margin;
        let origin = self.align.align_size_within_rect(g.size(), inner).min;
        if native {
            let info = WidgetInfo::labeled(
                Role::Button,
                ui.enabled,
                if self.hint.is_empty() {
                    "Edit text"
                } else {
                    &self.hint
                },
            );
            resp.control(
                info,
                Kind::Field {
                    value: self.text.as_str().to_owned(),
                    hint: self.hint,
                    multi: self.multiline,
                    masked: self.masked,
                    frame: margin != Margin::ZERO,
                    size: self.font.size,
                },
                ui.opacity(),
            );
        } else {
            self.frame.paint(ui.painter(), r);
            let painter = ui.painter().with_clip_rect(r);
            painter.galley(origin, g.clone(), self.color);
            let p = ui.input(|i| i.pointer.clone());
            if (resp.clicked() || resp.dragged())
                && let Some(pos) = p.pos
            {
                let cursor = |p| g.cursor_from_pos(p - origin);
                range = CCursorRange::two(cursor(p.start.unwrap_or(pos)), cursor(pos));
            }
            if resp.has_focus() {
                paint_range(&painter, origin, &g, range);
                let cursor = g.pos_from_cursor(range.primary).translate(origin.to_vec2());
                painter.vline(
                    cursor.left(),
                    cursor.y_range(),
                    Stroke::new(1.4, theme::fg()),
                );
                if changed {
                    ui.scroll_to_rect(cursor, None);
                }
            }
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), id);
        }
        text_edit::TextEditOutput {
            response: resp,
            cursor_range: state.cursor.char_range(),
            state,
            galley: g,
            galley_pos: origin,
        }
    }
}
impl Widget for TextEdit<'_> {
    fn draw(self, ui: &mut Ui, at: Option<Rect>) -> Response {
        self.render(ui, at).response
    }
}
impl Ui {
    pub fn text_edit_singleline(&mut self, s: &mut String) -> Response {
        self.add(TextEdit::singleline(s))
    }
}
#[derive(Default)]
struct History {
    undo: Vec<(String, CCursorRange)>,
    redo: Vec<(String, CCursorRange)>,
}
fn edit_event(
    ctx: &Context,
    id: Id,
    s: &mut String,
    r: &mut CCursorRange,
    event: Event,
    enter: Option<KeyboardShortcut>,
    code: bool,
) -> bool {
    let n = s.chars().count();
    let pos = r.primary.index.0.min(n);
    let mut insert = String::new();
    let prev = *r;
    match event {
        Event::Text(t) | Event::Paste(t) => insert = t,
        Event::Key {
            key,
            pressed: true,
            modifiers: m,
            ..
        } => match key {
            Key::A if m.command => {
                *r = CCursorRange::two(CCursor::new(0), CCursor::new(n));
                return false;
            }
            Key::C | Key::X if m.command => {
                ctx.copy_text(r.slice_str(s).to_owned());
                if key == Key::C {
                    return false;
                }
            }
            Key::Z | Key::Y if m.command => {
                return ctx.data_mut(|d| {
                    let h = d.get_temp_mut_or_insert_with(id, History::default);
                    let (src, dst) = if key == Key::Y || m.shift {
                        (&mut h.redo, &mut h.undo)
                    } else {
                        (&mut h.undo, &mut h.redo)
                    };
                    if let Some((value, sel)) = src.pop() {
                        dst.push((std::mem::replace(s, value), *r));
                        *r = sel;
                        true
                    } else {
                        false
                    }
                });
            }
            Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::Home
            | Key::End => {
                let mut next = pos;
                let before: String = s.chars().take(pos).collect();
                let col = before.rsplit('\n').next().unwrap_or("").chars().count();
                let line = pos - col;
                let end = pos + s.chars().skip(pos).take_while(|c| *c != '\n').count();
                match key {
                    Key::ArrowLeft => next = pos.saturating_sub(1),
                    Key::ArrowRight => next = (pos + 1).min(n),
                    Key::Home => next = line,
                    Key::End => next = end,
                    Key::ArrowUp => {
                        let len = before.rsplit('\n').nth(1).unwrap_or("").chars().count();
                        next = line.saturating_sub(len + 1) + col.min(len);
                    }
                    Key::ArrowDown => {
                        let len = s.chars().skip(end + 1).take_while(|c| *c != '\n').count();
                        next = (end + 1 + col.min(len)).min(n);
                    }
                    _ => {}
                }
                r.primary = CCursor::new(next);
                if !m.shift {
                    r.secondary = r.primary;
                }
                return false;
            }
            Key::Backspace => {
                if r.is_empty() {
                    r.secondary = CCursor::new(pos.saturating_sub(1))
                }
            }
            Key::Delete => {
                if r.is_empty() {
                    r.secondary = CCursor::new((pos + 1).min(n))
                }
            }
            Key::Enter if enter.is_some_and(|k| m.matches(k.modifiers)) => insert.push('\n'),
            Key::Tab if code => insert.push_str("    "),
            _ => return false,
        },
        _ => return false,
    }
    if insert.is_empty() && r.is_empty() {
        return false;
    }
    ctx.data_mut(|d| {
        let h = d.get_temp_mut_or_insert_with(id, History::default);
        if h.undo.len() >= 64 {
            h.undo.remove(0);
        }
        h.undo.push((s.clone(), prev));
        h.redo.clear();
    });
    let start = r.as_sorted_char_range().start.0.min(n);
    s.replace_range(r.bytes(s), &insert);
    *r = CCursorRange::one(CCursor::new(start + insert.chars().count()));
    true
}
