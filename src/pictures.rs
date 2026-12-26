//! Images in the transcript: inline previews, a viewer with zoom, copy and save.
use super::*;
use image::{AnimationDecoder, ImageReader};
use std::{
    collections::HashSet,
    process::Stdio,
    io::Cursor,
    path::Path,
    sync::{Arc, LazyLock, Mutex, mpsc},
    time::{Instant, SystemTime},
};

const TEXTURE_SIDE: u32 = 2048;
const FILE_LIMIT: u64 = 32 * 1024 * 1024;
/// Pixels of all frames of an animation together. Longer ones show their first frame.
const ANIMATION_LIMIT: u64 = 24 * 1024 * 1024;

/// Addresses whose picture the user asked for.
static WANTED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

enum Source {
    Data(String),
    File(PathBuf),
    /// On the web. It loads only after a click, so a reply cannot reach a server on its own.
    Web(String),
    Mermaid(String, diagrams::Look),
    Svg(String),
    /// A frame from a video, when ffmpeg is on this computer.
    Poster(PathBuf),
}

/// Frames, and when each one ends in seconds.
type Frames<T> = Vec<(T, f64)>;

enum Load {
    Idle,
    Busy(mpsc::Receiver<Option<Frames<ColorImage>>>),
    Ready(Frames<TextureHandle>),
    Failed,
}

pub struct Picture {
    /// Sent by the user, so it lines up with their messages.
    pub mine: bool,
    source: Arc<Source>,
    load: Mutex<Load>,
    /// Its size once known, and when it was last drawn.
    size: Mutex<Option<Vec2>>,
    drawn: Mutex<Instant>,
    /// When a file was last looked at, and how old it was. Agents write the same file again.
    file: Mutex<(Instant, Option<SystemTime>)>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture").field("mine", &self.mine).finish()
    }
}

impl Source {
    fn bytes(&self) -> Option<Vec<u8>> {
        match self {
            Self::Data(data) => Some(crate::voice::b64_decode(data)),
            Self::File(path) => {
                let bytes = (fs::metadata(path).ok()?.len() <= FILE_LIMIT).then(|| fs::read(path).ok())??;
                let vector = path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("svg"));
                if vector { diagrams::svg(&bytes) } else { Some(bytes) }
            }
            Self::Web(url) => {
                let limit = FILE_LIMIT.to_string();
                let output = platform::curl()
                    .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-time", "30", "--max-filesize", &limit, "--"])
                    .arg(url)
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                    .ok()?;
                let bytes = output.status.success().then_some(output.stdout)?;
                let start = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).into_owned();
                if start.contains("<svg") { diagrams::svg(&bytes) } else { Some(bytes) }
            }
            Self::Mermaid(source, look) => diagrams::mermaid(source, look),
            Self::Svg(source) => diagrams::svg(source.as_bytes()),
            Self::Poster(path) => {
                let frame = |at: &str| {
                    let mut command = std::process::Command::new("ffmpeg");
                    let output = platform::background(&mut command)
                        .args(["-v", "error", "-nostdin", "-ss", at, "-i"])
                        .arg(path)
                        .args(["-frames:v", "1", "-vf", "scale='min(960,iw)':-2", "-f", "image2pipe", "-c:v", "png", "-"])
                        .stdin(Stdio::null())
                        .stderr(Stdio::null())
                        .output()
                        .ok()?;
                    (output.status.success() && !output.stdout.is_empty()).then_some(output.stdout)
                };
                // The first frame is often black, but short clips have no other.
                frame("1").or_else(|| frame("0"))
            }
        }
    }

    /// Points for each pixel.
    fn scale(&self) -> f32 {
        match self {
            Self::Mermaid(..) | Self::Svg(_) => 1. / diagrams::SCALE,
            Self::File(path) if path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("svg")) => 1. / diagrams::SCALE,
            _ => 1.,
        }
    }

    fn age(&self) -> Option<SystemTime> {
        match self {
            Self::File(path) | Self::Poster(path) => fs::metadata(path).ok()?.modified().ok(),
            _ => None,
        }
    }
}

