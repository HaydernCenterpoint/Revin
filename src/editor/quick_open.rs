use super::*;

#[derive(Default)]
pub(super) struct QuickOpen {
    folder: PathBuf,
    query: String,
    files: Vec<String>,
    pending: Option<Receiver<Vec<String>>>,
    loaded: bool,
    matches: Vec<usize>,
    selected: usize,
    error: Option<String>,
}

fn file_query(query: &str) -> (&str, Option<usize>) {
    let query = query.trim();
    if let Some((file, suffix)) = query.rsplit_once(':')
        && let Ok(line) = suffix.trim().parse::<usize>()
        && line > 0
    {
        return (file.trim(), Some(line));
    }
    (query, None)
}

impl QuickOpen {
    fn filter(&mut self) {
        self.selected = 0;
        self.error = None;
        let (name, _) = file_query(&self.query);
        let needle = name.replace('\\', "/").to_lowercase();
        if needle.is_empty() {
            self.matches = (0..self.files.len().min(100)).collect();
            return;
        }
        let mut ranked = Vec::new();
        for (i, file) in self.files.iter().enumerate() {
            let path = file.to_lowercase();
            if !path.contains(&needle) {
                continue;
            }
            let base = path.rsplit('/').next().unwrap_or(&path);
            let rank = (
                path != needle,
                base != needle,
                !base.starts_with(&needle),
                !base.contains(&needle),
            );
            ranked.push((rank, i));
        }
        if ranked.len() > 100 {
            ranked.select_nth_unstable(100);
            ranked.truncate(100);
        }
        ranked.sort_unstable();
        self.matches = ranked.into_iter().map(|(_, i)| i).collect();
    }

    fn poll(&mut self, ctx: &Context) {
        if self.pending.is_none() && !self.loaded {
            let root = self.folder.clone();
            let ctx = ctx.clone();
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || {
                if tx.send(add_menu::workspace_files(&root)).is_ok() {
                    ctx.request_repaint();
                }
            });
            self.pending = Some(rx);
        }
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(files) => {
                self.files = files;
                self.filter();
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Could not load files".into());
            }
        }
        self.pending = None;
        self.loaded = true;
    }

    fn show(&mut self, ui: &mut Ui, current: Option<&Tab>) -> Option<(PathBuf, Option<usize>)> {
        let (down, up, enter) = ui.input_mut(|input| {
            (
                input.consume_key(Modifiers::NONE, Key::ArrowDown),
                input.consume_key(Modifiers::NONE, Key::ArrowUp),
                input.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
        let input = search_field(ui, field, &mut self.query, "Search files by name or path");
        input.request_focus();
        if input.changed() {
            self.filter();
        }
        if let Some(error) = &self.error {
            ui.colored_label(theme::red(), error);
        }
        let (_, line) = file_query(&self.query);
        if self.query.starts_with(':') {
            let Some(tab) = current else {
                ui.label("Open a file to go to a line.");
                return None;
            };
            let count = tab.content.matches('\n').count() + 1;
            ui.label(format!("Go to line (1–{count})"));
            if enter && line.is_some_and(|n| n <= count) {
                return Some((tab.path.clone(), line));
            }
            return None;
        }
        self.poll(ui.ctx());
        if self.pending.is_some() {
            ui.spinner();
        } else if self.matches.is_empty() {
            ui.label("No matching files");
        } else {
            let count = self.matches.len();
            if up {
                self.selected = (self.selected + count - 1) % count;
            } else if down {
                self.selected = (self.selected + 1) % count;
            }
            let mut open = enter;
            let rows = ((ui.ctx().content_rect().height() - 190.) / 28.)
                .floor()
                .clamp(2., 12.);
            ScrollArea::vertical()
                .max_height(rows * 28.)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (row, &index) in self.matches.iter().enumerate() {
                        let path = &self.files[index];
                        let (bounds, response) = hover_row(ui, 28.);
                        let selected = row == self.selected;
                        if selected && (up || down || input.changed()) {
                            response.scroll_to_me(None);
                        }
                        selection_fill(ui, bounds, &response, selected);
                        let (icon, color) = file_icon(Path::new(path));
                        art::icon_resp(
                            ui,
                            bounds.left_center() + vec2(15., 0.),
                            icon,
                            14.,
                            color,
                            &response,
                        );
                        centered_label(
                            ui,
                            bounds.left_center() + vec2(30., 0.),
                            path,
                            FontId::proportional(13.),
                            theme::fg(),
                            bounds.width() - 38.,
                        );
                        if response.on_hover_text(path).clicked() {
                            self.selected = row;
                            open = true;
                        }
                    }
                });
            if open {
                return Some((
                    self.folder.join(&self.files[self.matches[self.selected]]),
                    line,
                ));
            }
        }
        if ui.button("Open file…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_directory(&self.folder)
                .pick_file()
        {
            return Some((path, None));
        }
        None
    }
}

impl Editor {
    pub(crate) fn open_picker(&mut self, folder: &Path, line: bool) {
        self.quick_open = Some(QuickOpen {
            folder: folder.to_owned(),
            query: if line { ":".into() } else { String::new() },
            ..Default::default()
        });
    }

    pub(crate) fn picker_open(&self) -> bool {
        self.quick_open.is_some()
    }

    pub(crate) fn show_picker(&mut self, ctx: &Context) -> bool {
        let Some(picker) = &mut self.quick_open else {
            return false;
        };
        let id = Id::unique("editor_quick_open");
        let dialog = Modal::new(id)
            .area(Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0., 45.)))
            .frame(
                Frame::popup(&ctx.global_style())
                    .corner_radius(9)
                    .inner_margin(8),
            )
            .backdrop_color(Color32::from_black_alpha(48))
            .show(ctx, |ui| {
                motion::popup_enter(ui, id.with("open_anim"), 0.97, 10.);
                ui.set_width((ctx.content_rect().width() - 48.).min(580.));
                picker.show(ui, self.tabs.get(self.active))
            });
        if dialog.should_close() {
            self.quick_open = None;
        } else if let Some((path, line)) = dialog.inner {
            let result = match line {
                Some(n) => self.open_location(path, n),
                None => self.open(path),
            };
            if let Err(e) = result {
                if let Some(picker) = &mut self.quick_open {
                    picker.error = Some(e.to_string());
                }
            } else {
                self.find.open = false;
                self.quick_open = None;
                ctx.request_repaint();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_suffix_preserves_paths_and_uses_one_based_lines() {
        assert_eq!(file_query(":433"), ("", Some(433)));
        assert_eq!(file_query(r"C:\dir\a.rs:12"), (r"C:\dir\a.rs", Some(12)));
        assert_eq!(file_query("a:0"), ("a:0", None));
        assert_eq!(file_query("a:tag"), ("a:tag", None));
    }

    #[test]
    fn exact_file_after_the_result_limit_wins_over_path_matches() {
        let mut picker = QuickOpen {
            files: (0..120).map(|i| format!("src/città.rs/{i}")).collect(),
            query: "Città.rs:8".into(),
            ..Default::default()
        };
        picker.files.push("src/città.rs".into());
        picker.filter();
        assert_eq!(picker.matches.len(), 100);
        assert_eq!(picker.matches[0], 120);
        picker.query = r"src\città.rs\119".into();
        picker.filter();
        assert_eq!(picker.matches, [119]);
    }
}
