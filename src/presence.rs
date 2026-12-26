//! Discord Rich Presence. It talks to the Discord app on this computer and shares only the lines
//! the user wrote in Settings.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{self, Read, Write},
    process::Stdio,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

/// Discord drops updates that come faster.
const PACE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(15);
const MAX_FRAME: usize = 256 * 1024;
/// Revin's own application on Discord. The ID is public: Discord shows it to everyone.
const REVIN: &str = "1414504150275719218";
/// The pictures come from the repository, so nobody has to upload them.
const PICTURES: &str = "https://raw.githubusercontent.com/HaydernCenterpoint/Revin/main/assets/discord";
/// Discord keeps a picture for as long as its link stays the same. Raise this when a picture changes.
const PICTURES_VERSION: u32 = 2;
const HELP: &str = "https://discord.com/developers/applications";
const WORDS: &str = "{status} {model} {agent} {tokens} {month} {sessions} {project}";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub on: bool,
    pub app_id: String,
    pub first: String,
    pub second: String,
    pub timer: bool,
    pub button: String,
    pub link: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            on: false,
            app_id: String::new(),
            first: "{status}".into(),
            second: "{model} · {month} tokens this month".into(),
            timer: true,
            button: String::new(),
            link: String::new(),
        }
    }
}

impl Settings {
    /// An application of the user's own, or else Revin's.
    fn id(&self) -> &str {
        Some(self.app_id.trim()).filter(|id| !id.is_empty()).unwrap_or(REVIN)
    }

    fn valid_id(&self) -> bool {
        let id = self.id();
        (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
    }
}

/// What the app is doing. The words of the templates come from here.
#[derive(Clone, Default, Debug, PartialEq)]
struct Now {
    mood: usize,
    status: String,
    model: String,
    agent: String,
    tokens: String,
    month: String,
    sessions: String,
    project: String,
}

/// Names of the pictures in the Discord application, by mood, and the logo.
const ART: [&str; 3] = ["otter_idle", "otter_working", "otter_waiting"];
const LOGO: &str = "revin";

/// Fills a template. Parts between " · " that have an unknown value are left out.
fn fill(template: &str, now: &Now) -> String {
    let words = [
        ("{status}", &now.status),
        ("{model}", &now.model),
        ("{agent}", &now.agent),
        ("{tokens}", &now.tokens),
        ("{month}", &now.month),
        ("{sessions}", &now.sessions),
        ("{project}", &now.project),
    ];
    let parts = template.split('·').map(str::trim).filter(|part| {
        !part.is_empty() && !words.iter().any(|(word, value)| value.is_empty() && part.contains(word))
    });
    let mut text = parts.collect::<Vec<_>>().join(" · ");
    for (word, value) in words {
        text = text.replace(word, value);
    }
    short(&text, 120)
}

fn activity(settings: &Settings, now: &Now, started: i64, art: &HashSet<String>) -> Value {
    let mut out = json!({ "type": 0, "instance": false });
    for (key, template) in [("details", &settings.first), ("state", &settings.second)] {
        let text = fill(template, now);
        // Discord refuses lines of one character.
        if text.chars().count() >= 2 {
            out[key] = json!(text);
        }
    }
    if settings.timer {
        out["timestamps"] = json!({ "start": started });
    }
    // Pictures uploaded to the user's own application win over those of the repository.
    let otter = ART[now.mood];
    let picture = |name: &str| {
        if art.contains(name) { name.to_owned() } else { format!("{PICTURES}/{name}.png?v={PICTURES_VERSION}") }
    };
    out["assets"] = json!({
        "large_image": picture(otter),
        "large_text": "Revin",
        "small_image": picture(LOGO),
        "small_text": now.status,
    });
    let (label, link) = (settings.button.trim(), settings.link.trim());
    if !label.is_empty() && (link.starts_with("https://") || link.starts_with("http://")) {
        out["buttons"] = json!([{ "label": short(label, 30), "url": link }]);
    }
    out
}

fn send(pipe: &mut impl Write, kind: u32, body: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(body.len() + 8);
    frame.extend(kind.to_le_bytes());
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body);
    pipe.write_all(&frame)?;
    pipe.flush()
}