/// Every frame of a GIF, or `None` when it is a still picture or too large to move.
fn animation(bytes: &[u8]) -> Option<Frames<ColorImage>> {
    if image::guess_format(bytes).ok()? != image::ImageFormat::Gif {
        return None;
    }
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (mut out, mut end, mut pixels) = (Vec::new(), 0., 0);
    for frame in decoder.into_frames() {
        let frame = frame.ok()?;
        let (top, bottom) = frame.delay().numer_denom_ms();
        let delay = top as f64 / bottom.max(1) as f64 / 1000.;
        // Browsers slow down frames without a time in the same way.
        end += if delay < 0.02 { 0.1 } else { delay };
        let buffer = frame.into_buffer();
        pixels += u64::from(buffer.width()) * u64::from(buffer.height());
        if pixels > ANIMATION_LIMIT || buffer.width().max(buffer.height()) > TEXTURE_SIDE {
            return None;
        }
        let size = [buffer.width() as usize, buffer.height() as usize];
        out.push((ColorImage::from_rgba_unmultiplied(size, &buffer), end));
    }
    (out.len() > 1).then_some(out)
}

fn frames(bytes: &[u8]) -> Option<Frames<ColorImage>> {
    if let Some(frames) = animation(bytes) {
        return Some(frames);
    }
    let mut image = decode(bytes).ok()?;
    if image.width().max(image.height()) > TEXTURE_SIDE {
        image = image.thumbnail(TEXTURE_SIDE, TEXTURE_SIDE);
    }
    let pixels = image.into_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    Some(vec![(ColorImage::from_rgba_unmultiplied(size, &pixels), 0.)])
}

/// A path in a message: a full one, or one inside the project of the session.
pub(crate) fn path_in(url: &str, folder: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = local_path(url) {
        return Some(path);
    }
    let name = url.strip_prefix("./").unwrap_or(url).replace("%20", " ");
    // No address, no other computer, no drive.
    if name.is_empty() || name.contains(':') || name.starts_with(['/', '\\', '#', '~']) {
        return None;
    }
    Some(folder?.join(name))
}

pub fn decode(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|e| format!("Cannot read image: {e}"))
}

/// Local images only. Remote and network paths would let a reply reach out to a server on its own.
pub(crate) fn local_path(url: &str) -> Option<PathBuf> {
    let raw = url.strip_prefix("file://").unwrap_or(url);
    let raw = raw.replace("%20", " ");
    let bytes = raw.trim_start_matches('/').as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    if drive {
        return cfg!(windows).then(|| PathBuf::from(raw.trim_start_matches('/')));
    }
    (cfg!(not(windows)) && raw.starts_with('/') && !raw.starts_with("//"))
        .then(|| PathBuf::from(raw))
}

impl Picture {
    pub fn data(data: String, mine: bool) -> Self {
        Self::new(Source::Data(data), mine)
    }

    pub fn mermaid(source: &str) -> Self {
        Self::new(Source::Mermaid(source.to_owned(), diagrams::Look::current()), false)
    }

    pub fn svg(source: &str) -> Self {
        Self::new(Source::Svg(source.to_owned()), false)
    }

    pub fn poster(path: PathBuf) -> Self {
        Self::new(Source::Poster(path), false)
    }

    /// A picture in a message. Ones from the web wait for a click.
    pub fn in_message(url: &str, folder: Option<&Path>) -> Option<Self> {
        if url.starts_with("https://") {
            return Some(Self::new(Source::Web(url.to_owned()), false));
        }
        Self::from_url(url).or_else(|| path_in(url, folder).map(|path| Self::new(Source::File(path), false)))
    }

    pub fn failed(&self) -> bool {
        matches!(*self.load.lock().unwrap(), Load::Failed)
    }

    /// The host of a picture that waits for a click.
    fn waits_for(&self) -> Option<&str> {
        let Source::Web(url) = &*self.source else { return None };
        if WANTED.lock().unwrap().contains(url) {
            return None;
        }
        url.strip_prefix("https://")?.split(['/', '?', '#']).next()
    }

