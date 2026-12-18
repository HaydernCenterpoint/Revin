use crate::platform;
use eframe::egui::Context;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    io::{self, Read, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Duration,
};

const COLS: u16 = 110;
const ROWS: u16 = 32;
const SCROLLBACK: usize = 400;

#[derive(Default)]
pub struct TerminalPane {
    pub open: bool,
    pub input: String,
    pub output: String,
    shell: Option<Shell>,
}

struct Shell {
    input: SyncSender<String>,
    output: Receiver<Vec<u8>>,
    screen: vt100::Parser,
}

impl Shell {
    fn start(ctx: Context, mut cmd: CommandBuilder, folder: &Path) -> Self {
        cmd.cwd(folder);
        let (input, commands) = mpsc::sync_channel(32);
        let (events, output) = mpsc::sync_channel(64);
        thread::spawn(move || {
            let result = run_shell(&ctx, cmd, commands, &events);
            let message = match result {
                Ok(status) => format!("\r\n[exit {status}]"),
                Err(e) => format!("\r\n[terminal error: {e}]"),
            };
            let _ = events.send(message.into_bytes());
            drop(events);
            ctx.request_repaint();
        });
        Self {
            input,
            output,
            screen: vt100::Parser::new(ROWS, COLS, SCROLLBACK),
        }
    }

    fn snapshot(&mut self) -> String {
        let mut text = String::new();
        let screen = self.screen.screen_mut();
        screen.set_scrollback(SCROLLBACK);
        loop {
            let offset = screen.scrollback();
            if offset == 0 {
                break;
            }
            let count = offset.min(ROWS as usize);
            for (index, row) in screen.rows(0, COLS).take(count).enumerate() {
                text.push_str(&row);
                if !screen.row_wrapped(index as u16) {
                    text.push('\n');
                }
            }
            screen.set_scrollback(offset - count);
        }
        text.push_str(&screen.contents());
        text
    }
}

fn run_shell(
    ctx: &Context,
    cmd: CommandBuilder,
    commands: Receiver<String>,
    events: &SyncSender<Vec<u8>>,
) -> io::Result<u32> {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: ROWS,
            cols: COLS,
            ..Default::default()
        })
        .map_err(io::Error::other)?;
    let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
    let mut writer = pair.master.take_writer().map_err(io::Error::other)?;
    let mut child = pair.slave.spawn_command(cmd).map_err(io::Error::other)?;
    drop(pair.slave);
    let tx = events.clone();
    let repaint = ctx.clone();
    let reader_task = thread::spawn(move || {
        let mut data = [0; 8192];
        loop {
            match reader.read(&mut data) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(data[..n].to_vec()).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });
    let status = loop {
        match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(data) => {
                if let Err(err) = writer
                    .write_all(data.as_bytes())
                    .and_then(|_| writer.flush())
                {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(err);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = child.kill();
                break child.wait()?;
            }
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
    };
    drop(writer);
    drop(pair.master);
    let _ = reader_task.join();
    Ok(status.exit_code())
}

impl TerminalPane {
    pub fn active(&self) -> bool {
        self.shell.is_some()
    }

    pub fn clear(&mut self) {
        self.output.clear();
        if let Some(shell) = &mut self.shell {
            shell.screen = vt100::Parser::new(ROWS, COLS, SCROLLBACK);
        }
    }

    pub fn interrupt(&self) {
        if let Some(shell) = &self.shell {
            let _ = shell.input.try_send("\x03".into());
        }
    }

    pub fn submit(&mut self, ctx: Context, folder: &Path) {
        if !self.active() && self.input.trim().is_empty() {
            return;
        }
        let shell = self
            .shell
            .get_or_insert_with(|| Shell::start(ctx, platform::shell(), folder));
        match shell.input.try_send(format!("{}\r", self.input)) {
            Ok(()) => self.input.clear(),
            Err(_) => self
                .output
                .push_str("\n[Terminal unavailable. Retry the command.]"),
        }
    }

    pub fn poll(&mut self) {
        let Some(shell) = &mut self.shell else { return };
        let mut changed = false;
        let mut ended = false;
        for _ in 0..64 {
            match shell.output.try_recv() {
                Ok(data) => {
                    shell.screen.process(&data);
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        if changed {
            self.output = shell.snapshot();
        }
        if ended {
            self.shell = None;
        }
    }
}

#[cfg(all(test, unix))]
#[test]
fn closing_terminal_stops_the_shell_after_long_output() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = CommandBuilder::new("/bin/sh");
    cmd.arg("-i");
    let mut shell = Shell::start(Context::default(), cmd, dir.path());
    shell
        .input
        .send("i=0; while [ $i -lt 550 ]; do echo row-$i; i=$((i+1)); done\r".into())
        .unwrap();
    loop {
        let bytes = shell.output.recv_timeout(Duration::from_secs(5)).unwrap();
        shell.screen.process(&bytes);
        if shell.screen.screen().contents().contains("row-549") {
            break;
        }
    }
    let snapshot = shell.snapshot();
    assert!(snapshot.contains("row-200\nrow-201") && snapshot.contains("row-549"));
    assert!(!snapshot.contains("row-50\n"));
    assert_eq!(snapshot, shell.snapshot());
    drop(shell.input);
    let mut result = String::new();
    while let Ok(bytes) = shell.output.recv_timeout(Duration::from_secs(5)) {
        result.push_str(&String::from_utf8_lossy(&bytes));
    }
    assert!(result.contains("[exit "), "{result}");
}

#[cfg(all(test, unix))]
#[test]
fn separate_terminals_keep_their_own_shell_state() {
    let folder = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let run = |value: &str| {
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.arg("-i");
        let shell = Shell::start(ctx.clone(), cmd, folder.path());
        shell.input.send(format!("name={value}\r")).unwrap();
        shell
            .input
            .send("echo result-$name\rexit\r".into())
            .unwrap();
        shell
    };
    let first = run("one");
    let second = run("two");
    for (shell, expected, other) in [
        (first, "result-one", "result-two"),
        (second, "result-two", "result-one"),
    ] {
        let mut text = String::new();
        while let Ok(bytes) = shell.output.recv_timeout(Duration::from_secs(5)) {
            text.push_str(&String::from_utf8_lossy(&bytes));
        }
        assert!(text.contains(expected) && !text.contains(other), "{text}");
        assert!(text.contains("[exit 0]"));
    }
}