/// Reads until `done` accepts a message. Pings are answered on the way.
fn wait(pipe: &mut (impl Read + Write), done: impl Fn(&Value) -> bool) -> Result<(), String> {
    for _ in 0..32 {
        let mut head = [0; 8];
        pipe.read_exact(&mut head).map_err(|_| "Discord closed the connection".to_owned())?;
        let kind = u32::from_le_bytes(head[..4].try_into().unwrap());
        let size = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
        if size > MAX_FRAME {
            return Err("Discord sent something unexpected".into());
        }
        let mut body = vec![0; size];
        pipe.read_exact(&mut body).map_err(|_| "Discord closed the connection".to_owned())?;
        if kind == 3 {
            send(pipe, 4, &body).map_err(|e| e.to_string())?;
            continue;
        }
        let message: Value = serde_json::from_slice(&body).unwrap_or_default();
        if kind == 2 {
            return Err(match message["code"].as_i64() {
                Some(4000) => "Discord does not know this Application ID".to_owned(),
                _ => format!("Discord refused: {}", message["message"].as_str().unwrap_or("no reason")),
            });
        }
        if message["evt"] == "ERROR" {
            return Err(message["data"]["message"].as_str().unwrap_or("Discord refused it").to_owned());
        }
        if done(&message) {
            return Ok(());
        }
    }
    Err("Discord did not answer".into())
}

fn hello(pipe: &mut (impl Read + Write), app_id: &str) -> Result<(), String> {
    let body = json!({ "v": 1, "client_id": app_id }).to_string();
    send(pipe, 0, body.as_bytes()).map_err(|e| e.to_string())?;
    wait(pipe, |message| message["evt"] == "READY")
}

fn publish(pipe: &mut (impl Read + Write), activity: &Value, nonce: u64) -> Result<(), String> {
    let nonce = nonce.to_string();
    let args = json!({ "pid": std::process::id(), "activity": activity });
    let body = json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce }).to_string();
    send(pipe, 1, body.as_bytes()).map_err(|e| e.to_string())?;
    wait(pipe, |message| message["nonce"] == nonce.as_str())
}

#[cfg(windows)]
type Pipe = fs::File;
#[cfg(not(windows))]
type Pipe = std::os::unix::net::UnixStream;

#[cfg(windows)]
fn open(index: u32) -> io::Result<Pipe> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\discord-ipc-{index}"))
}

#[cfg(not(windows))]
fn open(index: u32) -> io::Result<Pipe> {
    let root = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(std::env::var_os)
        .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    // Discord from Flatpak or Snap has its own folder.
    let mut result = Err(io::ErrorKind::NotFound.into());
    for folder in ["", "app/com.discordapp.Discord", "snap.discord"] {
        result = Pipe::connect(root.join(folder).join(format!("discord-ipc-{index}")));
        if let Ok(pipe) = &result {
            pipe.set_read_timeout(Some(Duration::from_secs(5)))?;
            pipe.set_write_timeout(Some(Duration::from_secs(5)))?;
            break;
        }
    }
    result
}

fn connect(app_id: &str) -> Result<Pipe, String> {
    let mut error = "Discord is not open".to_owned();
    for index in 0..10 {
        if let Ok(mut pipe) = open(index) {
            match hello(&mut pipe, app_id) {
                Ok(()) => return Ok(pipe),
                Err(e) => error = e,
            }
        }
    }
    Err(error)
}