    pub fn from_url(url: &str) -> Option<Self> {
        if let Some(rest) = url.strip_prefix("data:image/") {
            let (_, data) = rest.split_once(";base64,")?;
            return Some(Self::data(data.to_owned(), false));
        }
        local_path(url).map(|path| Self::new(Source::File(path), false))
    }

    fn new(source: Source, mine: bool) -> Self {
        Self {
            mine,
            source: Arc::new(source),
            load: Mutex::new(Load::Idle),
            size: Mutex::new(None),
            drawn: Mutex::new(Instant::now()),
            file: Mutex::new((Instant::now(), None)),
        }
    }

    pub fn same(&self, other: &str) -> bool {
        matches!(&*self.source, Source::Data(data) if data == other)
    }

    /// Changes when the row needs measuring again.
    pub fn revision(&self) -> usize {
        match *self.load.lock().unwrap() {
            Load::Idle | Load::Busy(_) if self.size.lock().unwrap().is_some() => 2,
            Load::Idle | Load::Busy(_) => 1,
            Load::Ready(_) => 2,
            Load::Failed => 3,
        }
    }

    /// Frees the pixels of a picture nobody looked at for a while. It loads again when needed.
    pub fn rest(&self) {
        if self.drawn.lock().unwrap().elapsed().as_secs() > 20 {
            let mut load = self.load.lock().unwrap();
            if matches!(*load, Load::Ready(_)) {
                *load = Load::Idle;
            }
        }
    }

    fn texture(&self, ctx: &Context) -> Option<(TextureId, Vec2)> {
        *self.drawn.lock().unwrap() = Instant::now();
        let mut load = self.load.lock().unwrap();
        if matches!(*load, Load::Ready(_) | Load::Failed) {
            let mut file = self.file.lock().unwrap();
            if file.0.elapsed().as_millis() > 1500 {
                let age = self.source.age();
                if age.is_some() && age != file.1 {
                    *load = Load::Idle;
                }
                *file = (Instant::now(), age);
            }
        }
        if matches!(*load, Load::Idle) {
            *self.file.lock().unwrap() = (Instant::now(), self.source.age());
            let (tx, rx) = mpsc::channel();
            let (source, ctx) = (self.source.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(source.bytes().and_then(|bytes| frames(&bytes)));
                ctx.request_repaint();
            });
            *load = Load::Busy(rx);
        }
        if let Load::Busy(rx) = &*load {
            match rx.try_recv() {
                Ok(Some(pixels)) => {
                    let frames: Frames<_> = pixels
                        .into_iter()
                        .map(|(pixels, end)| (ctx.load_texture("picture", pixels, TextureOptions::LINEAR), end))
                        .collect();
                    *self.size.lock().unwrap() = frames.first().map(|(texture, _)| texture.resolution_vec2() * self.source.scale());
                    *load = Load::Ready(frames);
                    ctx.request_repaint();
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                    *load = Load::Failed;
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        match &*load {
            Load::Ready(frames) => {
                let length = frames.last()?.1;
                let mut shown = 0;
                if length > 0. && crate::appearance::motion_scale() > 0. {
                    let at = ctx.input(|i| i.time) % length;
                    shown = frames.iter().position(|(_, end)| at < *end).unwrap_or(0);
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64((frames[shown].1 - at).max(0.01)));
                }
                let texture = &frames[shown].0;
                Some((texture.id(), texture.resolution_vec2() * self.source.scale()))
            }
            _ => None,
        }
    }

    fn copy(&self, ctx: &Context) {
        if let Some(bytes) = self.source.bytes() {
            ctx.send_viewport_cmd(ViewportCommand::CopyImage(bytes));
        }
    }

    fn save(&self) {
        let Some(bytes) = self.source.bytes() else {
            return;
        };
        let extension = image::guess_format(&bytes)
            .ok()
            .and_then(|format| format.extensions_str().first().copied())
            .unwrap_or("png");
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("image.{extension}"))
            .save_file()
            && let Err(e) = fs::write(&path, bytes)
        {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Could not save the image")
                .set_description(e.to_string())
                .show();
        }
    }
}

