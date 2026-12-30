//! GPUI owns the workspace, input entities and graphics resources.
use super::{Content, Host, Output, Surface, paint::Images};
use crate::ui::{
    self, Event, Id, Key, Kind, RawInput, Rect, ViewportCommand as Command, pos2, vec2,
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable,
        button::Button,
        input::{AnyInputState, Input, InputEvent, InputState, Textarea, TextareaState},
    },
    *,
};
use std::{borrow::Cow, collections::HashMap, sync::mpsc};

#[cfg(windows)]
fn invalidate_window(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(raw) = handle.as_raw()
    {
        let hwnd = raw.hwnd.get() as windows_sys::Win32::Foundation::HWND;
        // SAFETY: invalidating the live window client area queues a coalesced WM_PAINT.
        unsafe {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

#[cfg(not(windows))]
fn invalidate_window(_window: &Window) {}

fn wake_window(window: &mut Window, cx: &mut Context<Surface>) {
    cx.notify();
    window.refresh();
    invalidate_window(window);
}

pub(crate) fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let _ = cx.text_system().add_fonts(vec![
                Cow::Borrowed(include_bytes!("../../assets/Geist-Regular.ttf")),
                Cow::Borrowed(include_bytes!("../../assets/Geist-SemiBold.ttf")),
                Cow::Borrowed(include_bytes!("../../assets/GeistMono-Regular.ttf")),
                Cow::Borrowed(include_bytes!("../../assets/devin-icons.ttf")),
            ]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let setup = crate::setup::requested();
            let [width, height] = if setup { crate::setup::SIZE } else { [1460., 900.] };
            let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(if setup { size(px(width), px(height)) } else { size(px(960.), px(660.)) }),
                titlebar: if cfg!(target_os = "macos") {
                    Some(TitlebarOptions {
                        appears_transparent: true,
                        ..Default::default()
                    })
                } else {
                    None
                },
                ..Default::default()
            };
            let (wake, repaints) = async_channel::bounded(1);
            let create = gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title("Revin");
                let ctx = ui::Context::new(Some(wake));
                let (tx, rx) = mpsc::channel();
                let output = Output {
                    tx,
                    ctx: ctx.clone(),
                };
                let workspace = Box::new(crate::workspace(&ctx, Host::new(rx)));
                super::surface::apply_theme_values(
                    workspace.prefs.theme,
                    ctx.zoom_factor(),
                    crate::theme::high_contrast(),
                    cx,
                );
                let view = cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    let mut icon = WindowIcon::default();
                    icon.set(window, &crate::art::window_icon());
                    let runtime = Runtime {
                        workspace,
                        focus,
                        fields: HashMap::new(),
                        field_rects: Vec::new(),
                        input: RawInput::default(),
                        active: false,
                        images: Images::default(),
                        timer: None,
                        anim_timer: None,
                        drawn: std::time::Instant::now(),
                        icon,
                        glass: None,
                    };
                    Surface::new(runtime, output, window, cx)
                });
                let weak = view.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.runtime.input.close = true;
                        wake_window(window, cx);
                    });
                    false
                });
                view
            });
            cx.spawn(async move |cx| {
                let (window, view) = match create.await {
                    Ok(pair) => pair,
                    Err(err) => {
                        eprintln!("Cannot open Revin: {err:#}");
                        cx.update(|cx| cx.quit());
                        return;
                    }
                };
                // A minimized window draws nothing, and neither does any window while the screen is
                // off, which Windows does not report. Sessions are looked after from here then.
                let hidden = view.clone();
                cx.spawn(async move |cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(500))
                            .await;
                        let done = window.update(cx, |_, window, cx| {
                            hidden.update(cx, |view, _| {
                                if !window.is_visible() || view.runtime.drawn.elapsed().as_secs() >= 2 {
                                    view.work_hidden(window);
                                }
                            });
                        });
                        if done.is_err() {
                            break;
                        }
                    }
                })
                .detach();
                while repaints.recv().await.is_ok() {
                    if window
                        .update(cx, |_, window, cx| {
                            view.update(cx, |view, cx| {
                                if !window.is_visible() || view.runtime.drawn.elapsed().as_secs() >= 2 {
                                    view.work_hidden(window);
                                }
                                wake_window(window, cx);
                            });
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        });
}

