use super::*;
use crate::attachments::{Attachment, Content};

/// An edit belongs to one chat turn and one exact version of an editor buffer.
pub struct InlineEdit {
    path: PathBuf,
    before: String,
    range: std::ops::Range<usize>,
    label: String,
    pub response_start: Option<usize>,
}

impl InlineEdit {
    pub(super) fn new(tab: &Tab, selection: text::CCursorRange, label: String) -> Self {
        let start = selection.as_sorted_char_range().start.0;
        let byte = tab
            .content
            .chars()
            .take(start)
            .map(char::len_utf8)
            .sum::<usize>();
        Self {
            path: tab.path.clone(),
            before: tab.content.clone(),
            range: byte..byte + selection.slice_str(&tab.content).len(),
            label,
            response_start: None,
        }
    }

    pub fn attached(&self, files: &[Attachment]) -> bool {
        files.iter().any(|(name, file)| {
            name == &self.label
                && matches!(file, Content::Text(s) if s == &self.before[self.range.clone()])
        })
    }

    pub fn replacement<'a>(&self, index: usize, body: &'a str) -> Option<&'a str> {
        if index < self.response_start? {
            return None;
        }
        let mut fences = body.match_indices("```");
        let (open, _) = fences.next()?;
        let (close, _) = fences.next()?;
        if fences.next().is_some()
            || !body[..open].trim().is_empty()
            || !body[close + 3..].trim().is_empty()
        {
            return None;
        }
        let (_, code) = body[open + 3..close].split_once('\n')?;
        code.strip_suffix("\r\n")
            .or_else(|| code.strip_suffix('\n'))
    }
}

impl Editor {
    pub fn apply_inline(&mut self, edit: &InlineEdit, code: &str) -> Result<(), &'static str> {
        let Some(index) = self.tabs.iter().position(|tab| tab.path == edit.path) else {
            return Err("Reopen the original file before applying the suggestion.");
        };
        let tab = &mut self.tabs[index];
        if tab.content != edit.before
            || fs::read_to_string(&tab.path).as_ref().ok() != Some(&tab.original)
        {
            return Err("The file has changed. Select the code again to request a new edit.");
        }
        let newline = if tab.content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut replacement = code.replace("\r\n", "\n").replace('\n', newline);
        if edit.before[edit.range.clone()].ends_with('\n')
            && !replacement.is_empty()
            && !replacement.ends_with('\n')
        {
            replacement.push_str(newline);
        }
        tab.content.replace_range(edit.range.clone(), &replacement);
        tab.compare = true;
        self.active = index;
        self.diff_view = None;
        self.find.open = false;
        Ok(())
    }
}

#[test]
fn inline_edit_rejects_stale_buffers_and_preserves_crlf() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.txt");
    let original = "α\r\nold\r\nend";
    fs::write(&path, original).unwrap();
    let mut editor = Editor::default();
    editor.open(path.clone()).unwrap();
    let range = text::CCursorRange::two(text::CCursor::new(8), text::CCursor::new(3));
    let mut edit = InlineEdit::new(&editor.tabs[0], range, "file.txt:2-2".into());
    assert!(edit.attached(&[("file.txt:2-2".into(), "old\r\n".into())]));
    edit.response_start = Some(1);
    let body = "```txt\nÈ\nnew\n```";
    assert!(edit.replacement(0, body).is_none());
    assert!(edit.replacement(1, &format!("{body}\n{body}")).is_none());
    let code = edit.replacement(1, body).unwrap();
    fs::write(&path, "external edit").unwrap();
    assert!(editor.apply_inline(&edit, code).is_err());
    assert_eq!(editor.tabs[0].content, original);
    fs::write(&path, original).unwrap();
    editor.apply_inline(&edit, code).unwrap();
    assert_eq!(editor.tabs[0].content, "α\r\nÈ\r\nnew\r\nend");
    assert!(editor.apply_inline(&edit, code).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}