#[derive(Clone)]
struct Viewer {
    picture: Arc<Picture>,
    /// `None` fits the window.
    zoom: Option<f32>,
}

fn viewer_id() -> Id {
    Id::unique("picture_viewer")
}

fn actions(ui: &mut Ui, picture: &Picture) {
    if ui.button("Copy image").clicked() {
        picture.copy(ui.ctx());
        ui.close();
    }
    if ui.button("Save image as…").clicked() {
        picture.save();
        ui.close();
    }
}

/// An inline preview. Click opens the viewer, right-click copies or saves.
pub fn show(ui: &mut Ui, picture: &Arc<Picture>) {
    show_within(ui, picture, vec2(420., 300.));
}

/// A picture on the web, until the user asks for it.
fn offer(ui: &mut Ui, picture: &Picture, host: &str) {
    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    let font = FontId::proportional(12.5);
    let label = format!("Show picture from {}", short(host, 40));
    let card = rect(slot.min, (text_width(ui, &label, font.clone()) + 44.).min(slot.width()), 32.);
    ui.painter().rect_filled(card, 8, diagrams::ground());
    ui.painter().rect_stroke(card, 8, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    let resp = hit(ui, card, &format!("offer{picture:p}")).on_hover_text("Pictures from the web load only when you ask");
    art::icon_resp(ui, card.left_center() + vec2(17., 0.), snapicon::Icon::Globe, 14., theme::sub(), &resp);
    centered_label(ui, card.left_center() + vec2(32., 0.), &label, font, theme::fg2(), card.width() - 40.);
    if resp.clicked()
        && let Source::Web(url) = &*picture.source
    {
        WANTED.lock().unwrap().insert(url.clone());
        ui.ctx().request_repaint();
    }
}

/// Without an edge, for drawings that sit on a card in the same color.
pub fn show_plain(ui: &mut Ui, picture: &Arc<Picture>, most: Vec2) {
    show_as(ui, picture, most, false);
}

pub fn show_within(ui: &mut Ui, picture: &Arc<Picture>, most: Vec2) {
    show_as(ui, picture, most, true);
}

fn show_as(ui: &mut Ui, picture: &Arc<Picture>, most: Vec2, edge: bool) {
    if let Some(host) = picture.waits_for() {
        return offer(ui, picture, host);
    }
    let width = ui.available_width();
    let limit = vec2(width.min(most.x), most.y);
    let Some((texture, size)) = picture.texture(ui.ctx()) else {
        // A known size keeps the messages in place while the pixels come back.
        let known = *picture.size.lock().unwrap();
        let tall = known.map_or(32., |size| (size * (limit.x / size.x).min(limit.y / size.y).min(1.)).y);
        let (slot, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
        let text = if matches!(*picture.load.lock().unwrap(), Load::Failed) {
            "This image could not be shown"
        } else {
            "Loading image…"
        };
        let (at, align) = if picture.mine {
            (slot.right_center(), Align2::RIGHT_CENTER)
        } else {
            (slot.left_center(), Align2::LEFT_CENTER)
        };
        ui.painter()
            .text(at, align, text, FontId::proportional(12.), theme::sub());
        return;
    };
    let shown = size * (limit.x / size.x).min(limit.y / size.y).min(1.);
    let (slot, _) = ui.allocate_exact_size(vec2(width, shown.y), Sense::hover());
    let left = if picture.mine {
        slot.right() - shown.x
    } else if !edge {
        // A drawing sits in the middle of its card.
        slot.center().x - shown.x / 2.
    } else {
        slot.left()
    };
    let rect = Rect::from_min_size(pos2(left, slot.top()), shown);
    // It fades in where the words about it already are.
    let seen = motion::appear(ui.ctx(), Id::unique(("picture_in", Arc::as_ptr(picture) as usize)), motion::OPEN);
    let resp = hit(ui, rect, &format!("picture{:p}", Arc::as_ptr(picture)));
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let radius = if edge { 10 } else { 0 };
    rounded(ui.painter(), texture, rect, uv, radius.into(), seen);
    if edge {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1., theme::border_subtle()), StrokeKind::Outside);
    }
    if resp.clicked() {
        let viewer = Viewer {
            picture: picture.clone(),
            zoom: None,
        };
        ui.data_mut(|d| d.insert_temp(viewer_id(), Some(viewer)));
        ui.ctx().request_repaint();
    }
    resp.context_menu(|ui| actions(ui, picture));
}