/// The pictures that were uploaded to the application. Discord lists them for everyone.
fn uploaded(app_id: &str) -> HashSet<String> {
    let url = format!("https://discord.com/api/v10/oauth2/applications/{app_id}/assets");
    let mut curl = platform::curl();
    let out = curl
        .args(["-fsS", "--proto", "=https", "--max-time", "10", &url])
        .stdin(Stdio::null())
        .output();
    let list: Value = out.ok().and_then(|out| serde_json::from_slice(&out.stdout).ok()).unwrap_or_default();
    let names = list.as_array().into_iter().flatten();
    names.filter_map(|item| item["name"].as_str().map(str::to_owned)).collect()
}

type Wanted = Option<(Settings, Now)>;

#[derive(Clone, Default, PartialEq)]
struct Report {
    text: String,
    live: bool,
}

/// Keeps one connection and sends the newest state, at Discord's pace.
fn work(wanted: mpsc::Receiver<Wanted>, report: &Mutex<Report>, ctx: &Context, started: i64) {
    let mut now: Wanted = None;
    let mut link: Option<(Pipe, String, HashSet<String>)> = None;
    let mut shown = Value::Null;
    let mut nonce = 0;
    let tell = |text: &str, live: bool| {
        let new = Report { text: text.to_owned(), live };
        let mut report = report.lock().unwrap();
        if *report != new {
            *report = new;
            ctx.request_repaint();
        }
    };
    let mut pause = RETRY;
    loop {
        match wanted.recv_timeout(pause) {
            Ok(next) => now = next,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Ok(next) = wanted.try_recv() {
            now = next;
        }
        pause = RETRY;
        let Some((settings, state)) = &now else {
            // Closing the connection clears the card.
            link = None;
            shown = Value::Null;
            tell("", false);
            continue;
        };
        let app_id = settings.id();
        if link.as_ref().is_none_or(|(_, id, _)| id != app_id) {
            shown = Value::Null;
            link = None;
            match connect(app_id) {
                Ok(pipe) => link = Some((pipe, app_id.to_owned(), uploaded(app_id))),
                Err(error) => {
                    tell(&error, false);
                    continue;
                }
            }
        }
        let Some((pipe, _, art)) = &mut link else { continue };
        let next = activity(settings, state, started, art);
        if next != shown {
            nonce += 1;
            if let Err(error) = publish(pipe, &next, nonce) {
                tell(&error, false);
                link = None;
                pause = PACE;
                continue;
            }
            shown = next;
            std::thread::sleep(PACE);
            pause = Duration::from_millis(50);
        }
        tell("Showing on your Discord profile", true);
    }
}

pub struct Presence {
    tx: Option<Sender<Wanted>>,
    sent: Wanted,
    report: Arc<Mutex<Report>>,
    checked: Option<Instant>,
    started: i64,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            tx: None,
            sent: None,
            report: Arc::default(),
            checked: None,
            started: chrono::Utc::now().timestamp(),
        }
    }
}

impl App {
    fn presence_now(&self) -> Now {
        let chats = || std::iter::once(&self.chat).chain(self.background.iter().map(|tab| &tab.chat));
        let working = chats().filter(|chat| chat.waiting && chat.permissions.is_empty()).count();
        let asking = chats().find(|chat| !chat.permissions.is_empty());
        let chat = asking
            .or_else(|| chats().find(|chat| chat.waiting))
            .or_else(|| self.chatting.then_some(&self.chat));
        let status = match (asking.is_some(), working) {
            (true, _) => "Waiting for an answer".to_owned(),
            (_, 0) if self.view == View::Settings => "Tidying up the settings".to_owned(),
            (_, 0) if self.view == View::Review => "Reviewing pull requests".to_owned(),
            (_, 0) if chat.is_some() => "Talking to an agent".to_owned(),
            (_, 0) => "Planning the next move".to_owned(),
            (_, 1) => "An agent is coding".to_owned(),
            (_, n) => format!("{n} agents are coding"),
        };
        let (mut model, mut agent) = (String::new(), String::new());
        if let Some(chat) = chat {
            let setting = &chat.config.model;
            let choice = setting.choices.iter().find(|choice| choice.value == setting.current);
            model = choice.map_or_else(|| setting.current.clone(), |choice| choice.name.clone());
            agent = match &chat.backend {
                agent::Backend::Acp { name, .. } => name.clone(),
                agent::Backend::Aicore => "aicore".into(),
                agent::Backend::Cloud => "Devin Cloud".into(),
                _ => "Devin".into(),
            };
        }
        let tokens = &self.desktop.tokens;
        let number = |models| match tokens::sum(models).total() {
            0 => String::new(),
            total => tokens::short_number(total),
        };
        Now {
            mood: if asking.is_some() { 2 } else { usize::from(working > 0) },
            status,
            model,
            agent,
            tokens: number(&tokens.models(None)),
            month: number(&tokens.models(Some(self.this_month()))),
            sessions: working.to_string(),
            project: if self.folder == platform::no_project() { String::new() } else { model_picker::folder_name(&self.folder) },
        }
    }