struct Field {
    state: AnyInputState,
    last_value: String,
    _subscription: Subscription,
}
pub(super) struct Runtime {
    workspace: Box<crate::App>,
    focus: FocusHandle,
    fields: HashMap<Id, Field>,
    field_rects: Vec<Rect>,
    input: RawInput,
    active: bool,
    images: Images,
    timer: Option<Task<()>>,
    anim_timer: Option<Task<()>>,
    drawn: std::time::Instant,
    icon: WindowIcon,
    glass: Option<crate::theme::Glass>,
}
fn modifiers(m: Modifiers) -> ui::Modifiers {
    ui::Modifiers {
        ctrl: m.control,
        mac_cmd: m.platform,
        command: if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        },
        alt: m.alt,
        shift: m.shift,
    }
}
impl Surface {
    /// Agents, queued prompts and alerts keep going while the window is minimized.
    fn work_hidden(&mut self, window: &Window) {
        self.output.ctx.input_mut(|input| input.focused = window.is_visible() && window.is_window_active());
        self.runtime.workspace.poll_background();
        if self.output.ctx.take_attention() && !self.runtime.workspace.desktop.focus.quiet {
            window.request_attention();
        }
    }
    fn field_changed(&mut self, id: Id, event: &InputEvent, value: String, cx: &mut Context<Self>) {
        let ctx = &self.output.ctx;
        match event {
            InputEvent::Change => {
                if let Some(field) = self.runtime.fields.get_mut(&id) {
                    field.last_value.clone_from(&value);
                }
                ctx.data_mut(|d| d.insert_temp(id.with("field"), Some(value)));
            }
            InputEvent::Focus => ctx.memory_mut(|m| m.focus = Some(id)),
            InputEvent::Blur => ctx.memory_mut(|m| {
                if m.has_focus(id) {
                    m.focus = None;
                }
            }),
            _ => return,
        };
        cx.notify();
        ctx.request_repaint();
    }
    fn controls(
        &mut self,
        mut root: Div,
        controls: Vec<ui::Control>,
        overlay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let zoom = self.output.ctx.zoom_factor();
        let focus_request = self.output.ctx.memory(|m| m.focus_request);
        for control in controls {
            let id = control.id;
            let info = control.info;
            let label = info.label;
            let r = control.rect;
            let clip = control.clip;
            let container = div()
                .absolute()
                .left(px(clip.left() * zoom))
                .top(px(clip.top() * zoom))
                .w(px(clip.width() * zoom))
                .h(px(clip.height() * zoom))
                .overflow_hidden()
                .opacity(control.opacity);
            let slot = div()
                .absolute()
                .left(px((r.left() - clip.left()) * zoom))
                .top(px((r.top() - clip.top()) * zoom))
                .w(px(r.width() * zoom))
                .h(px(r.height() * zoom));
            let activate = cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.is_keyboard() {
                    this.runtime.input.events.push(Event::Activate(id));
                    wake_window(window, cx);
                }
            });
            let element = match control.kind {
                Kind::Button => {
                    let button = Button::new(("control", id.value()))
                        .size_full()
                        .py_0()
                        .disabled(!info.enabled)
                        .accessibility_label(label.clone())
                        .label(label)
                        .on_click(activate);
                    if r.height() < 30. {
                        button.xsmall().into_any_element()
                    } else {
                        button.small().into_any_element()
                    }
                }
                Kind::Target => div()
                    .id(("target", id.value()))
                    .role(match info.role {
                        ui::Role::Button => Role::Button,
                        ui::Role::Tab => Role::Tab,
                    })
                    .aria_label(label)
                    .aria_selected(info.selected)
                    .aria_disabled(!info.enabled)
                    .size_full()
                    .focusable()
                    .on_click(activate)
                    .into_any_element(),
                Kind::Field {
                    value,
                    hint,
                    multi,
                    masked,
                    frame,
                    size,
                } => {
                    let entry = self.runtime.fields.entry(id).or_insert_with(|| {
                        if multi {
                            let state = cx.new(|cx| TextareaState::new(window, cx));
                            let sub = cx.subscribe_in(
                                &state,
                                window,
                                move |this, state, event, _, cx| {
                                    this.field_changed(
                                        id,
                                        event,
                                        state.read(cx).value().to_string(),
                                        cx,
                                    )
                                },
                            );
                            Field {
                                state: state.into(),
                                last_value: String::new(),
                                _subscription: sub,
                            }
                        } else {
                            let state = cx.new(|cx| InputState::new(window, cx).masked(masked));
                            let sub = cx.subscribe_in(
                                &state,
                                window,
                                move |this, state, event, _, cx| {
                                    this.field_changed(
                                        id,
                                        event,
                                        state.read(cx).value().to_string(),
                                        cx,
                                    )
                                },
                            );
                            Field {
                                state: state.into(),
                                last_value: String::new(),
                                _subscription: sub,
                            }
                        }
                    });
                    let sync_value = entry.last_value != value;
                    if sync_value {
                        entry.last_value.clone_from(&value);
                    }
                    let state = &entry.state;
                    let requested = focus_request == Some(id)
                        && (!overlay || control.layer.order != ui::Order::Background);
                    if requested {
                        self.output.ctx.memory_mut(|m| m.focus_request = None);
                    }
                    let handle = state.focus_handle(cx);
                    let need_focus = requested && !handle.is_focused(window);
                    let element = if let Some(state) = state.as_input() {
                        state.update(cx, |field, cx| {
                            if sync_value && field.value().as_ref() != value {
                                field.set_value(value, window, cx);
                            }
                            if field.presentation().placeholder().as_ref() != hint {
                                field.set_placeholder(hint, window, cx);
                            }
                            if need_focus {
                                field.focus(window, cx);
                            }
                        });
                        let mut input = Input::new(state)
                            .appearance(frame)
                            .bordered(frame)
                            .disabled(!info.enabled)
                            .size_full()
                            .py_0()
                            .line_height(relative(1.2))
                            .text_size(px(size * zoom))
                            .aria_label(label);
                        if !frame {
                            input = input.px_0();
                        }
                        if r.height() < 30. || !frame {
                            input.xsmall().into_any_element()
                        } else {
                            input.small().into_any_element()
                        }
                    } else {
                        let state = state.as_textarea().unwrap();
                        state.update(cx, |field, cx| {
                            if sync_value && field.value().as_ref() != value {
                                field.set_value(value, window, cx);
                            }
                            if field.presentation().placeholder().as_ref() != hint {
                                field.set_placeholder(hint, window, cx);
                            }
                            if need_focus {
                                field.focus(window, cx);
                            }
                        });
                        Textarea::new(state)
                            .appearance(frame)
                            .bordered(frame)
                            .disabled(!info.enabled)
                            .size_full()
                            .text_size(px(size * zoom))
                            .aria_label(label)
                            .into_any_element()
                    };
                    if need_focus {
                        let view = cx.weak_entity();
                        let handle = handle.clone();
                        window.on_next_frame(move |window, cx| {
                            if !handle.is_focused(window) {
                                window.focus(&handle, cx);
                            }
                            let _ = view.update(cx, |_, cx| wake_window(window, cx));
                        });
                    }
                    element
                }
            };
            root = root.child(container.child(slot.child(element)));
        }
        root
    }
    fn key(
        &mut self,
        stroke: &Keystroke,
        pressed: bool,
        repeat: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = modifiers(stroke.modifiers);
        let editor = self.editor.focus_handle(cx).is_focused(window);
        let field_focused = self
            .runtime
            .fields
            .values()
            .any(|field| field.state.focus_handle(cx).is_focused(window));
        let key = Key::from_name(&stroke.key);
        let allow_in_text = m.command
            || m.alt
            || matches!(
                key,
                Some(Key::Escape | Key::Tab | Key::Enter | Key::ArrowUp | Key::ArrowDown)
            );
        if (editor || field_focused) && !allow_in_text {
            return;
        }
        if editor && matches!(key, Some(Key::Enter | Key::ArrowUp | Key::ArrowDown)) && !m.command {
            return;
        }
        let raw = &mut self.runtime.input;
        raw.modifiers = m;
        if let Some(key) = key {
            raw.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers: m,
            });
        }
        if pressed && self.runtime.focus.is_focused(window) {
            if m.command && key == Some(Key::V) {
                if let Some(s) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    raw.events.push(Event::Paste(s));
                }
            } else if !m.command
                && !m.alt
                && let Some(s) = &stroke.key_char
                && !s.chars().any(char::is_control)
            {
                raw.events.push(Event::Text(s.clone()));
            }
        }
        wake_window(window, cx);
    }
    fn position(&self, p: Point<Pixels>) -> ui::Pos2 {
        let z = self.output.ctx.zoom_factor();
        pos2(p.x.as_f32() / z, p.y.as_f32() / z)
    }
    fn over_slot(&self, pos: ui::Pos2) -> bool {
        self.frame
            .as_ref()
            .is_some_and(|frame| frame.regions.iter().any(|r| r.clip.contains(pos)))
            && !self
                .output
                .ctx
                .memory(|m| m.modal.is_some() || m.areas.iter().any(|(_, r)| r.contains(pos)))
    }
    /// A prompt that overflows scrolls itself.
    fn over_scroller(&self, pos: ui::Pos2) -> bool {
        self.over_slot(pos)
            && self.frame.as_ref().is_some_and(|frame| {
                frame.regions.iter().any(|r| {
                    r.clip.contains(pos)
                        && match &r.content {
                            Content::Prompt { value, .. } => {
                                value.lines().count() > 8 || value.len() > 900
                            }
                        }
                })
            })
    }
    fn over_field(&self, pos: ui::Pos2) -> bool {
        self.runtime.field_rects.iter().any(|r| r.contains(pos))
    }
    fn mouse_down(
        &mut self,
        e: &MouseDownEvent,
        skip_slots: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = self.position(e.position);
        if (skip_slots && self.over_slot(pos)) || self.over_field(pos) {
            return;
        }
        w.focus(&self.runtime.focus, cx);
        self.runtime.input.double = e.click_count == 2;
        self.runtime.input.events.push(Event::PointerButton {
            pos,
            button: if e.button == MouseButton::Right {
                ui::PointerButton::Secondary
            } else {
                ui::PointerButton::Primary
            },
            pressed: true,
            modifiers: modifiers(e.modifiers),
        });
        wake_window(w, cx);
    }
    fn mouse_up(
        &mut self,
        e: &MouseUpEvent,
        skip_slots: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = self.position(e.position);
        if ((skip_slots && self.over_slot(pos)) || self.over_field(pos))
            && !self.output.ctx.input(|i| i.pointer.down)
        {
            return;
        }
        self.runtime.input.double = e.click_count == 2;
        self.runtime.input.events.push(Event::PointerButton {
            pos,
            button: if e.button == MouseButton::Right {
                ui::PointerButton::Secondary
            } else {
                ui::PointerButton::Primary
            },
            pressed: false,
            modifiers: modifiers(e.modifiers),
        });
        wake_window(w, cx);
    }
    fn mouse_move(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.position(e.position);
        self.runtime.input.events.push(Event::PointerMoved(p));
        wake_window(w, cx);
    }
    fn scroll(
        &mut self,
        e: &ScrollEvent,
        skip_slots: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = self.position(e.position);
        if !skip_slots || !self.over_scroller(pos) {
            let d = e.delta.pixel_delta(px(32.));
            self.runtime.input.events.push(Event::PointerMoved(pos));
            self.runtime.input.events.push(Event::Scroll(
                vec2(d.x.as_f32(), d.y.as_f32()) / self.output.ctx.zoom_factor(),
            ));
            wake_window(w, cx);
        }
    }
    fn root(&self, viewport: Size<Pixels>, cursor: ui::CursorIcon, cx: &mut Context<Self>) -> Div {
        use ui::CursorIcon as C;
        let cursor = match cursor {
            C::PointingHand => CursorStyle::PointingHand,
            C::Text => CursorStyle::IBeam,
            C::ResizeHorizontal | C::ResizeEast | C::ResizeWest => CursorStyle::ResizeLeftRight,
            C::ResizeNorth | C::ResizeSouth => CursorStyle::ResizeUpDown,
            C::ResizeNorthWest | C::ResizeSouthEast => CursorStyle::ResizeUpLeftDownRight,
            C::ResizeNorthEast | C::ResizeSouthWest => CursorStyle::ResizeUpRightDownLeft,
            C::Default => CursorStyle::Arrow,
        };
        div()
            .w(viewport.width)
            .h(viewport.height)
            .relative()
            .overflow_hidden()
            .track_focus(&self.runtime.focus)
            .cursor(cursor)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                this.key(&e.keystroke, true, e.is_held, w, cx)
            }))
            .capture_key_up(cx.listener(|this, e: &KeyUpEvent, w, cx| {
                this.key(&e.keystroke, false, false, w, cx)
            }))
            .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, w, cx| {
                this.mouse_down(e, true, w, cx);
            }))
            .capture_any_mouse_up(cx.listener(|this, e: &MouseUpEvent, w, cx| {
                this.mouse_up(e, true, w, cx);
            }))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(0.7))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, _| {
                if this.frame.as_ref().is_some_and(|frame| !frame.regions.is_empty()) {
                    this.output
                        .send(super::Command::Files(paths.paths().to_vec()));
                }
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
                this.mouse_move(e, w, cx);
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, w, cx| {
                this.scroll(e, true, w, cx);
            }))
    }
    fn commands(
        &mut self,
        mut close: bool,
        commands: Vec<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ui::ResizeDirection as D;
        for command in commands {
            match command {
                Command::Copy(s) => cx.write_to_clipboard(ClipboardItem::new_string(s)),
                Command::CopyImage(bytes) => {
                    let format = match image::guess_format(&bytes) {
                        Ok(image::ImageFormat::Jpeg) => ImageFormat::Jpeg,
                        Ok(image::ImageFormat::WebP) => ImageFormat::Webp,
                        Ok(image::ImageFormat::Bmp) => ImageFormat::Bmp,
                        _ => ImageFormat::Png,
                    };
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(format, bytes)));
                }
                Command::Open(s) => cx.open_url(&s),
                Command::RequestUserAttention(_) => {
                    if !self.runtime.workspace.desktop.focus.quiet { window.request_attention(); }
                }
                Command::Minimized(true) => window.minimize_window(),
                Command::Maximized(value) if value != window.is_maximized() => window.zoom_window(),
                Command::StartDrag => {
                    start_drag(window);
                    self.output.ctx.input_mut(|i| {
                        i.pointer.down = false;
                        i.pointer.dragging = false;
                        i.pointer.drag_started = false;
                        i.pointer.was_dragging = false;
                        i.pointer.start = None;
                    });
                }
                Command::BeginResize(d) => window.start_window_resize(match d {
                    D::West => ResizeEdge::Left,
                    D::East => ResizeEdge::Right,
                    D::North => ResizeEdge::Top,
                    D::South => ResizeEdge::Bottom,
                    D::NorthWest => ResizeEdge::TopLeft,
                    D::NorthEast => ResizeEdge::TopRight,
                    D::SouthWest => ResizeEdge::BottomLeft,
                    D::SouthEast => ResizeEdge::BottomRight,
                }),
                Command::Close if !close => {
                    self.runtime.input.close = true;
                    wake_window(window, cx);
                }
                Command::CancelClose => close = false,
                Command::Icon(Some(icon)) => self.runtime.icon.set(window, &icon),
                _ => {}
            }
        }
        if close {
            window.remove_window();
        }
    }
}
impl Render for Surface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.runtime.drawn = std::time::Instant::now();
        let ctx = self.output.ctx.clone();
        let mut input = std::mem::take(&mut self.runtime.input);
        let size = window.viewport_size();
        let zoom = ctx.zoom_factor();
        input.screen_rect = Some(Rect::from_min_size(
            ui::Pos2::ZERO,
            vec2(size.width.as_f32(), size.height.as_f32()) / zoom,
        ));
        input.scale = window.scale_factor();
        input.maximized = window.is_maximized();
        input.focused = window.is_window_active();
        if self.runtime.active != input.focused {
            self.runtime.active = input.focused;
            input.events.push(Event::WindowFocused(input.focused));
        }
        let close = input.close;
        let app = &mut self.runtime.workspace;
        app.drain_native();
        // A click or key can change what its own frame has already drawn. One more frame shows the
        // result without waiting for the next event.
        let acted = input.events.iter().any(|event| {
            !matches!(event, Event::PointerMoved(_) | Event::Scroll(_))
        });
        let scene = ctx.run_ui(input, |ui| app.ui(ui, window));
        if let Some(request) = app.cloud_login.take_request() {
            cx.spawn(async move |weak, cx| {
                let result = request.run(cx).await;
                let _ = weak.update(cx, |surface, cx| {
                    surface.runtime.workspace.finish_cloud_login(result);
                    cx.notify();
                });
            }).detach();
        }
        if let Some(secret) = app.take_discord_secret() {
            cx.spawn(async move |weak, cx| {
                let result = secret.run(cx).await;
                let _ = weak.update(cx, |surface, cx| {
                    surface.runtime.workspace.finish_discord_secret(result);
                    cx.notify();
                });
            }).detach();
        }
        let repaint = ctx.take_repaint() | acted;
        let frame = app.frame();
        if frame.focus || self.frame.as_ref() != Some(&frame) {
            self.apply(frame, window, cx);
        }
        let glass = crate::theme::glass();
        if self.runtime.glass != glass {
            self.runtime.glass = glass;
            window.set_background_appearance(match glass {
                None => WindowBackgroundAppearance::Opaque,
                Some(crate::theme::Glass::Clear) => WindowBackgroundAppearance::Transparent,
                Some(crate::theme::Glass::Liquid) => WindowBackgroundAppearance::Blurred,
            });
        }
        self.commands(close, scene.commands, window, cx);
        self.runtime.images.update(scene.textures_delta, window);
        if let Some(delay) = scene.delay {
            let handle = window.window_handle();
            self.runtime.timer = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor().timer(delay).await;
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = weak.update(cx, |_, cx| wake_window(window, cx));
                });
            }));
        }
        self.runtime.fields.retain(|id, _| {
            scene
                .controls
                .iter()
                .any(|c| c.id == *id && matches!(c.kind, Kind::Field { .. }))
        });
        let modal = ctx.memory(|m| m.modal.is_some());
        let overlay = modal || ctx.memory(|m| m.popup.is_some());
        self.runtime.field_rects = scene
            .controls
            .iter()
            .filter(|c| {
                matches!(c.kind, Kind::Field { .. })
                    && (!modal || c.layer.order != ui::Order::Background)
            })
            .map(|c| c.clip)
            .collect();
        if repaint {
            window.request_animation_frame();
            let handle = window.window_handle();
            self.runtime.anim_timer = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = weak.update(cx, |_, cx| wake_window(window, cx));
                });
            }));
        } else {
            self.runtime.anim_timer = None;
        }
        let (base, front) = scene
            .controls
            .into_iter()
            .partition(|c| c.layer.order == ui::Order::Background);
        let mut root = self
            .root(size, scene.cursor, cx)
            .child(self.runtime.images.layer(scene.shapes, zoom));
        if !modal {
            root = self.controls(root, base, overlay, window, cx);
        }
        root = self.slots(root);
        if overlay {
            let blockers = ctx.memory(|m| {
                if m.modal.is_some() {
                    vec![ctx.content_rect()]
                } else {
                    m.areas.iter().map(|(_, r)| *r).collect()
                }
            });
            for r in blockers {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(r.left() * zoom))
                        .top(px(r.top() * zoom))
                        .w(px(r.width() * zoom))
                        .h(px(r.height() * zoom))
                        .occlude()
                        .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, w, cx| {
                            this.mouse_down(e, false, w, cx);
                        }))
                        .capture_any_mouse_up(cx.listener(|this, e: &MouseUpEvent, w, cx| {
                            this.mouse_up(e, false, w, cx);
                        }))
                        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
                            this.mouse_move(e, w, cx);
                        }))
                        .on_scroll(cx.listener(|this, e: &ScrollEvent, w, cx| {
                            this.scroll(e, false, w, cx);
                        })),
                );
            }
        }
        root = root.child(self.runtime.images.layer(scene.overlays, zoom));
        self.controls(root, front, overlay, window, cx)
    }
}
fn start_drag(window: &Window) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetCursorPos, GetWindowRect, HTCAPTION, PostMessageW, SC_MOVE, SW_RESTORE,
            SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow, WM_SYSCOMMAND,
        };
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let hwnd = raw.hwnd.get() as *mut _;
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let lparam =
                ((pt.y as i16 as u16 as usize) << 16 | (pt.x as i16 as u16 as usize)) as isize;
            if window.is_maximized() {
                ShowWindow(hwnd, SW_RESTORE);
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &mut r) != 0 {
                    let w = r.right - r.left;
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        pt.x - w / 2,
                        pt.y - 16,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            ReleaseCapture();
            PostMessageW(hwnd, WM_SYSCOMMAND, (SC_MOVE | HTCAPTION) as usize, lparam);
        }
    }
    #[cfg(not(windows))]
    window.start_window_move();
}
#[derive(Default)]
struct WindowIcon {
    #[cfg(windows)]
    handle: isize,
}
impl WindowIcon {
    fn set(&mut self, _window: &Window, _icon: &ui::IconData) {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            let Ok(handle) = HasWindowHandle::window_handle(_window) else {
                return;
            };
            let RawWindowHandle::Win32(raw) = handle.as_raw() else {
                return;
            };
            let hwnd = raw.hwnd.get() as *mut _;
            crate::tray::set_window(raw.hwnd.get());
            let mut pixels = _icon.rgba.clone();
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            let mask = vec![0u8; (_icon.width * _icon.height) as usize];
            // The window borrows the HICON until both icon sizes have been replaced.
            unsafe {
                let icon = CreateIcon(
                    std::ptr::null_mut(),
                    _icon.width as i32,
                    _icon.height as i32,
                    1,
                    32,
                    mask.as_ptr(),
                    pixels.as_ptr(),
                );
                if !icon.is_null() {
                    for size in [ICON_SMALL, ICON_BIG] {
                        SendMessageW(hwnd, WM_SETICON, size as usize, icon as isize);
                    }
                    if self.handle != 0 {
                        DestroyIcon(self.handle as _);
                    }
                    self.handle = icon as isize;
                }
            }
        }
    }
}
#[cfg(windows)]
impl Drop for WindowIcon {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(self.handle as _);
            }
        }
    }
}