/// A video or a sound: a card that opens the player next to the chat.
pub fn show_clip(ui: &mut Ui, path: &Path, caption: &str) {
    let sound = media::is_sound(path);
    let poster = (!sound).then(|| {
        ui.data_mut(|data| {
            data.get_temp_mut_or_insert_with(Id::unique(("clip_poster", path)), || Arc::new(Picture::poster(path.to_owned()))).clone()
        })
    });
    let frame = poster.as_ref().and_then(|poster| poster.texture(ui.ctx()));
    let wide = ui.available_width().min(440.);
    let tall = match frame {
        Some((_, size)) => (wide * size.y / size.x).clamp(90., 300.),
        None => 0.,
    };
    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall + 46.), Sense::hover());
    let card = rect(slot.min, wide, tall + 46.);
    let p = ui.painter().clone();
    p.rect_filled(card, 10, diagrams::ground());
    let resp = hit(ui, card, &format!("clip{}", path.display())).on_hover_text(path.display().to_string());
    let lift = motion::hover(ui.ctx(), &resp);
    let button = if let Some((texture, size)) = frame {
        let view = rect(card.min, wide, tall);
        p.rect_filled(view, CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, Color32::BLACK);
        let shown = size * (wide / size.x).min(tall / size.y);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        let top = CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 };
        rounded(&p, texture, Rect::from_center_size(view.center(), shown), uv, top, 1.);
        p.circle_filled(view.center(), 25. + lift * 2., Color32::from_black_alpha(150));
        play(&p, view.center(), 10., Color32::WHITE);
        rect(card.min + vec2(0., tall), 14., 46.)
    } else {
        let at = card.left_center() + vec2(24., 0.);
        p.circle_filled(at, 14. + lift, theme::primary());
        play(&p, at, 5.5, theme::on_primary());
        rect(card.min, 48., 46.)
    };
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let title = if caption.is_empty() { &name } else { caption };
    let room = card.right() - button.right() - 12.;
    centered_label(ui, pos2(button.right(), button.center().y - 8.), title, semi(13.), theme::fg(), room);
    let about = match fs::metadata(path) {
        Ok(file) if file.len() < 1_000_000 => format!("{name} · {} KB", file.len().div_ceil(1000)),
        Ok(file) => format!("{name} · {:.1} MB", file.len() as f64 / 1e6),
        Err(_) => "The file is not there".into(),
    };
    centered_label(ui, pos2(button.right(), button.center().y + 9.), &about, FontId::proportional(11.5), theme::sub(), room);
    p.rect_stroke(card, 10, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    if resp.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique("local_link"), Some(path.to_owned())));
        ui.ctx().request_repaint();
    }
}

fn rounded(p: &Painter, texture: TextureId, at: Rect, uv: Rect, radius: CornerRadius, opacity: f32) {
    let shape = epaint::RectShape::filled(at, radius, Color32::WHITE.gamma_multiply(opacity)).with_texture(texture, uv);
    p.add(Shape::Rect(shape));
}

fn play(p: &Painter, at: Pos2, side: f32, ink: Color32) {
    let points = vec![at + vec2(-side * 0.7, -side), at + vec2(side * 1.05, 0.), at + vec2(-side * 0.7, side)];
    p.add(Shape::Path(epaint::PathShape::convex_polygon(points, ink, Stroke::NONE)));
}