    pub(super) fn poll_presence(&mut self) {
        let presence = &self.desktop.presence;
        if presence.checked.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let settings = &self.prefs.desktop.presence;
        let on = settings.on && settings.valid_id();
        let wanted = on.then(|| (settings.clone(), self.presence_now()));
        if on {
            self.desktop.tokens.refresh(&self.ctx);
        }
        let presence = &mut self.desktop.presence;
        presence.checked = Some(Instant::now());
        if wanted == presence.sent {
            return;
        }
        let tx = presence.tx.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let (report, ctx, started) = (presence.report.clone(), self.ctx.clone(), presence.started);
            std::thread::spawn(move || work(rx, &report, &ctx, started));
            tx
        });
        let _ = tx.send(wanted.clone());
        presence.sent = wanted;
    }

    pub(super) fn presence_settings(&mut self, ui: &mut Ui) {
        let before = self.prefs.desktop.presence.clone();
        let now = self.presence_now();
        let report = self.desktop.presence.report.lock().unwrap().clone();
        let p = &mut self.prefs.desktop.presence;
        app_settings::switch(
            ui,
            "Show Revin on Discord",
            "Your Discord profile shows the two lines below while Revin is open",
            &mut p.on,
        );
        let mut link = None;
        let mut export = false;
        if p.on {
            let field = |ui: &mut Ui, title: &str, about: &str, hint: &str, text: &mut String| {
                let width = (ui.available_width() * 0.5).min(330.);
                let slot = desktop::settings_row(ui, title, about, width);
                let edit = TextEdit::singleline(text).id_salt(title).hint_text(hint);
                ui.place(slot, edit.desired_width(slot.width()));
            };
            field(ui, "First line", "What Revin is doing", "{status}", &mut p.first);
            field(ui, "Second line", "Leave it empty to hide it", "{model}", &mut p.second);
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "You can use {WORDS}. A part between dots is left out when there is nothing to say. {{project}} shows the name of your folder to others."
                    ))
                    .size(12.)
                    .color(theme::sub()),
                )
                .wrap(),
            );
            ui.add_space(4.);
            app_settings::switch(ui, "Show the time", "How long Revin has been open", &mut p.timer);
            field(ui, "Button", "Optional. Others see it, you do not", "Get Revin", &mut p.button);
            field(ui, "Button link", "Where the button leads", "https://…", &mut p.link);
            ui.add_space(8.);
            preview(ui, p, &now);
            ui.add_space(8.);
            let (text, ink) = if !p.valid_id() {
                ("An Application ID has 17 to 20 digits.".to_owned(), theme::amber())
            } else if report.text.is_empty() {
                ("Connecting to Discord…".to_owned(), theme::sub())
            } else {
                (report.text.clone(), if report.live { theme::green() } else { theme::amber() })
            };
            ui.add(Label::new(RichText::new(text).size(12.5).color(ink)).wrap());
            ui.add_space(6.);
            ui.collapsing("Use your own Discord application", |ui| {
                field(ui, "Application ID", "Changes the name on the card. Empty means Revin", "17 to 20 digits", &mut p.app_id);
                ui.horizontal(|ui| {
                    if ui.button("Open Discord's page").clicked() {
                        link = Some(HELP);
                    }
                    export = ui.button("Save the pictures…").clicked();
                });
            });
        }
        if *p != before {
            self.desktop.presence.checked = None;
            self.save_prefs();
        }
        if let Some(link) = link {
            self.browse(link);
        }
        if export && let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.notice = match save_art(&folder) {
                Ok(()) => format!("Four pictures are in {}. Keep their names.", folder.display()),
                Err(error) => format!("Could not save the pictures: {error}"),
            };
        }
    }
}

