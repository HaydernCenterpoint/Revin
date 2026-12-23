//! Images in the transcript: inline previews, a viewer with zoom, copy and save.
use super::*;
use image::ImageReader;
use std::{
    io::Cursor,
    sync::{Arc, Mutex, mpsc},
};

const TEXTURE_SIDE: u32 = 2048;
const FILE_LIMIT: u64 = 32 * 1024 * 1024;

enum Source {
    Data(String),
    File(PathBuf),
}

enum Load {
    Idle,
    Busy(mpsc::Receiver<Option<ColorImage>>),
    Ready(TextureHandle),
    Failed,
}

pub struct Picture {
    /// Sent by the user, so it lines up with their messages.
    pub mine: bool,
    source: Arc<Source>,
    load: Mutex<Load>,
    /// Its size once known, and when it was last drawn.
    size: Mutex<Option<Vec2>>,
    drawn: Mutex<std::time::Instant>,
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
                (fs::metadata(path).ok()?.len() <= FILE_LIMIT).then(|| fs::read(path).ok())?
            }
        }
    }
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
            drawn: Mutex::new(std::time::Instant::now()),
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
        *self.drawn.lock().unwrap() = std::time::Instant::now();
        let mut load = self.load.lock().unwrap();
        if matches!(*load, Load::Idle) {
            let (tx, rx) = mpsc::channel();
            let (source, ctx) = (self.source.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(source.bytes().and_then(|bytes| {
                    let mut image = decode(&bytes).ok()?;
                    if image.width().max(image.height()) > TEXTURE_SIDE {
                        image = image.thumbnail(TEXTURE_SIDE, TEXTURE_SIDE);
                    }
                    let pixels = image.into_rgba8();
                    let size = [pixels.width() as usize, pixels.height() as usize];
                    Some(ColorImage::from_rgba_unmultiplied(size, &pixels))
                }));
                ctx.request_repaint();
            });
            *load = Load::Busy(rx);
        }
        if let Load::Busy(rx) = &*load {
            match rx.try_recv() {
                Ok(Some(pixels)) => {
                    let texture = ctx.load_texture("picture", pixels, TextureOptions::LINEAR);
                    *self.size.lock().unwrap() = Some(texture.resolution_vec2());
                    *load = Load::Ready(texture);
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
            Load::Ready(texture) => Some((texture.id(), texture.resolution_vec2())),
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
    let width = ui.available_width();
    let limit = vec2(width.min(420.), 300.);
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
    } else {
        slot.left()
    };
    let rect = Rect::from_min_size(pos2(left, slot.top()), shown);
    let resp = hit(ui, rect, &format!("picture{:p}", Arc::as_ptr(picture)));
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    ui.painter().image(texture, rect, uv, Color32::WHITE);
    ui.painter().rect_stroke(
        rect,
        2,
        Stroke::new(1., theme::border()),
        StrokeKind::Outside,
    );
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