/// The full-window viewer, when an image is open.
pub fn viewer(ctx: &Context) {
    let open = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(viewer_id(), || None::<Viewer>)
            .clone()
    });
    let Some(mut view) = open else { return };
    let Some((texture, size)) = view.picture.texture(ctx) else {
        return;
    };
    let room = ctx.content_rect().size() - vec2(100., 150.);
    let fit = (room.x / size.x).min(room.y / size.y).min(1.);
    let mut close = false;
    let response = Modal::new(viewer_id()).show(ctx, |ui| {
        let scale = view.zoom.unwrap_or(fit);
        let frame = (size * fit).max(vec2(360., 120.)).min(room.max(vec2(360., 120.)));
        ui.set_width(frame.x);
        ui.horizontal(|ui| {
            if ui.button("−").on_hover_text("Zoom out").clicked() {
                view.zoom = Some((scale / 1.25).max(0.05));
            }
            ui.label(format!("{:.0}%", scale * 100.));
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                view.zoom = Some((scale * 1.25).min(8.));
            }
            if ui.button("Fit").clicked() {
                view.zoom = None;
            }
            if ui.button("Copy").clicked() {
                view.picture.copy(ui.ctx());
            }
            if ui.button("Save…").clicked() {
                view.picture.save();
            }
            close = ui.button("Close").clicked();
        });
        ui.add_space(8.);
        let shown = size * scale;
        ScrollArea::both()
            .id_salt("picture_scroll")
            .max_height(frame.y)
            .show(ui, |ui| {
                let slot = shown.max(vec2(frame.x, 0.));
                let (slot, _) = ui.allocate_exact_size(slot, Sense::hover());
                let rect = Rect::from_center_size(slot.center(), shown);
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
                ui.painter().image(texture, rect, uv, Color32::WHITE);
            });
    });
    let next = (!close && !response.should_close()).then_some(view);
    ctx.data_mut(|d| d.insert_temp(viewer_id(), next));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_in_messages_stay_on_this_computer_until_asked() {
        let folder = Path::new("project");
        assert_eq!(path_in("./out/my%20chart.png", Some(folder)), Some(folder.join("out/my chart.png")));
        for url in ["https://a.b/c.png", "http://a.b/c.png", "//server/a.png", "\\\\server\\a.png", "ftp:a", "#x", ""] {
            assert_eq!(path_in(url, Some(folder)), None, "{url}");
        }
        let web = Picture::in_message("https://example.org/a.png?b", Some(folder)).unwrap();
        assert_eq!(web.waits_for(), Some("example.org"));
        assert!(Picture::in_message("http://example.org/a.png", Some(folder)).is_none());
    }

    #[test]
    fn animations_keep_every_frame_and_its_time() {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            for (shade, ms) in [(0, 100), (120, 200), (250, 0)] {
                let frame = image::RgbaImage::from_pixel(8, 6, image::Rgba([shade, shade, shade, 255]));
                let delay = image::Delay::from_numer_denom_ms(ms, 1);
                encoder.encode_frame(image::Frame::from_parts(frame, 0, 0, delay)).unwrap();
            }
        }
        let ends: Vec<f64> = frames(&bytes).unwrap().iter().map(|(_, end)| (end * 100.).round()).collect();
        assert_eq!(ends, [10., 30., 40.]);
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(4, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert_eq!(frames(&png.into_inner()).unwrap().len(), 1);
    }

    #[test]
    fn only_local_images_load_from_replies() {
        for url in [
            "https://example.com/a.png",
            "\\\\server\\share\\a.png",
            "//server/share/a.png",
            "file://server/share/a.png",
            "a.png",
        ] {
            assert!(Picture::from_url(url).is_none(), "{url}");
        }
        assert!(Picture::from_url("data:image/png;base64,AAAA").is_some());
        let local = if cfg!(windows) {
            "file:///C:/My%20Files/a.png"
        } else {
            "/tmp/a.png"
        };
        assert!(Picture::from_url(local).is_some());
    }
}
