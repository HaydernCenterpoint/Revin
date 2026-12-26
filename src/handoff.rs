//! Goes on with a session in Devin Cloud, or with a cloud session on this computer.
//!
//! The other side starts a new session that gets the conversation with the first message. On the way
//! to the cloud it also gets the changes that are not pushed, after the user has seen which files.
use super::*;
use agent::{Backend, ChatItem};
use import::Import;
use std::{path::Path, process::Command, sync::mpsc::{self, Receiver}};

/// About forty thousand tokens. Larger work is better pushed.
const LARGEST: usize = 120_000;
/// Files that often hold passwords never go along.
const PRIVATE: [&str; 9] = [
    ":(exclude,icase,glob)**/.env*", ":(exclude,icase,glob)**/*.pem", ":(exclude,icase,glob)**/*.key",
    ":(exclude,icase,glob)**/*.pfx", ":(exclude,icase,glob)**/*.p12", ":(exclude,icase,glob)**/id_rsa*",
    ":(exclude,icase,glob)**/id_ed25519*", ":(exclude,icase,glob)**/*credentials*", ":(exclude,icase,glob)**/*secret*",
];

#[derive(Debug, Default, PartialEq)]
struct Work {
    /// Where the cloud finds the repository. Empty when there is no place.
    remote: String,
    branch: String,
    /// The last commit the remote has.
    base: String,
    files: Vec<String>,
    patch: String,
}

pub struct Handoff {
    import: Import,
    found: Receiver<Work>,
    work: Option<Work>,
}

fn git(folder: &Path, index: Option<&Path>, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    platform::background(&mut command).args(["-c", "core.quotepath=off"]).args(args).current_dir(folder);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    let output = command.output().ok().filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// An address without the password some have in them.
fn public_address(remote: &str) -> String {
    match remote.trim().split_once("://") {
        Some((scheme, rest)) => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            let host = host.rsplit('@').next().unwrap_or(host);
            format!("{scheme}://{host}/{path}")
        }
        None => remote.trim().to_owned(),
    }
}

fn look(folder: &Path) -> Work {
    let line = |args: &[&str]| git(folder, None, args).map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
    let Some(root) = line(&["rev-parse", "--show-toplevel"]).map(PathBuf::from) else { return Work::default() };
    let remote = line(&["remote", "get-url", "origin"]).map(|remote| public_address(&remote)).unwrap_or_default();
    let mut work = Work { remote, branch: line(&["branch", "--show-current"]).unwrap_or_default(), ..Default::default() };
    // The newest commit that any branch of the remote has.
    let base = ["@{upstream}", "origin/HEAD", "origin/main", "origin/master"]
        .iter()
        .find_map(|name| line(&["merge-base", "HEAD", name]));
    let Some(base) = base.filter(|_| !work.remote.is_empty()) else { return work };
    // New files show up in a copy of the index, so the real one stays as it is.
    let index = std::env::temp_dir().join(format!("revin-handoff-{}", std::process::id()));
    let real = line(&["rev-parse", "--path-format=absolute", "--git-path", "index"]);
    if real.is_some_and(|real| fs::copy(real, &index).is_ok()) {
        let _ = git(&root, Some(&index), &["add", "-N", "--", "."]);
        let diff = |kind: &str| {
            let mut args = vec!["diff", "--no-ext-diff", "--no-color", kind, &base, "--", "."];
            args.extend(PRIVATE);
            git(&root, Some(&index), &args).unwrap_or_default()
        };
        work.files = diff("--name-only").lines().map(str::to_owned).collect();
        work.patch = diff("--patch");
    }
    let _ = fs::remove_file(index);
    work.base = base;
    work
}

