//! Shared geometry for menus, workspace choices and agent pickers.
use super::*;
use snapicon::Icon;

#[derive(Clone, Copy)]
pub(crate) enum Mark<'a> {
    Symbol(Icon),
    Brand(&'a str),
    Agent(&'a App, &'a str, &'a str),
}

pub(crate) fn row(ui: &mut Ui, id: &str, mark: Mark<'_>, title: &str, detail: &str, selected: bool) -> Response {
    let height = if detail.is_empty() { 44. } else { 56. };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    paint(ui, r, id, mark, title, detail, selected)
}

pub(crate) fn paint(ui: &mut Ui, r: Rect, id: &str, mark: Mark<'_>, title: &str, detail: &str, selected: bool) -> Response {
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
    selection_fill(ui, r, &resp, selected);
    let at = r.left_center() + vec2(24., 0.);
    let p = ui.painter();
    match mark {
        Mark::Symbol(icon) => art::icon_resp(ui, at, icon, 18., theme::fg2(), &resp),
        Mark::Brand(name) => model_picker::paint_brand(ui, at, 21., name),
        Mark::Agent(app, id, name) => app.paint_agent(ui, at, 21., id, name),
    }
    let start = at + vec2(22., 0.);
    let width = r.width() - if detail.is_empty() && !selected { 58. } else { 78. };
    let offset = if detail.is_empty() { 0. } else { 9. };
    centered_label(ui, start - vec2(0., offset), title, semi(13.5), theme::fg(), width);
    if !detail.is_empty() {
        centered_label(ui, start + vec2(0., 10.), detail, FontId::proportional(12.), theme::sub(), width);
    }
    let end = r.right_center() - vec2(17., 0.);
    if selected {
        art::icon_resp(ui, end, Icon::Check, 14., theme::primary(), &resp);
    } else if !detail.is_empty() {
        art::chevron(p, end, Vec2::X, theme::sub());
    }
    resp
}
