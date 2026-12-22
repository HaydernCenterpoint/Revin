use super::*;
use image::ImageFormat;
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::mpsc,
};

pub type Attachment = (String, Content);

pub enum Content {
    Text(String),
    Image {
        mime: &'static str,
        data: String,
        preview: TextureHandle,
    },
    /// A big or binary file. Only its beginning is in memory.
    File {
        path: PathBuf,
        size: u64,
        head: String,
        whole: bool,
    },
    /// Text a worker is still collecting. The chip shows at once and moves with the prompt.
    Loading {
        rx: mpsc::Receiver<Result<Content, String>>,
        image: bool,
    },
}

impl Content {
    pub fn load(
        ctx: &Context,
        job: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> Self {
        Self::load_any(ctx, false, || job().map(Content::Text))
    }

    fn load_any(
        ctx: &Context,
        image: bool,
        job: impl FnOnce() -> Result<Content, String> + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        Self::Loading { rx, image }
    }
}

impl From<String> for Content {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for Content {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

const IMAGE_LIMIT: usize = 5 * 1024 * 1024;

const FILE_LIMIT: u64 = 32 * 1024 * 1024;

/// Text up to this size goes into the prompt whole.
const INLINE_LIMIT: u64 = 48 * 1024;
/// The most that is ever read of a bigger file, and how much of it a local agent is shown.
const HEAD_LIMIT: u64 = 200 * 1024;
const PEEK: usize = 6 * 1024;

/// Agents take PNG and JPEG up to 5 MiB. Anything else, such as a pasted bitmap, is converted.
fn image_content(ctx: &Context, mut bytes: Vec<u8>) -> Result<Content, String> {
    let mut mime = match image::guess_format(&bytes) {
        Ok(ImageFormat::Png) => Some("image/png"),
        Ok(ImageFormat::Jpeg) => Some("image/jpeg"),
        _ => None,
    };
    let mut picture = crate::pictures::decode(&bytes)?;
    let encode = |picture: &image::DynamicImage, format| {
        let mut out = Cursor::new(Vec::new());
        picture
            .write_to(&mut out, format)
            .map(|()| out.into_inner())
            .map_err(|e| format!("Cannot convert image: {e}"))
    };
    if mime.is_none() {
        bytes = encode(&picture, ImageFormat::Png)?;
        mime = Some("image/png");
    }
    if picture.width().max(picture.height()) > 8000 {
        picture = picture.thumbnail(8000, 8000);
        bytes = encode(&picture, ImageFormat::Png)?;
        mime = Some("image/png");
    }
    if bytes.len() > IMAGE_LIMIT {
        picture = picture.thumbnail(4096, 4096);
        bytes = encode(&picture.to_rgb8().into(), ImageFormat::Jpeg)?;
        mime = Some("image/jpeg");
    }
    if bytes.len() > IMAGE_LIMIT {
        return Err("That image is too large to attach.".into());
    }
    let thumb = picture.thumbnail(240, 160).into_rgba8();
    let size = [thumb.width() as usize, thumb.height() as usize];
    let pixels = ColorImage::from_rgba_unmultiplied(size, &thumb);
    Ok(Content::Image {
        mime: mime.unwrap_or("image/png"),
        data: crate::voice::b64_encode(&bytes),
        preview: ctx.load_texture("attachment", pixels, TextureOptions::LINEAR),
    })
}

/// Reads only as much as the chat needs. An agent opens the rest of a big file itself.
fn read_content(ctx: &Context, path: &Path) -> Result<Content, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    let mut bytes = Vec::with_capacity(size.min(HEAD_LIMIT) as usize);
    file.by_ref()
        .take(HEAD_LIMIT)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let picture = matches!(
        image::guess_format(&bytes),
        Ok(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp)
    );
    if picture && size <= FILE_LIMIT {
        file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        return image_content(ctx, bytes);
    }
    let whole = bytes.len() as u64 >= size;
    let head = if bytes.contains(&0) {
        String::new()
    } else {
        match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(e) => {
                let end = e.utf8_error().valid_up_to();
                let cut = !whole && e.utf8_error().error_len().is_none();
                let mut bytes = e.into_bytes();
                if cut {
                    bytes.truncate(end);
                }
                String::from_utf8_lossy(&bytes).into_owned()
            }
        }
    };
    if whole && !head.is_empty() && size <= INLINE_LIMIT || size == 0 {
        return Ok(Content::Text(head));
    }
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    Ok(Content::File { path, size, head, whole })
}

pub fn size_label(size: u64) -> String {
    match size {
        0..=1023 => format!("{size} B"),
        1024..=1_048_575 => format!("{} KB", size / 1024),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", size as f64 / 1_048_576.),
        _ => format!("{:.1} GB", size as f64 / 1_073_741_824.),
    }
}

/// What a big file looks like in a prompt. `local` agents can open the path.
fn file_text(path: &Path, size: u64, head: &str, whole: bool, local: bool) -> String {
    let size = size_label(size);
    if !local {
        return match (head.is_empty(), whole) {
            (true, _) => format!("(A {size} file on the user's computer. It is not text, so it was not sent.)"),
            (_, true) => head.to_owned(),
            _ => format!("{head}\n(Only the beginning of a {size} file on the user's computer.)"),
        };
    }
    let path = path.display();
    if head.is_empty() {
        return format!("({size}, not plain text. It is at {path}. Open it with a fitting tool.)");
    }
    let mut end = head.len().min(PEEK);
    while !head.is_char_boundary(end) {
        end -= 1;
    }
    let end = head[..end].rfind('\n').map_or(end, |at| at + 1);
    format!(
        "({size}. It is at {path}. Below is only its beginning. Search it or read the parts you need.)\n{}",
        &head[..end]
    )
}

/// Takes finished workers' results. Returns whether nothing is still loading.
pub fn settle(files: &mut [Attachment]) -> bool {
    let mut done = true;
    for (_, file) in files {
        let Content::Loading { rx, .. } = file else {
            continue;
        };
        match rx.try_recv() {
            Ok(Ok(content)) => *file = content,
            Ok(Err(e)) => *file = Content::Text(format!("({e})")),
            Err(mpsc::TryRecvError::Disconnected) => {
                *file = Content::Text("(could not be read)".into());
            }
            Err(mpsc::TryRecvError::Empty) => done = false,
        }
    }
    done
}

pub fn has_image(files: &[Attachment]) -> bool {
    files
        .iter()
        .any(|(_, file)| matches!(file, Content::Image { .. } | Content::Loading { image: true, .. }))
}

pub fn prompt_blocks(mut text: String, files: &[Attachment], local: bool) -> Vec<Value> {
    let mut blocks = vec![];
    let mut attach = |name: &str, content: &str| {
        text.push_str(&format!(
            "\n\n<attached_file name=\"{name}\">\n{content}\n</attached_file>"
        ))
    };
    let mut add = |name: &str, file: &Content| match file {
        Content::Text(content) => attach(name, content),
        Content::File { path, size, head, whole } => {
            attach(name, &file_text(path, *size, head, *whole, local));
        }
        Content::Image { mime, data, .. } => {
            blocks.push(json!({"type":"image","mimeType":mime,"data":data}))
        }
        Content::Loading { .. } => {}
    };
    for (name, file) in files {
        match file {
            // Sent before the worker finished: wait, so the prompt never loses its context.
            Content::Loading { rx, .. } => match rx.recv() {
                Ok(Ok(content)) => add(name, &content),
                Ok(Err(e)) => add(name, &format!("({e})").into()),
                Err(_) => add(name, &"(could not be read)".into()),
            },
            file => add(name, file),
        }
    }
    blocks.insert(0, json!({"type":"text","text":text}));
    blocks
}

impl App {
    pub fn attach_path(&mut self, path: &Path, name: String) {
        let image = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["png", "jpg", "jpeg", "webp", "bmp"].contains(&e.to_ascii_lowercase().as_str())
        });
        let (path, ctx) = (path.to_owned(), self.ctx.clone());
        let content = Content::load_any(&self.ctx, image, move || read_content(&ctx, &path));
        self.attachments.push((name, content));
    }

    /// Files and folders dropped on the window or pasted from the file manager.
    pub fn attach_paths(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if path.is_dir() {
                self.attach_directory(path);
            } else {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.attach_path(&path, name.into_owned());
            }
        }
        self.focus_prompt = true;
    }

    pub fn attach_pasted_image(&mut self, bytes: Vec<u8>) {
        let taken = |name: &str| self.attachments.iter().any(|(other, _)| other == name);
        let name = (1..)
            .map(|n| if n == 1 { "Pasted image".into() } else { format!("Pasted image {n}") })
            .find(|name: &String| !taken(name))
            .unwrap_or_default();
        let ctx = self.ctx.clone();
        let content = Content::load_any(&self.ctx, true, move || image_content(&ctx, bytes));
        self.attachments.push((name, content));
        self.focus_prompt = true;
    }

    pub fn poll_attachments(&mut self) {
        let notice = &mut self.notice;
        self.attachments.retain_mut(|(name, file)| {
            let Content::Loading { rx, .. } = file else {
                return true;
            };
            match rx.try_recv() {
                Ok(Ok(content)) => *file = content,
                Ok(Err(e)) => {
                    *notice = e;
                    return false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    *notice = format!("Could not read {name}");
                    return false;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            true
        });
    }

    pub fn attachment_chips(&mut self, ui: &mut Ui) {
        let mut remove = None;
        ScrollArea::horizontal()
            .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, (name, content)) in self.attachments.iter().enumerate() {
                        if let Content::Image { preview, .. } = content {
                            let size = preview.resolution_vec2();
                            let small = size * (20. / size.max_elem());
                            ui.image((preview.id(), small)).on_hover_ui(|ui| {
                                ui.image((preview.id(), size * (240. / size.max_elem()).min(1.)));
                            });
                        }
                        if !matches!(content, Content::Image { .. }) {
                            fileicon::show_file(ui, name, 15.);
                        }
                        let loading = match content {
                            Content::Loading { .. } => "  loading…".into(),
                            Content::File { size, .. } => format!("  {}", size_label(*size)),
                            _ => String::new(),
                        };
                        if ui
                            .small_button(format!("{}{loading}  ×", short(name, 36)))
                            .on_hover_text(format!("Remove {name}"))
                            .clicked()
                        {
                            remove = Some(index);
                        }
                    }
                });
            });
        if let Some(index) = remove {
            self.attachments.remove(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pasted_bitmaps_become_png() {
        let mut bmp = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(30, 20).write_to(&mut bmp, ImageFormat::Bmp).unwrap();
        let Ok(Content::Image { mime, data, .. }) = image_content(&Context::default(), bmp.into_inner()) else {
            panic!("not an image")
        };
        assert_eq!(mime, "image/png");
        let back = crate::pictures::decode(&crate::voice::b64_decode(&data)).unwrap();
        assert_eq!((back.width(), back.height()), (30, 20));
    }

    #[test]
    fn big_files_are_referenced_instead_of_loaded() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.txt");
        fs::write(&path, "short é\n").unwrap();
        assert!(matches!(read_content(&ctx, &path), Ok(Content::Text(text)) if text == "short é\n"));

        let file = fs::File::create(&path).unwrap();
        let mut out = std::io::BufWriter::new(file);
        for i in 0..900_000 {
            std::io::Write::write_all(&mut out, format!("line {i} é\n").as_bytes()).unwrap();
        }
        drop(out);
        let start = std::time::Instant::now();
        let big = read_content(&ctx, &path).unwrap();
        assert!(start.elapsed().as_millis() < 500);
        let Content::File { head, whole, .. } = &big else { panic!("not a reference") };
        assert!(!whole && head.len() <= HEAD_LIMIT as usize);
        let files = [("log.txt".into(), big)];
        let near = prompt_blocks("look".into(), &files, true)[0]["text"].as_str().unwrap().to_owned();
        assert!(near.contains("log.txt") && near.contains("line 0 é") && near.len() < 8 * 1024);
        let far = prompt_blocks("look".into(), &files, false)[0]["text"].as_str().unwrap().to_owned();
        assert!(far.len() > 150 * 1024 && far.contains("Only the beginning"));

        fs::write(&path, vec![0_u8; 70_000]).unwrap();
        let files = [("a.bin".into(), read_content(&ctx, &path).unwrap())];
        let text = prompt_blocks(String::new(), &files, true)[0]["text"].as_str().unwrap().to_owned();
        assert!(text.contains("not plain text") && text.contains("68 KB"));
        assert_eq!(size_label(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn prompts_wait_for_attachments_that_are_still_loading() {
        let ctx = Context::default();
        let slow = Content::load(&ctx, || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            Ok("late".into())
        });
        let failed = Content::load(&ctx, || Err("No uncommitted changes".into()));
        let blocks = prompt_blocks("look".into(), &[("a".into(), slow), ("b".into(), failed)], true);
        assert_eq!(
            blocks[0]["text"],
            "look\n\n<attached_file name=\"a\">\nlate\n</attached_file>\n\n<attached_file name=\"b\">\n(No uncommitted changes)\n</attached_file>"
        );
    }

    #[test]
    fn images_use_their_actual_format_and_separate_acp_blocks() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            image::RgbImage::new(2, 3)
                .save_with_format(&path, format)
                .unwrap();
            let files = vec![
                ("note".into(), "hello".into()),
                ("capture".into(), read_content(&ctx, &path).unwrap()),
            ];
            let blocks = prompt_blocks("look".into(), &files, true);
            assert_eq!(blocks.len(), 2);
            assert_eq!(
                blocks[0]["text"],
                "look\n\n<attached_file name=\"note\">\nhello\n</attached_file>"
            );
            assert_eq!(blocks[1]["type"], "image");
            assert_eq!(blocks[1]["mimeType"], format.to_mime_type());
            assert_eq!(
                blocks[1]["data"],
                crate::voice::b64_encode(&fs::read(&path).unwrap())
            );
        }
        fs::write(&path, b"\x89PNG\r\n\x1a\nbad").unwrap();
        assert!(read_content(&ctx, &path).is_err());
    }
}