/// What the cloud has to know about the code.
fn cloud_note(work: &Work, with_changes: bool) -> String {
    if work.remote.is_empty() {
        return "The project is on the user's computer and has no remote repository, so you cannot see its files. Ask for what you need.\n".into();
    }
    let mut note = format!("The code is in {}", work.remote);
    if !work.branch.is_empty() {
        note.push_str(&format!(", and the user is on the branch {}", work.branch));
    }
    note.push_str(". Paths in the conversation are on the user's computer.\n");
    if with_changes && !work.patch.is_empty() {
        let patch = work.patch.replace("</revin_import>", "</ revin_import>");
        note.push_str(&format!(
            "The user has changes that are not in the remote. Start from commit {} and apply this patch before you go on:\n<patch>\n{patch}</patch>\n",
            work.base
        ));
    } else if !work.files.is_empty() {
        note.push_str("The user has changes that are not in the remote, and you do not have them.\n");
    }
    note
}

const LOCAL_NOTE: &str = "It ran on a computer of Devin Cloud. You are on the user's own computer now. Work from there is here \
only if it was pushed: look for its branch or pull request, and ask before you switch branches or overwrite local changes.\n";

impl App {
    /// Whether this session can go on at the other side.
    pub(crate) fn can_hand_off(&self) -> bool {
        self.chat.id.is_some()
            && !self.chat.waiting
            && !matches!(self.chat.backend, Backend::Remote(_) | Backend::Analysis(_))
            && self.chat.items.iter().any(|item| matches!(item, ChatItem::User(_)))
            && self.auth.is_ready()
    }