/// The pictures for the Discord application, named the way the card asks for them.
fn save_art(folder: &std::path::Path) -> Result<(), String> {
    let mut all: Vec<_> = ART.iter().enumerate().map(|(i, name)| (*name, mascot::portrait(i, 16))).collect();
    let icon = art::app_icon(1024);
    let logo = image::RgbaImage::from_raw(icon.width, icon.height, icon.rgba.clone()).ok_or("no logo")?;
    all.push((LOGO, logo));
    for (name, picture) in all {
        picture.save(folder.join(format!("{name}.png"))).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The card as others see it.
fn preview(ui: &mut Ui, settings: &Settings, now: &Now) {
    let button = !settings.button.trim().is_empty() && settings.link.trim().starts_with("http");
    let height = if button { 154. } else { 112. };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let r = rect(row.min, row.width().min(330.), height);
    let p = ui.painter().clone();
    let (white, gray) = (Color32::from_rgb(242, 243, 245), Color32::from_rgb(181, 186, 193));
    p.rect_filled(r, 10, Color32::from_rgb(35, 36, 40));
    let at = r.min + vec2(14., 16.);
    p.text(at, Align2::LEFT_CENTER, "Playing", FontId::proportional(11.5), gray);
    let tile = rect(r.min + vec2(14., 30.), 68., 68.);
    p.rect_filled(tile, 8, Color32::from_rgb(88, 101, 242));
    mascot::stamp(ui, tile, now.mood);
    let x = tile.right() + 12.;
    let width = r.right() - x - 12.;
    text_fit_font(ui, pos2(x, tile.top()), "Revin", semi(14.), white, width);
    let mut y = tile.top() + 19.;
    for template in [&settings.first, &settings.second] {
        let text = fill(template, now);
        if text.chars().count() >= 2 {
            text_fit(ui, pos2(x, y), &text, 12.5, gray, width);
            y += 17.;
        }
    }
    if settings.timer {
        let green = Color32::from_rgb(67, 181, 129);
        text_fit(ui, pos2(x, y), "0:42 elapsed", 12., green, width);
    }
    if button {
        let slot = rect(pos2(r.left() + 14., r.bottom() - 44.), r.width() - 28., 30.);
        p.rect_filled(slot, 6, Color32::from_rgb(78, 80, 88));
        let font = semi(12.5);
        p.text(slot.center(), Align2::CENTER_CENTER, short(settings.button.trim(), 30), font, white);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        input: io::Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.output.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn fake(frames: &[(u32, Value)]) -> Fake {
        let mut input = Vec::new();
        for (kind, body) in frames {
            send(&mut input, *kind, body.to_string().as_bytes()).unwrap();
        }
        Fake { input: io::Cursor::new(input), output: Vec::new() }
    }

    fn now() -> Now {
        Now {
            mood: 1,
            status: "An agent is coding".into(),
            month: "1.04B".into(),
            project: "secret".into(),
            ..Default::default()
        }
    }

    #[test]
    fn it_greets_answers_pings_and_reports_refusals() {
        let mut pipe = fake(&[(3, json!({"a": 1})), (1, json!({"cmd": "DISPATCH", "evt": "READY"}))]);
        hello(&mut pipe, "123").unwrap();
        let first = 8 + u32::from_le_bytes(pipe.output[4..8].try_into().unwrap()) as usize;
        assert_eq!(pipe.output[..4], 0_u32.to_le_bytes());
        assert_eq!(pipe.output[first..first + 4], 4_u32.to_le_bytes());
        assert!(pipe.output.ends_with(br#"{"a":1}"#));

        let mut pipe = fake(&[(2, json!({"code": 4000, "message": "Invalid Client ID"}))]);
        assert!(hello(&mut pipe, "123").unwrap_err().contains("Application ID"));
        let mut pipe = fake(&[(1, json!({"nonce": "6"})), (1, json!({"nonce": "7"}))]);
        publish(&mut pipe, &json!({}), 7).unwrap();
        assert!(publish(&mut pipe, &json!({}), 8).is_err());
    }

    #[test]
    fn the_card_says_only_what_the_user_wrote() {
        let mut settings = Settings { on: true, ..Default::default() };
        let art = HashSet::from(["otter_working".to_owned(), "revin".to_owned()]);
        let card = activity(&settings, &now(), 50, &art);
        assert_eq!(card["details"], "An agent is coding");
        // The model is unknown, so that part is gone.
        assert_eq!(card["state"], "1.04B tokens this month");
        assert_eq!(card["timestamps"]["start"], 50);
        assert_eq!((&card["assets"]["large_image"], &card["assets"]["small_image"]), (&json!("otter_working"), &json!("revin")));
        assert!(!card.to_string().contains("secret") && card["buttons"].is_null());

        settings.first = "In {project}".into();
        settings.second = "x".into();
        settings.timer = false;
        (settings.button, settings.link) = ("Get it".into(), "https://example.com".into());
        let card = activity(&settings, &now(), 50, &HashSet::new());
        assert_eq!(card["details"], "In secret");
        assert!(card["state"].is_null() && card["timestamps"].is_null());
        assert_eq!(card["assets"]["large_image"], format!("{PICTURES}/otter_working.png?v={PICTURES_VERSION}"));
        assert_eq!(card["buttons"][0]["label"], "Get it");
        settings.link = "javascript:alert(1)".into();
        assert!(activity(&settings, &now(), 50, &art)["buttons"].is_null());
    }

    #[test]
    fn application_ids_are_checked() {
        for (id, valid) in [("", true), ("123", false), (" 111111111111111111 ", true), ("11111111111111111x", false)] {
            assert_eq!(Settings { app_id: id.into(), ..Default::default() }.valid_id(), valid, "{id}");
        }
    }

    #[test]
    fn the_pictures_of_the_card_are_in_the_repository() {
        for name in ART.into_iter().chain([LOGO]) {
            assert!(std::path::Path::new("assets/discord").join(format!("{name}.png")).is_file(), "{name}");
        }
    }

    #[test]
    #[ignore = "writes assets/discord"]
    fn write_pictures() {
        fs::create_dir_all("assets/discord").unwrap();
        save_art(std::path::Path::new("assets/discord")).unwrap();
    }

    /// Shows the card on the profile of whoever is signed in, for a few seconds.
    #[test]
    #[ignore = "needs Discord to be open, and shows a card there"]
    fn live_card() {
        let mut pipe = connect(REVIN).unwrap();
        let card = activity(&Settings::default(), &now(), chrono::Utc::now().timestamp(), &HashSet::new());
        let body = json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": card }, "nonce": "1" });
        send(&mut pipe, 1, body.to_string().as_bytes()).unwrap();
        wait(&mut pipe, |message| {
            println!("{message}");
            message["nonce"] == "1"
        })
        .unwrap();
        std::thread::sleep(Duration::from_secs(8));
    }

    /// Discord answers a made-up ID, which proves the connection without showing anything.
    #[test]
    #[ignore = "needs Discord to be open"]
    fn live_discord_answers() {
        let error = connect("111111111111111111").unwrap_err();
        assert_eq!(error, "Discord does not know this Application ID");
    }
}
