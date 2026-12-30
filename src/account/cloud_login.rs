//! Cloud sign-in is separate from the local CLI and the chat composer.
use super::*;
use cloud::api::VerifiedPat;

// GPUI indexes credentials by server. Only use Revin's own entry.
const KEYCHAIN: &str = "revin.devin-cloud";
const ACCOUNT: &str = "personal-access-token";

pub(crate) enum CloudLogin {
    Closed,
    Form {
        token: String,
        remember: bool,
        focus: bool,
        error: String,
    },
    Pending { request: Option<Request>, remember: bool },
}

pub(crate) enum Request {
    Restore,
    SignIn { token: String, remember: bool, previously_saved: bool },
    Forget { reopen: bool },
}

pub(crate) enum Outcome {
    SignedIn { pat: VerifiedPat, restored: bool, saved: bool, warning: Option<&'static str> },
    SignedOut { reopen: bool, deleted: bool },
}

impl CloudLogin {
    pub(crate) fn startup(remembered: bool) -> Self {
        if remembered && !cloud::api::configured() {
            Self::Pending { request: Some(Request::Restore), remember: true }
        } else {
            Self::Closed
        }
    }

    pub(super) fn logout(remembered: bool) -> Self {
        if remembered {
            Self::Pending { request: Some(Request::Forget { reopen: false }), remember: false }
        } else {
            Self::Closed
        }
    }

    pub(super) fn switch_to_cloud(&mut self) {
        if let Self::Pending { request: Some(Request::Forget { reopen }), .. } = self {
            *reopen = true;
        } else {
            self.open();
        }
    }

    pub(crate) fn open(&mut self) {
        *self = Self::form(String::new(), true);
    }

    fn form(error: String, remember: bool) -> Self {
        Self::Form { token: String::new(), remember, focus: true, error }
    }

    pub(crate) fn is_open(&self) -> bool {
        !matches!(self, Self::Closed)
    }

    pub(crate) fn take_request(&mut self) -> Option<Request> {
        match self {
            Self::Pending { request, .. } => request.take(),
            _ => None,
        }
    }
}

impl Request {
    pub(crate) async fn run(self, cx: &mut gpui_kit::AsyncApp) -> Result<Outcome, String> {
        let restored = matches!(self, Self::Restore);
        let (token, remember, previously_saved) = match self {
            Self::Forget { reopen } => {
                let deleted = cx.update(|cx| cx.delete_credentials(KEYCHAIN)).await.is_ok();
                return Ok(Outcome::SignedOut { reopen, deleted });
            }
            Self::Restore => {
                let entry = cx.update(|cx| cx.read_credentials(KEYCHAIN)).await
                    .map_err(|_| "Could not unlock the system keychain. Sign in again.")?;
                let token = entry.filter(|(name, _)| name == ACCOUNT)
                    .and_then(|(_, bytes)| String::from_utf8(bytes).ok())
                    .ok_or("Saved token unavailable. Sign in again.")?;
                (token, true, true)
            }
            Self::SignIn { token, remember, previously_saved } => (token, remember, previously_saved),
        };

        let pat = cx.background_executor().spawn(async move {
            VerifiedPat::check(token)
        }).await?;
        let mut saved = restored;
        let mut warning = None;
        if remember && !restored {
            saved = cx.update(|cx| cx.write_credentials(KEYCHAIN, ACCOUNT, pat.bytes())).await.is_ok();
            if !saved {
                warning = Some("Could not save to the system keychain. Signed in for this session only.");
            }
        }
        if !saved && previously_saved && cx.update(|cx| cx.delete_credentials(KEYCHAIN)).await.is_err() {
            warning = Some("Could not remove the previous token from the system keychain.");
        }
        Ok(Outcome::SignedIn { pat, restored, saved, warning })
    }
}

impl CloudLogin {
    pub(crate) fn show(&mut self, ui: &mut Ui, area: Rect, previously_saved: bool) {
        let p = ui.painter().clone();
        p.rect_filled(area, 0, theme::bg());
        let center = area.center();
        let width = (area.width() - 48.).clamp(200., 350.);
        let row = |dy, h| Rect::from_center_size(center + vec2(0., dy), vec2(width, h));
        let Self::Form { token, remember, focus, error } = self else {
            ui.put(row(0., 24.), Spinner::new().size(20.).color(theme::sub()));
            return;
        };
        art::revin_logo_sized(&p, center - vec2(0., 157.), 54., theme::fg());
        p.text(center - vec2(0., 100.), Align2::CENTER_CENTER, "Sign in to Devin Cloud",
            semi(17.), theme::fg());
        p.text(row(-53., 18.).left_center(), Align2::LEFT_CENTER, "Personal access token",
            semi(13.), theme::fg());
        let help_r = Rect::from_min_size(row(-53., 24.).right_top() - vec2(96., 0.), vec2(96., 24.));
        if ui.put(help_r, Button::new(RichText::new("Get a token").color(theme::primary())).small().frame(false))
            .on_hover_text("Devin settings > Devin API > PATs").clicked()
        {
            cloud::open_url("https://docs.devin.ai/api-reference/personal-access-tokens");
        }
        let field = ui.put(row(-19., 36.), TextEdit::password(token)
            .id(Id::unique("cloud_pat")).hint_text("Paste your cog_ token"));
        if std::mem::take(focus) {
            field.request_focus();
        }
        if field.changed() {
            error.clear();
        }
        ui.put(row(25., 24.), Checkbox::new(remember, "Remember me"))
            .on_hover_text("Store this token in the system keychain on this device");
        let sign_in = ui.put(row(72., 38.), Button::new(RichText::new("Sign in")
            .font(semi(13.)).color(theme::solid_bg())).fill(theme::fg()));
        let cancel = ui.put(row(116., 34.), Button::new("Cancel").frame(false));
        if !error.is_empty() {
            let text = p.layout(error.clone(), FontId::proportional(13.), theme::red(), width);
            p.galley(row(148., 12.).min, text, theme::red());
        }
        if cancel.clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
            *self = Self::Closed;
        } else if sign_in.clicked() || (field.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
            *self = Self::Pending {
                request: Some(Request::SignIn {
                    token: token.trim().to_owned(),
                    remember: *remember,
                    previously_saved,
                }),
                remember: *remember,
            };
        }
    }
}

