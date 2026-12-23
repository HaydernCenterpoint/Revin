//! Native browser child window. Page content is only added to a draft on request.
use super::*;
#[path = "browser_start.rs"]
mod start;
use snapicon::Icon;
use std::{path::Path, sync::mpsc};
use wry::{
    WebView, WebViewBuilder,
    dpi::{PhysicalPosition, PhysicalSize},
};

#[derive(Default)]
pub struct Browser {
    device: Device,
    landscape: bool,
    view: Option<WebView>,
    address: String,
    navigate: bool,
    visible: bool,
    bounds: Option<wry::Rect>,
    error: String,
    location: Option<mpsc::Receiver<String>>,
    selection: Option<mpsc::Receiver<String>>,
    pub split: bool,
    player: Option<media::Player>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Device {
    #[default]
    Fit,
    Phone,
    Tablet,
}

impl Device {
    fn viewport(self, area: Rect, landscape: bool) -> Rect {
        let portrait = match self {
            Self::Fit => return area,
            Self::Phone => vec2(390., 844.),
            Self::Tablet => vec2(768., 1024.),
        };
        let size = if landscape {
            vec2(portrait.y, portrait.x)
        } else {
            portrait
        };
        Rect::from_center_size(area.center(), size.min(area.size()))
    }
}

fn web_url(address: &str) -> bool {
    address.parse::<wry::http::Uri>().is_ok_and(|uri| {
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.host().is_some_and(|host| !host.is_empty())
            && !uri.authority().is_some_and(|a| a.as_str().contains('@'))
    })
}

/// What people type as an address: "github.com" and "localhost:3000" work without http.
fn complete(address: &str) -> Option<String> {
    let address = address.trim();
    if address.contains("://") {
        return Some(address.to_owned()).filter(|address| web_url(address));
    }
    let uri: wry::http::Uri = format!("http://{address}").parse().ok()?;
    let host = uri.host()?.trim_matches(['[', ']']);
    // Servers on this computer or in the local network rarely have a certificate.
    let local = host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok();
    if !local && !host.trim_matches('.').contains('.') {
        return None;
    }
    let scheme = if local { "http" } else { "https" };
    Some(format!("{scheme}://{address}")).filter(|address| web_url(address))
}

// A one-shot picker. Read only visible text and the element's position, never input values.
const PICK: &str = r#"
(() => {
    window.__devinPickController?.abort();
    const controller = new AbortController();
    window.__devinPickController = controller;
    window.__devinPicked = null;
    const previous = document.documentElement.style.cursor;
    document.documentElement.style.cursor = 'crosshair';
    controller.signal.onabort = () => document.documentElement.style.cursor = previous;
    document.addEventListener('keydown', event => {
        if (event.key === 'Escape') controller.abort();
    }, {capture: true, signal: controller.signal});
    document.addEventListener('click', event => {
        event.preventDefault();
        event.stopImmediatePropagation();
        controller.abort();
        const element = event.target;
        const box = element.getBoundingClientRect();
        window.__devinPicked = [location.origin + location.pathname,
            element.localName + (element.id ? '#' + element.id : ''),
            'x ' + Math.round(box.x) + ', y ' + Math.round(box.y) +
            ', width ' + Math.round(box.width) + ', height ' + Math.round(box.height),
            (element.innerText || '').slice(0, 3000)].join('\n');
    }, {capture: true, signal: controller.signal});
})()
"#;

impl App {
    /// Shows a picture, video or sound next to what is open now.
    pub fn show_media(&mut self, path: &Path) {
        let browser = &mut self.desktop.browser;
        if browser.player.is_none() {
            match media::Player::start() {
                Ok(player) => browser.player = Some(player),
                Err(error) => {
                    self.notice = format!("Could not show the file: {error}");
                    return;
                }
            }
        }
        browser.address = path.display().to_string();
        browser.navigate = true;
        browser.split = self.chatting;
        if self.view == View::Split {
            self.right_tab = RightTab::Browser;
        } else {
            self.goto_view(View::Browser);
        }
    }

    pub fn browse(&mut self, url: &str) {
        let browser = &mut self.desktop.browser;
        if !url.is_empty() {
            browser.address = url.to_owned();
            browser.navigate = true;
            browser.split = false;
        } else {
            browser.split = self.chatting;
        }
        self.goto_view(View::Browser);
    }
}

fn toolbar_button(ui: &mut Ui, icon: Icon, label: &str, active: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(26., 28.), Sense::click());
    selection_fill(ui, r, &response, active);
    art::icon_resp(ui, r.center(), icon, 15., theme::fg2(), &response);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    response.on_hover_text(label)
}

