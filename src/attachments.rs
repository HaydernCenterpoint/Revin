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

fn read_content(ctx: &Context, path: &Path) -> Result<Content, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err("Attach an image up to 32 MiB or text up to 200 KB.".into());
    }
    match image::guess_format(&bytes) {
        Ok(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp) => {
            image_content(ctx, bytes)
        }
        _ if bytes.len() > 200_000 || bytes.contains(&0) => {
            Err("Attach text up to 200 KB, or a PNG, JPEG, WebP or BMP image.".into())
        }
        _ => String::from_utf8(bytes)
            .map(Content::Text)
            .map_err(|_| "Expected UTF-8 text, or a PNG, JPEG, WebP or BMP image.".into()),
    }
}

pub fn has_image(files: &[Attachment]) -> bool {
    files
        .iter()
        .any(|(_, file)| matches!(file, Content::Image { .. } | Content::Loading { image: true, .. }))
}

pub fn prompt_blocks(mut text: String, files: &[Attachment]) -> Vec<Value> {
    let mut blocks = vec![];
    let mut attach = |name: &str, content: &str| {
        text.push_str(&format!(
            "\n\n<attached_file name=\"{name}\">\n{content}\n</attached_file>"
        ))
    };
    let mut add = |name: &str, file: &Content| match file {
        Content::Text(content) => attach(name, content),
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
                        let loading = if matches!(content, Content::Loading { .. }) {
                            " (loading)"
                        } else {
                            ""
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
    fn prompts_wait_for_attachments_that_are_still_loading() {
        let ctx = Context::default();
        let slow = Content::load(&ctx, || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            Ok("late".into())
        });
        let failed = Content::load(&ctx, || Err("No uncommitted changes".into()));
        let blocks = prompt_blocks("look".into(), &[("a".into(), slow), ("b".into(), failed)]);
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
            let blocks = prompt_blocks("look".into(), &files);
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
