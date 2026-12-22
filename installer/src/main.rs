//! The single file people download. It unpacks Revin to a temporary folder and starts Revin's own
//! setup screen from there. The payload sits at the end of this program:
//! gzip data, its length as eight bytes, then `MAGIC`.
#![windows_subsystem = "windows"]
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    env, fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
};

const MAGIC: &[u8; 8] = b"REVINPK1";

fn bad(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text)
}

/// `RevinSetup.exe --pack <output> <file>...` builds the download.
fn pack(output: &Path, files: &[PathBuf]) -> io::Result<()> {
    let mut data = GzEncoder::new(Vec::new(), Compression::best());
    data.write_all(&(files.len() as u32).to_le_bytes())?;
    for file in files {
        let name = file.file_name().ok_or_else(|| bad("No file name"))?;
        let name = name.to_string_lossy();
        let body = fs::read(file)?;
        data.write_all(&(name.len() as u32).to_le_bytes())?;
        data.write_all(name.as_bytes())?;
        data.write_all(&(body.len() as u64).to_le_bytes())?;
        data.write_all(&body)?;
    }
    let data = data.finish()?;
    let mut out = fs::read(env::current_exe()?)?;
    out.extend_from_slice(&data);
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    out.extend_from_slice(MAGIC);
    fs::write(output, out)
}

fn number<const N: usize>(data: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    data.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn unpack(archive: &Path, folder: &Path) -> io::Result<()> {
    let mut file = fs::File::open(archive)?;
    let end = file.seek(SeekFrom::End(-16))?;
    let length = u64::from_le_bytes(number(&mut file)?);
    if &number::<8>(&mut file)? != MAGIC || length > end {
        return Err(bad("This setup file is incomplete. Download it again."));
    }
    file.seek(SeekFrom::Start(end - length))?;
    let mut data = GzDecoder::new(io::BufReader::new(file.take(length)));
    for _ in 0..u32::from_le_bytes(number(&mut data)?) {
        let mut name = vec![0; u32::from_le_bytes(number(&mut data)?).min(260) as usize];
        data.read_exact(&mut name)?;
        let name = String::from_utf8(name).map_err(|_| bad("Bad file name"))?;
        if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
            return Err(bad("Bad file name"));
        }
        let size = u64::from_le_bytes(number(&mut data)?);
        let mut out = fs::File::create(folder.join(name))?;
        if io::copy(&mut data.by_ref().take(size), &mut out)? != size {
            return Err(bad("This setup file is incomplete. Download it again."));
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "--pack") && args.len() > 2 {
        let files: Vec<PathBuf> = args[2..].iter().map(PathBuf::from).collect();
        if let Err(e) = pack(Path::new(&args[1]), &files) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let folder = env::temp_dir().join(format!("RevinSetup-{}", std::process::id()));
    let result = fs::create_dir(&folder)
        .and_then(|_| unpack(&env::current_exe()?, &folder))
        .and_then(|_| {
            Command::new(folder.join("Revin.exe"))
                .arg("--setup")
                .args(&args)
                .current_dir(env::temp_dir())
                .status()
        });
    let _ = fs::remove_dir_all(&folder);
    if let Err(e) = result {
        message(&format!("Revin could not be set up.\n\n{e}"));
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn message(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Revin Setup"));
    // SAFETY: both strings end in a zero and outlive the call.
    unsafe { MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x10) };
}

#[cfg(not(windows))]
fn message(text: &str) {
    eprintln!("{text}");
}
