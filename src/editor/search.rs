use eframe::egui::Context;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

const MAX_FILES: usize = 1200;
const MAX_HITS: usize = 150;

pub(super) struct SearchHit {
    pub path: PathBuf,
    pub line: usize,
    pub preview: String,
}

#[derive(Default)]
struct Results {
    hits: Vec<SearchHit>,
    partial: bool,
    files: usize,
}

struct Pending {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Results>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct FolderSearch {
    pending: Option<Pending>,
    results: Option<Results>,
    failed: bool,
}

impl FolderSearch {
    pub fn start(&mut self, folder: &Path, query: &str, ctx: &Context) {
        *self = Self::default();
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return;
        }
        let folder = folder.to_owned();
        let ctx = ctx.clone();
        // Each request has its own receiver, so a late reply cannot replace newer results.
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.pending = Some(Pending {
            cancel: cancel.clone(),
            rx,
        });
        thread::spawn(move || {
            let mut results = Results::default();
            results.scan(&folder, &query, &cancel);
            if tx.send(results).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        match pending.rx.try_recv() {
            Ok(results) => self.results = Some(results),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => self.failed = true,
        }
        self.pending = None;
    }

    pub fn hits(&self) -> &[SearchHit] {
        self.results.as_ref().map_or(&[], |r| &r.hits)
    }

    pub fn status(&self) -> String {
        if self.pending.is_some() {
            return "Searching…".into();
        }
        if self.failed {
            return "Search failed · press Enter to retry".into();
        }
        let Some(results) = &self.results else {
            return "Press Enter to search".into();
        };
        let count = results.hits.len();
        let noun = if count == 1 { "match" } else { "matches" };
        let suffix = if results.partial {
            " · partial results"
        } else {
            ""
        };
        format!("{count} {noun}{suffix}")
    }
}

impl Results {
    fn scan(&mut self, root: &Path, query: &str, cancel: &AtomicBool) {
        let Ok(entries) = fs::read_dir(root) else {
            self.partial = true;
            return;
        };
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if self.files >= MAX_FILES || self.hits.len() >= MAX_HITS {
                self.partial = true;
                return;
            }
            if entry.and_then(|e| self.visit(e, query, cancel)).is_err() {
                self.partial = true;
            }
        }
    }

    fn visit(&mut self, entry: fs::DirEntry, query: &str, cancel: &AtomicBool) -> io::Result<()> {
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if !matches!(
                entry.file_name().to_string_lossy().as_ref(),
                ".git" | "target" | "node_modules" | ".venv" | "dist" | "build"
            ) {
                self.scan(&entry.path(), query, cancel);
            }
        } else if kind.is_file() {
            self.files += 1;
            if entry.metadata()?.len() > 400_000 {
                self.partial = true;
                return Ok(());
            }
            let path = entry.path();
            let bytes = fs::read(&path)?;
            let Ok(body) = std::str::from_utf8(&bytes) else {
                return Ok(());
            };
            if body.contains('\0') {
                return Ok(());
            }
            for (idx, line) in body.lines().enumerate() {
                if line.to_lowercase().contains(query) {
                    if self.hits.len() == MAX_HITS {
                        self.partial = true;
                        break;
                    }
                    self.hits.push(SearchHit {
                        path: path.clone(),
                        line: idx + 1,
                        preview: line.trim().chars().take(90).collect(),
                    });
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_results_and_preserves_line_numbers() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        fs::write(
            folder.path().join("file"),
            format!("header\n{}", "Àbc\n".repeat(MAX_HITS + 1)),
        )?;
        let mut results = Results::default();
        results.scan(folder.path(), "àbc", &AtomicBool::new(false));
        assert!(results.partial);
        assert_eq!(results.hits.len(), MAX_HITS);
        assert_eq!(results.hits[0].line, 2);
        Ok(())
    }

    #[test]
    fn changing_query_cancels_work_and_discards_stale_results() {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut search = FolderSearch {
            pending: Some(Pending {
                cancel: cancel.clone(),
                rx,
            }),
            ..Default::default()
        };
        tx.send(Results::default()).unwrap();
        search.start(Path::new("."), " ", &Context::default());
        search.poll();
        assert!(cancel.load(Ordering::Relaxed));
        assert!(search.results.is_none());
    }
}
