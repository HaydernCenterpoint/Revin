//! Use the default browser on Linux, including native Wayland sessions.
use super::*;
#[path = "browser_start.rs"]
mod start;

#[derive(Default)]
pub struct Browser {
    pub split: bool,
    address: String,
    error: String,
}

impl App {
    /// There is no embedded browser here, so the system's own viewer shows the file.
    pub fn show_media(&mut self, path: &std::path::Path) {
        let mut cmd = std::process::Command::new("xdg-open");
        if let Err(error) = cmd.arg(path).spawn() {
            self.notice = format!("Could not show the file: {error}");
        }
    }

    pub fn browse(&mut self, url: &str) {
        if url.is_empty() {
            self.desktop.browser.split = self.chatting;
            self.goto_view(View::Browser);
        } else {
            platform::open_url(url);
        }
    }
}

impl Browser {
    fn show_start_page(&self) -> bool {
        true
    }

    fn valid_address(&self) -> bool {
        let url = self.address.trim();
        url.starts_with("https://") || url.starts_with("http://")
    }

    fn go(&mut self, _ctx: &Context) {
        if self.valid_address() {
            self.error.clear();
            platform::open_url(self.address.trim());
        } else {
            self.error = "Enter a full http:// or https:// address.".into();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        _frame: &gpui_kit::Window,
        area: Rect,
        chatting: bool,
    ) -> Option<String> {
        let mut panel = child(ui, area.shrink(12.), "browser");
        panel.heading("Open in your default browser");
        let address = panel.add(
            TextEdit::singleline(&mut self.address)
                .align(Align2::LEFT_CENTER)
                .font(FontId::proportional(13.))
                .desired_width(f32::INFINITY)
                .hint_text("https:// or http://localhost:port"),
        );
        let url = self.address.trim();
        let valid = self.valid_address();
        if panel.add_enabled(valid, Button::new("Open")).clicked()
            || (valid && address.lost_focus() && panel.input(|i| i.key_pressed(Key::Enter)))
        {
            platform::open_url(url);
        }
        if chatting {
            panel.toggle_value(&mut self.split, "Side by side");
        }
        if panel
            .add_enabled(valid, Button::new("Attach URL to draft"))
            .clicked()
        {
            return Some(url.to_owned());
        }
        None
    }
}