impl App {
    pub(crate) fn finish_cloud_login(&mut self, result: Result<Outcome, String>) {
        let CloudLogin::Pending { remember, .. } = self.cloud_login else { return };
        self.cloud_login = CloudLogin::Closed;
        match result {
            Err(error) => self.cloud_login = CloudLogin::form(error, remember),
            Ok(Outcome::SignedOut { reopen, deleted }) => {
                if !deleted {
                    self.notice = "Signed out. Could not remove the saved token from the system keychain.".into();
                }
                if reopen {
                    self.cloud_login.open();
                }
            }
            Ok(Outcome::SignedIn { pat, restored, saved, warning }) => {
                pat.activate();
                self.cloud = Default::default();
                self.cloud.refresh(self.ctx.clone());
                self.prefs.cloud.remember_login = saved;
                if !restored && self.choosing_workspace() {
                    self.enter_workspace(SendTarget::Cloud, "");
                } else if !restored {
                    self.set_send_target(SendTarget::Cloud);
                }
                if let Some(message) = warning {
                    self.notice = message.into();
                }
            }
        }
        self.ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(login: &mut CloudLogin, ctx: &Context, key: Option<Key>) -> Scene {
        let events = key.map(|key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }).into_iter().collect();
        let mut scene = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
            login.show(ui, ui.max_rect(), false);
        });
        scene.textures_delta.clear();
        scene
    }

    #[test]
    fn token_input_is_masked_and_submitted_once() {
        let ctx = Context::default();
        let mut login = CloudLogin::form(String::new(), false);
        let scene = render(&mut login, &ctx, None);
        assert!(scene.controls.iter().any(|c| matches!(c.kind, Kind::Field { masked: true, .. })));
        ctx.data_mut(|d| d.insert_temp(Id::unique("cloud_pat").with("field"), Some(" cog_example ".to_string())));
        render(&mut login, &ctx, Some(Key::Enter));
        let Some(Request::SignIn { token, remember, .. }) = login.take_request() else {
            panic!("expected a sign-in request");
        };
        assert!(token == "cog_example");
        assert!(!remember);
        assert!(login.take_request().is_none());
    }

    #[test]
    fn cancel_discards_the_token_and_logout_only_deletes_a_saved_login() {
        let ctx = Context::default();
        let mut login = CloudLogin::form(String::new(), true);
        render(&mut login, &ctx, None);
        render(&mut login, &ctx, Some(Key::Escape));
        assert!(!login.is_open());
        assert!(login.take_request().is_none());
        assert!(!CloudLogin::logout(false).is_open());
        let mut logout = CloudLogin::logout(true);
        logout.switch_to_cloud();
        assert!(matches!(logout.take_request(), Some(Request::Forget { reopen: true })));
    }
}