impl Browser {
    fn show_start_page(&self) -> bool {
        self.view.is_none() && !self.navigate
    }

    fn go(&mut self, ctx: &Context) {
        self.navigate = true;
        ctx.request_repaint();
    }

    pub fn visibility(&mut self, visible: bool) {
        if visible != self.visible
            && let Some(view) = &self.view
        {
            let _ = view.set_visible(visible);
            self.visible = visible;
        }
    }

    fn open(
        &mut self,
        frame: &gpui_kit::Window,
        ctx: &Context,
        bounds: wry::Rect,
    ) -> Result<(), String> {
        let path = Path::new(self.address.trim());
        let media = self.player.as_ref().filter(|_| path.is_absolute() && media::is_media(path) && path.is_file());
        let url = match media {
            Some(player) => player.address(path),
            None => {
                self.address = complete(&self.address)
                    .ok_or("That is not a web address. Try one like github.com or localhost:3000.")?;
                self.address.clone()
            }
        };
        if let Some(view) = &self.view {
            return view.load_url(&url).map_err(|e| e.to_string());
        }
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        let mut profile =
            wry::WebContext::new(Some(platform::app_dir().join("Browser")));
        let view = WebViewBuilder::new_with_web_context(&mut profile)
            .with_url(&url)
            .with_bounds(bounds)
            .with_navigation_handler(|url| web_url(&url))
            .with_on_page_load_handler(move |_, url| {
                let _ = tx.send(url);
                repaint.request_repaint();
            })
            .build_as_child(frame)
            .map_err(|e| format!("Could not open the embedded browser. {e}"))?;
        self.view = Some(view);
        self.visible = true;
        self.location = Some(rx);
        Ok(())
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        frame: &gpui_kit::Window,
        area: Rect,
        chatting: bool,
    ) -> Option<String> {
        let mut panel = child(ui, area.shrink(8.), "browser");
        if theme::desktop() {
            panel.painter().rect_filled(area, 0, theme::bg());
            panel.spacing_mut().interact_size.y = 28.;
            panel.spacing_mut().item_spacing.x = 3.;
        }
        let ui = &mut panel;
        if let Some(rx) = &self.location
            && let Some(address) = rx.try_iter().last()
        {
            let file = self.player.as_ref().and_then(|player| player.file(&address));
            self.address = file.map_or(address, |file| file.display().to_string());
        }
        let mut selected = None;
        if let Some(rx) = &self.selection
            && let Ok(result) = rx.try_recv()
        {
            self.selection = None;
            selected = serde_json::from_str::<String>(&result)
                .ok()
                .filter(|s| !s.is_empty());
            if selected.is_none() {
                self.error = "Pick an element or select text on this page first.".into();
            }
        }
        ui.horizontal(|ui| {
            if let Some(view) = &self.view {
                for (label, direction) in [("Back", -1.), ("Forward", 1.)] {
                    let (r, response) = ui.allocate_exact_size(vec2(24., 28.), Sense::click());
                    selection_fill(ui, r, &response, false);
                    art::chevron(ui.painter(), r.center(), vec2(direction, 0.), theme::fg2());
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                    if response.on_hover_text(label).clicked() {
                        let _ = if direction < 0. {
                            view.go_back()
                        } else {
                            view.go_forward()
                        };
                    }
                }
                if toolbar_button(ui, Icon::Refresh, "Reload", false).clicked() {
                    let _ = view.reload();
                }
            }
            let (field, _) = ui.allocate_exact_size(
                vec2((ui.available_width() - 42.).max(48.), 28.),
                Sense::hover(),
            );
            ui.painter().rect_filled(field, 7, theme::desktop_card());
            let address = ui.place(
                field.shrink2(vec2(8., 0.)),
                TextEdit::singleline(&mut self.address)
                    .frame(Frame::NONE)
                    .align(Align2::LEFT_CENTER)
                    .font(FontId::proportional(13.))
                    .desired_width(f32::INFINITY)
                    .hint_text("github.com or localhost:3000"),
            );
            self.navigate |= ui.button("Go").clicked()
                || (address.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.device, Device::Fit, "Fit");
            ui.selectable_value(&mut self.device, Device::Phone, "Phone");
            ui.selectable_value(&mut self.device, Device::Tablet, "Tablet");
            if self.device != Device::Fit && toolbar_button(ui, Icon::Repeat, "Landscape", self.landscape).clicked() {
                self.landscape = !self.landscape;
            }
            if chatting && toolbar_button(ui, Icon::PanelLeft, "Side by side", self.split).clicked() {
                self.split = !self.split;
            }
            if let Some(view) = &self.view {
                let pick = toolbar_button(ui, Icon::Search, "Pick element", false)
                    .on_hover_text("Click an element on the page, then attach it. Esc cancels.");
                if pick.clicked() {
                    self.error.clear();
                    if let Err(e) = view.evaluate_script(PICK) {
                        self.error = e.to_string();
                    }
                }
                if toolbar_button(ui, Icon::Paperclip, "Attach to draft", false).clicked() {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    self.error.clear();
                    match view.evaluate_script_with_callback(
                        "String(window.__devinPicked || window.getSelection().toString()).slice(0, 4000)",
                        move |data| {
                            let _ = tx.send(data);
                            ctx.request_repaint();
                        },
                    ) {
                        Ok(()) => self.selection = Some(rx),
                        Err(e) => self.error = e.to_string(),
                    }
                }
            }
            if web_url(&self.address) && toolbar_button(ui, Icon::ExternalLink, "Open externally", false).clicked() {
                platform::open_url(&self.address);
            }
            if self.view.is_some() && toolbar_button(ui, Icon::Close, "Close page", false).clicked() {
                *self = Self {
                    split: self.split,
                    player: self.player.take(),
                    ..Self::default()
                };
            }
        });
        if !self.error.is_empty() {
            ui.colored_label(theme::amber(), &self.error);
        }
        let available = ui.available_rect_before_wrap();
        if !available.is_positive() {
            self.visibility(false);
            return selected;
        }
        let r = self.device.viewport(available, self.landscape);
        if self.device != Device::Fit {
            ui.painter().rect_filled(available, 0, theme::chrome());
            ui.painter().rect_stroke(r.expand(1.), 0, Stroke::new(1., theme::border()), StrokeKind::Inside);
        }
        let scale = ui.ctx().pixels_per_point();
        let bounds = wry::Rect {
            position: PhysicalPosition::new((r.left() * scale) as i32, (r.top() * scale) as i32)
                .into(),
            size: PhysicalSize::new((r.width() * scale) as u32, (r.height() * scale) as u32).into(),
        };
        if std::mem::take(&mut self.navigate) {
            self.error = self.open(frame, ui.ctx(), bounds).err().unwrap_or_default();
            ui.ctx().request_repaint();
        }
        if let Some(view) = &self.view
            && self.bounds != Some(bounds)
        {
            match view.set_bounds(bounds) {
                Ok(()) => self.bounds = Some(bounds),
                Err(e) => self.error = e.to_string(),
            }
        }
        selected
    }
}