    pub(crate) fn hand_off(&mut self) {
        let from = if self.chat.is_cloud() { "Devin Cloud".to_owned() } else { self.chat.agent_name().to_owned() };
        let mut import = Import::of_chat(&self.chat, from);
        if self.chat.is_cloud() {
            import.about = LOCAL_NOTE.into();
            let folder = self.folder.clone();
            self.continue_with(import, folder, SendTarget::Local);
            return;
        }
        let (tx, found) = mpsc::channel();
        let (folder, ctx) = (self.folder.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(look(&folder));
            ctx.request_repaint();
        });
        self.desktop.handoff = Some(Handoff { import, found, work: None });
    }

    pub(crate) fn handoff_dialog(&mut self, ctx: &Context) {
        let Some(handoff) = &mut self.desktop.handoff else { return };
        if handoff.work.is_none() {
            handoff.work = handoff.found.try_recv().ok();
        }
        let mut choice = None;
        let modal = Modal::new(Id::unique("handoff_dialog")).show(ctx, |ui| {
            ui.set_width(440.);
            let text = |ui: &mut Ui, text: &str, ink: Color32| {
                ui.add(Label::new(RichText::new(text).size(13.).color(ink)).wrap());
            };
            ui.label(RichText::new("Continue in Devin Cloud").font(semi(15.)));
            ui.add_space(4.);
            text(ui, "A new cloud session gets this conversation with your next message. This one stays here.", theme::fg2());
            ui.add_space(8.);
            let Some(work) = &handoff.work else {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(13.));
                    ui.label("Looking at your changes…");
                });
                if ui.button("Cancel").clicked() {
                    choice = Some(None);
                }
                return;
            };
            let fits = work.patch.len() <= LARGEST;
            if work.remote.is_empty() {
                text(ui, "This project has no remote repository, so Devin Cloud cannot see its files.", theme::amber());
            } else {
                let branch = if work.branch.is_empty() { String::new() } else { format!(", branch {}", work.branch) };
                text(ui, &format!("{}{branch}", work.remote), theme::fg2());
            }
            if !work.files.is_empty() {
                ui.add_space(8.);
                let title = format!("{} not pushed", count_label(work.files.len() as u64, "changed file", "changed files"));
                ui.label(RichText::new(title).font(semi(12.5)));
                ScrollArea::vertical().id_salt("handoff_files").max_height(200.).show(ui, |ui| {
                    for file in &work.files {
                        text(ui, file, theme::fg2());
                    }
                });
                if !fits {
                    text(ui, "These changes are too large to send. Push them first if Devin needs them.", theme::amber());
                }
            }
            ui.add_space(12.);
            ui.horizontal(|ui| {
                let changes = !work.files.is_empty() && fits;
                let main = if changes { "Send with changes" } else { "Continue" };
                let label = RichText::new(main).color(theme::on_primary());
                if ui.add(Button::new(label).fill(theme::primary()).corner_radius(7)).clicked() {
                    choice = Some(Some(changes));
                }
                if changes && ui.button("Without changes").clicked() {
                    choice = Some(Some(false));
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(None);
                }
            });
        });
        if choice.is_none() && modal.should_close() {
            choice = Some(None);
        }
        let Some(choice) = choice else { return };
        let Some(mut handoff) = self.desktop.handoff.take() else { return };
        if let (Some(with_changes), Some(work)) = (choice, handoff.work) {
            handoff.import.about = cloud_note(&work, with_changes);
            let folder = self.folder.clone();
            self.continue_with(handoff.import, folder, SendTarget::Cloud);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Chat;

    #[test]
    fn passwords_in_addresses_stay_here() {
        assert_eq!(public_address("https://me:token@github.com/a/b.git\n"), "https://github.com/a/b.git");
        assert_eq!(public_address("git@github.com:a/b.git"), "git@github.com:a/b.git");
    }

    #[test]
    fn unpushed_work_is_found_without_touching_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let (far, here) = (dir.path().join("far"), dir.path().join("here"));
        fs::create_dir_all(&far).unwrap();
        fs::create_dir_all(&here).unwrap();
        let run = |folder: &Path, args: &[&str]| git(folder, None, args).unwrap_or_else(|| panic!("git {args:?}"));
        run(&far, &["init", "--bare", "-q"]);
        run(&here, &["init", "-q", "-b", "main"]);
        let commit = |name: &str| {
            run(&here, &["add", "."]);
            run(&here, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", name]);
        };
        fs::write(here.join("a.txt"), "one\n").unwrap();
        commit("first");
        assert_eq!(look(&here).remote, "");
        run(&here, &["remote", "add", "origin", far.to_str().unwrap()]);
        run(&here, &["push", "-q", "-u", "origin", "main"]);
        assert!(look(&here).files.is_empty());
        fs::write(here.join("b.txt"), "committed\n").unwrap();
        commit("second");
        fs::write(here.join("a.txt"), "two\n").unwrap();
        fs::write(here.join("mới.txt"), "new\n").unwrap();
        fs::write(here.join(".env"), "PASSWORD=x\n").unwrap();
        let before = run(&here, &["status", "--porcelain"]);
        let work = look(&here);
        assert_eq!(work.files, ["a.txt", "b.txt", "mới.txt"]);
        assert!(work.patch.contains("+two") && work.patch.contains("+new") && !work.patch.contains("PASSWORD"));
        assert_eq!(run(&here, &["status", "--porcelain"]), before);
        let note = cloud_note(&work, true);
        assert!(note.contains("branch main") && note.contains(&work.base) && note.contains("+committed"));
        assert!(!cloud_note(&work, false).contains("+two"));
        assert!(cloud_note(&Work::default(), true).contains("no remote"));
    }

    #[test]
    fn the_conversation_goes_along() {
        let mut chat = Chat::new(Backend::Cloud, Some("s".into()), "Fix it".into());
        chat.items.push(ChatItem::User("fix it\n[Attached: a.png]".into()));
        chat.items.push(ChatItem::Assistant("done".into()));
        chat.items.push(ChatItem::Notice("only here".into()));
        let mut import = Import::of_chat(&chat, "Devin Cloud".into());
        import.about = LOCAL_NOTE.into();
        let mut next = Chat::new(Backend::Local, None, import.title.clone());
        next.show_import(std::sync::Arc::new(import), false);
        let sent = next.prompt("go on".into(), &[]);
        let text = sent["params"]["prompt"][0]["text"].as_str().unwrap();
        assert!(text.contains("Devin Cloud") && text.contains("### Assistant\ndone") && text.contains("pull request"));
        assert!(!text.contains("only here") && text.ends_with("go on"));
    }
}
