use super::*;
use image::{ImageFormat, ImageReader};
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read},
    path::Path,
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
    Loading(mpsc::Receiver<Result<String, String>>),
}

impl Content {
    pub fn load(
        ctx: &Context,
        job: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        Self::Loading(rx)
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

const IMAGE_LIMIT: u64 = 5 * 1024 * 1024;

fn read_content(ctx: &Context, path: &Path) -> Result<Content, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(IMAGE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > IMAGE_LIMIT {
        return Err("Attach PNG or JPEG images up to 5 MiB or text up to 200 KB.".into());
    }
    match image::guess_format(&bytes) {
        Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg)) => {
            let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(96 * 1024 * 1024);
            reader.limits(limits);
            let image = reader
                .decode()
                .map_err(|e| format!("Cannot read image: {e}"))?;
            let thumb = image.thumbnail(240, 160).into_rgba8();
            let pixels = ColorImage::from_rgba_unmultiplied(
                [thumb.width() as usize, thumb.height() as usize],
                &thumb,
            );
            Ok(Content::Image {
                mime: format.to_mime_type(),
                data: crate::voice::b64_encode(&bytes),
                preview: ctx.load_texture("attachment", pixels, TextureOptions::LINEAR),
            })
        }
        _ if bytes.len() > 200_000 || bytes.contains(&0) => {
            Err("Attach text up to 200 KB or a PNG or JPEG image.".into())
        }
        _ => String::from_utf8(bytes)
            .map(Content::Text)
            .map_err(|_| "Expected UTF-8 text or a PNG or JPEG image.".into()),
    }
}

pub fn has_image(files: &[Attachment]) -> bool {
    files
        .iter()
        .any(|(_, file)| matches!(file, Content::Image { .. }))
}

pub fn prompt_blocks(mut text: String, files: &[Attachment]) -> Vec<Value> {
    let mut blocks = vec![];
    let mut attach = |name: &str, content: &str| {
        text.push_str(&format!(
            "\n\n<attached_file name=\"{name}\">\n{content}\n</attached_file>"
        ))
    };
    for (name, file) in files {
        match file {
            Content::Text(content) => attach(name, content),
            // Sent before the worker finished: wait, so the prompt never loses its context.
            Content::Loading(rx) => match rx.recv() {
                Ok(Ok(content)) => attach(name, &content),
                Ok(Err(e)) => attach(name, &format!("({e})")),
                Err(_) => attach(name, "(could not be read)"),
            },
            Content::Image { mime, data, .. } => {
                blocks.push(json!({"type":"image","mimeType":mime,"data":data}))
            }
        }
    }
    blocks.insert(0, json!({"type":"text","text":text}));
    blocks
}

impl App {
    pub fn attach_path(&mut self, path: &Path, name: String) {
        match read_content(&self.ctx, path) {
            Ok(file) => self.attachments.push((name, file)),
            Err(e) => self.notice = e,
        }
    }

    pub fn poll_attachments(&mut self) {
        let notice = &mut self.notice;
        self.attachments.retain_mut(|(name, file)| {
            let Content::Loading(rx) = file else {
                return true;
            };
            match rx.try_recv() {
                Ok(Ok(text)) => *file = Content::Text(text),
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
                        let loading = if matches!(content, Content::Loading(_)) {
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