#[test]
fn device_previews_are_centered_and_clipped_to_the_panel() {
    let panel = rect(pos2(300., 60.), 900., 600.);
    let phone = Device::Phone.viewport(panel, false);
    assert_eq!(phone.center(), panel.center());
    assert_eq!(phone.size(), vec2(390., 600.));
    assert_eq!(Device::Phone.viewport(panel, true).size(), vec2(844., 390.));
    assert_eq!(
        Device::Tablet.viewport(panel, false).size(),
        vec2(768., 600.)
    );
    assert_eq!(Device::Fit.viewport(panel, true), panel);
}

#[test]
fn only_web_pages_are_navigable() {
    assert!(web_url("http://localhost:3000/test"));
    assert!(web_url("https://app.devin.ai/bots"));
    assert!(!web_url("file:///C:/Windows"));
    assert!(!web_url("javascript:alert(1)"));
}

#[test]
fn typed_addresses_are_completed() {
    for (typed, address) in [
        (" github.com ", "https://github.com"),
        ("docs.rs/egui?q=a#b", "https://docs.rs/egui?q=a#b"),
        ("localhost:3000/x", "http://localhost:3000/x"),
        ("127.0.0.1:8080", "http://127.0.0.1:8080"),
        ("[::1]:5173", "http://[::1]:5173"),
        ("http://example.com", "http://example.com"),
    ] {
        assert_eq!(complete(typed).as_deref(), Some(address), "{typed}");
    }
    for typed in ["", "hello", "two words", "javascript:alert(1)", "file:///C:/Windows", "C:\\Windows", "me@site.com"] {
        assert_eq!(complete(typed), None, "{typed}");
    }
}
