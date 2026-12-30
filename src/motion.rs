//! Shared animation helpers: everything that opens, appears or reacts to hover goes through here.
use crate::ui::{emath::TSTransform, emath::easing, *};

/// Length of open, appear and screen transitions in seconds.
pub const OPEN: f32 = 0.22;

/// Draw a short, non-interactive burst above the content when a PR merges.
pub fn merge_confetti(ctx: &Context, screen: Rect, elapsed: f32) -> bool {
    let t = elapsed / 1.6;
    if t >= 1. {
        return false;
    }
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("merge")));
    let colors = [
        Color32::LIGHT_BLUE,
        Color32::GOLD,
        Color32::LIGHT_GREEN,
        Color32::LIGHT_RED,
    ];
    for i in 0..76 {
        let seed = i as f32;
        let x = ((seed * 0.618).fract() + t * 0.09 * seed.sin()) * screen.width();
        let y = (1.4 * t * t - 0.3 * (seed * 0.39).fract()) * screen.height();
        let start = screen.min + vec2(x, y);
        let end = start + Vec2::angled(seed + t * 13.) * 7.;
        let color = colors[i % colors.len()].gamma_multiply((1. - t).min(0.5) * 2.);
        painter.line_segment([start, end], Stroke::new(3., color));
    }
    ctx.request_repaint();
    true
}

/// Eased 0..1 progress `elapsed` seconds into an animation lasting `seconds`, repainting until done.
pub fn progress(ctx: &Context, elapsed: f64, seconds: f32) -> f32 {
    let seconds = seconds * crate::appearance::motion_scale();
    if seconds <= 0. {
        return 1.;
    }
    let t = (elapsed as f32 / seconds).clamp(0., 1.);
    if t < 1. {
        ctx.request_repaint();
    }
    easing::cubic_out(t)
}

/// Eased 0..1 progress since `id` was first drawn. It restarts whenever `id` skips a frame,
/// so popups, rows and messages animate in each time they show up.
pub fn appear(ctx: &Context, id: Id, seconds: f32) -> f32 {
    appear_after(ctx, id, 0., seconds)
}

/// Like [`appear`], but waits `delay` seconds first so lists can cascade in.
pub fn appear_after(ctx: &Context, id: Id, delay: f32, seconds: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let frame = ctx.cumulative_frame_nr();
    let started = ctx.data_mut(|d| {
        let (started, last_frame) = d.get_temp_mut_or_insert_with(id, || (now, frame));
        if *last_frame + 1 < frame {
            *started = now;
        }
        *last_frame = frame;
        *started
    });
    progress(ctx, now - started - delay as f64, seconds)
}

/// Smooth 0..1 hover amount for a widget response.
pub fn hover(ctx: &Context, resp: &Response) -> f32 {
    ctx.animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.12)
}

/// Theme-adaptive overlay whose alpha follows the hover animation.
pub fn hover_fill(ctx: &Context, resp: &Response, alpha: u8) -> Color32 {
    crate::theme::tint((hover(ctx, resp) * alpha as f32) as u8)
}

/// Dropdown menu that fades, drops and grows into place each time it opens.
pub fn menu<R>(anchor: &Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    menu_with(anchor, width, PopupCloseBehavior::CloseOnClick, None, add)
}

/// Like [`menu`], aligned to the trailing edge of `anchor` for right-side toolbar dropdowns.
pub fn menu_end<R>(anchor: &Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    menu_with(
        anchor,
        width,
        PopupCloseBehavior::CloseOnClick,
        Some(RectAlign::BOTTOM_END),
        add,
    )
}

/// Like [`menu`], but stays open on clicks inside (for menus with a search box).
pub fn menu_stay_open<R>(anchor: &Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    menu_with(
        anchor,
        width,
        PopupCloseBehavior::CloseOnClickOutside,
        None,
        add,
    )
}

/// Like [`menu_end`], but stays open on clicks inside.
pub fn menu_end_stay_open<R>(anchor: &Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    menu_with(anchor, width, PopupCloseBehavior::CloseOnClickOutside, Some(RectAlign::BOTTOM_END), add)
}

/// Smooth 0..1 open/close progress using the shared cubic-out curve.
pub fn reveal(ctx: &Context, id: Id, open: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, open, OPEN, easing::cubic_out)
}

/// Smoothly glides a numeric value (such as a segmented control thumb) with cubic-out easing.
pub fn slide(ctx: &Context, id: Id, target: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let (start, prev_target, started) = ctx.data_mut(|d| {
        let entry = d.get_temp_mut_or_insert_with(id, || (target, target, now));
        if (entry.1 - target).abs() > f32::EPSILON {
            let elapsed = ((now - entry.2) as f32 / 0.18).clamp(0., 1.);
            entry.0 = entry.0 + (entry.1 - entry.0) * easing::cubic_out(elapsed);
            entry.1 = target;
            entry.2 = now;
        }
        *entry
    });
    let t = progress(ctx, now - started, 0.18);
    start + (prev_target - start) * t
}

/// Gently fades and lifts a card into place on a staggered entrance delay.
pub fn card_enter(ui: &mut Ui, id: Id, delay: f32, r: Rect, draw: impl FnOnce(&mut Ui, Rect)) {
    let t = appear_after(ui.ctx(), id, delay, 0.26);
    let lifted = r.translate(vec2(0., (1. - t) * 10.));
    let mut scope = ui.new_child(UiBuilder::new().id_salt(id).max_rect(lifted));
    scope.multiply_opacity(t);
    draw(&mut scope, lifted);
}

/// Subtle fade, scale and vertical drop entrance for popups and menus.
pub fn popup_enter(ui: &mut Ui, id: Id, scale_from: f32, drop_y: f32) -> f32 {
    let t = appear(ui.ctx(), id, 0.16);
    let scale = scale_from + (1. - scale_from) * t;
    let origin = ui.max_rect().center_top().to_vec2();
    let offset = origin * (1. - scale) + vec2(0., -drop_y * (1. - t));
    ui.ctx()
        .set_transform_layer(ui.layer_id(), TSTransform::new(offset, scale));
    ui.multiply_opacity(t);
    t
}

/// Centered fade and gentle scale entrance for modal dialogs.
pub fn modal(ui: &mut Ui, id: Id) -> f32 {
    let t = appear(ui.ctx(), id, 0.18);
    let scale = 0.96 + 0.04 * t;
    let origin = ui.max_rect().center().to_vec2();
    let offset = origin * (1. - scale) + vec2(0., -8. * (1. - t));
    ui.ctx()
        .set_transform_layer(ui.layer_id(), TSTransform::new(offset, scale));
    ui.multiply_opacity(t);
    t
}

/// Frameless popup for multi-card menus (such as the two-pane model picker) that draw their own
/// rounded cards and stay open while interacting with controls inside.
pub fn menu_frameless<R>(anchor: &Response, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    Popup::menu(anchor)
        .frame(Frame::NONE)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            popup_enter(ui, ui.scope_id().with("menu_open"), 0.96, 6.);
            add(ui)
        })
        .map(|shown| shown.inner)
}
fn menu_with<R>(
    anchor: &Response,
    width: f32,
    close_behavior: PopupCloseBehavior,
    align: Option<RectAlign>,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let mut popup = Popup::menu(anchor)
        .width(width)
        .close_behavior(close_behavior);
    if let Some(a) = align {
        popup = popup.align(a);
    }
    popup
        .show(|ui| {
            popup_enter(ui, ui.scope_id().with("menu_open"), 0.96, 4.);
            add(ui)
        })
        .map(|shown| shown.inner)
}
