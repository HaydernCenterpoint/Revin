//! Pictures, videos and sound from this computer, shown in the Browser tab.
//!
//! The tab only opens web pages, so a small server on this computer hands it the files the user
//! opened. Each file has an address nobody else can guess.
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const KINDS: [(&str, &str); 20] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("ico", "image/x-icon"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/mp4"),
    ("webm", "video/webm"),
    ("ogv", "video/ogg"),
    ("mp3", "audio/mpeg"),
    ("m4a", "audio/mp4"),
    ("aac", "audio/aac"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("flac", "audio/flac"),
];

fn kind(path: &Path) -> Option<&'static str> {
    let ending = path.extension()?.to_str()?.to_ascii_lowercase();
    KINDS.iter().find(|(name, _)| *name == ending).map(|(_, kind)| *kind)
}

/// Whether a file is something to look at or listen to, and not text.
pub fn is_media(path: &Path) -> bool {
    kind(path).is_some()
}

pub fn is_sound(path: &Path) -> bool {
    kind(path).is_some_and(|kind| kind.starts_with("audio"))
}

/// A video or a sound.
pub fn is_clip(path: &Path) -> bool {
    kind(path).is_some_and(|kind| !kind.starts_with("image"))
}

type Shared = Arc<Mutex<Vec<(String, PathBuf)>>>;

pub struct Player {
    port: u16,
    files: Shared,
}

impl Player {
    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let files = Shared::default();
        let shared = files.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                thread::spawn(move || {
                    let _ = serve(stream, &shared);
                });
            }
        });
        Ok(Self { port, files })
    }

    /// The address of a page that shows the file.
    pub fn address(&self, path: &Path) -> String {
        let mut files = self.files.lock().unwrap();
        let known = files.iter().find(|(_, other)| other == path).map(|(key, _)| key.clone());
        let key = known.unwrap_or_else(|| {
            let key = secret();
            files.push((key.clone(), path.to_owned()));
            key
        });
        format!("http://127.0.0.1:{}/{key}/", self.port)
    }

    /// The file behind an address, to show its name instead.
    pub fn file(&self, address: &str) -> Option<PathBuf> {
        let rest = address.strip_prefix(&format!("http://127.0.0.1:{}/", self.port))?;
        let key = rest.split('/').next()?;
        let files = self.files.lock().unwrap();
        files.iter().find(|(other, _)| other == key).map(|(_, path)| path.clone())
    }
}

/// 256 bits that cannot be guessed.
pub fn secret() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    // Every `RandomState` is keyed by the system's random numbers.
    let part = |i| {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u32(i);
        format!("{:016x}", hasher.finish())
    };
    (0..4).map(part).collect()
}

/// The first and last byte a player asks for. `None` when that is not in the file.
fn range(header: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = header.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (from, to) = match (from.trim(), to.trim()) {
        ("", tail) => (size.saturating_sub(tail.parse().ok()?), last),
        (from, "") => (from.parse().ok()?, last),
        (from, to) => (from.parse().ok()?, to.parse::<u64>().ok()?.min(last)),
    };
    (from <= to).then_some((from, to))
}

fn page(kind: &str) -> String {
    let view = match kind.split('/').next() {
        Some("image") => r#"<img src="file" onclick="document.body.classList.toggle('full')">"#,
        Some("audio") => r#"<audio src="file" controls autoplay></audio>"#,
        _ => r#"<video src="file" controls></video>"#,
    };
    format!(
        "<!doctype html><meta charset=utf-8><style>html,body{{margin:0;height:100%;background:#141518}}\
         body{{display:grid;place-items:center}}img,video{{max-width:100vw;max-height:100vh}}\
         img{{cursor:zoom-in}}.full{{display:block}}.full img{{max-width:none;max-height:none;cursor:zoom-out}}</style>{view}"
    )
}

fn serve(mut stream: TcpStream, files: &Shared) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut lines = BufReader::new(stream.try_clone()?.take(64 * 1024)).lines();
    let first = lines.next().transpose()?.unwrap_or_default();
    let mut wanted = None;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("range")
        {
            wanted = Some(value.trim().to_owned());
        }
    }
    let mut words = first.split(' ');
    let (method, target) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let mut parts = target.trim_start_matches('/').split('/');
    let (key, rest) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let path = files.lock().unwrap().iter().find(|(other, _)| other == key).map(|(_, path)| path.clone());
    let shown = path.as_deref().and_then(kind).filter(|_| method == "GET");
    // Other pages in the tab get nothing they could read or embed.
    let common = "Connection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
                  Cross-Origin-Resource-Policy: same-origin\r\n";
    let (Some(path), Some(kind)) = (path, shown) else {
        return write!(stream, "HTTP/1.1 404 Not Found\r\n{common}Content-Length: 0\r\n\r\n");
    };
    if rest.is_empty() {
        let page = page(kind);
        return write!(
            stream,
            "HTTP/1.1 200 OK\r\n{common}Content-Type: text/html\r\nContent-Length: {}\r\n\r\n{page}",
            page.len()
        );
    }
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let (status, from, length) = match &wanted {
        None => ("200 OK", 0, size),
        Some(header) => match range(header, size) {
            Some((from, to)) => ("206 Partial Content", from, to - from + 1),
            None => {
                let answer = "416 Range Not Satisfiable";
                return write!(stream, "HTTP/1.1 {answer}\r\n{common}Content-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n");
            }
        },
    };
    write!(stream, "HTTP/1.1 {status}\r\n{common}Content-Type: {kind}\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\n")?;
    if wanted.is_some() {
        write!(stream, "Content-Range: bytes {from}-{}/{size}\r\n", from + length - 1)?;
    }
    stream.write_all(b"\r\n")?;
    file.seek(SeekFrom::Start(from))?;
    io::copy(&mut file.take(length), &mut stream)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_can_jump_and_strangers_get_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Clip.MP4");
        std::fs::write(&path, b"0123456789").unwrap();
        let player = Player::start().unwrap();
        let address = player.address(&path);
        assert_eq!(address, player.address(&path));
        assert_eq!(player.file(&address), Some(path));
        assert_eq!(player.file("http://127.0.0.1:1/x/"), None);
        let ask = |target: &str, extra: &str| {
            let mut stream = TcpStream::connect(("127.0.0.1", player.port)).unwrap();
            write!(stream, "GET {target} HTTP/1.1\r\nHost: x\r\n{extra}\r\n").unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            text
        };
        let root = &address[address.rfind(&player.port.to_string()).unwrap() + player.port.to_string().len()..];
        assert!(ask(root, "").contains("<video"));
        let file = format!("{root}file");
        assert!(ask(&file, "").ends_with("\r\n\r\n0123456789"));
        let part = ask(&file, "Range: bytes=3-5\r\n");
        assert!(part.starts_with("HTTP/1.1 206") && part.contains("bytes 3-5/10") && part.ends_with("\r\n\r\n345"), "{part}");
        assert!(ask(&file, "range: bytes=-2\r\n").ends_with("89"));
        assert!(ask(&file, "Range: bytes=20-\r\n").starts_with("HTTP/1.1 416"));
        assert!(ask("/guess/file", "").starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn text_stays_in_the_editor() {
        assert!(is_media(Path::new("a/B.PNG")) && is_media(Path::new("a.webm")));
        assert!(!is_media(Path::new("logo.svg")) && !is_media(Path::new("main.rs")) && !is_media(Path::new("mp4")));
    }
}
