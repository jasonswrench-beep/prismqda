//! Opening the coding on the Team page in Prism Reliability, a program of its own, when it is on this computer.
//!
//! The coding is written to that program's standard input, so the participants' words are never left in a file.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PROGRAM: &str = if cfg!(windows) { "prism-reliability-app.exe" } else { "prism-reliability-app" };
/// The folder of Prism Reliability's own data, where it writes down where it is each time it starts.
const DATA_FOLDER: &str = "io.github.jasonswrench-beep.prismreliability";

/// The programs' data folder, and where the installer puts Prism Reliability.
fn places() -> Option<(PathBuf, PathBuf)> {
    if cfg!(target_os = "macos") {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        return Some((home.join("Library/Application Support"), PathBuf::from("/Applications/Prism Reliability.app/Contents/MacOS")));
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty())?);
    let installed = local.join("Prism Reliability");
    Some((local, installed))
}

/// Where Prism Reliability is on this computer, if it is.
pub fn find() -> Option<PathBuf> {
    let (data, installed) = places()?;
    find_in(&data, &installed)
}

/// A path on a drive with a letter (on a Mac, one from the root), never a network or device path.
fn on_this_computer(path: &str) -> bool {
    let b = path.as_bytes();
    if cfg!(windows) {
        b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
    } else {
        path.starts_with('/') && !path.starts_with("//")
    }
}

fn find_in(data: &Path, installed: &Path) -> Option<PathBuf> {
    let noted = std::fs::read_to_string(data.join(DATA_FOLDER).join("program.txt")).ok().map(|p| p.trim().to_string());
    // A place read from a file is only used when it is on a drive of this computer and names that program.
    let noted = noted.filter(|p| on_this_computer(p)).map(PathBuf::from).filter(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(PROGRAM)));
    noted.into_iter().chain([installed.join(PROGRAM)]).find(|p| p.is_file())
}

/// Starts the program and hands it the coding.
pub fn open(program: &Path, data: Vec<u8>) -> std::io::Result<()> {
    let mut child = Command::new(program).arg("--from-stdin").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let mut input = child.stdin.take().expect("its standard input is a pipe");
    // It reads once its window is up, and a long coding does not fit in the pipe until then.
    std::thread::spawn(move || {
        // A window closed before it has read everything needs no answer.
        let _ = input.write_all(&data);
        drop(input);
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_found_where_it_says_it_is_or_where_it_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let (data, installed, elsewhere) = (dir.path().join("data"), dir.path().join("installed"), dir.path().join("elsewhere"));
        for d in [&data.join(DATA_FOLDER), &installed, &elsewhere] {
            std::fs::create_dir_all(d).unwrap();
        }
        let say = |p: &Path| std::fs::write(data.join(DATA_FOLDER).join("program.txt"), p.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(find_in(&data, &installed), None, "not on this computer");
        std::fs::write(installed.join(PROGRAM), "x").unwrap();
        assert_eq!(find_in(&data, &installed), Some(installed.join(PROGRAM)));
        std::fs::write(elsewhere.join(PROGRAM), "x").unwrap();
        say(&elsewhere.join(PROGRAM));
        assert_eq!(find_in(&data, &installed), Some(elsewhere.join(PROGRAM)), "the copy last started");
        // It was removed from there, or the file names another program or another computer: the installed one is used.
        say(&elsewhere.join("gone").join(PROGRAM));
        assert_eq!(find_in(&data, &installed), Some(installed.join(PROGRAM)));
        std::fs::write(elsewhere.join("other.exe"), "x").unwrap();
        say(&elsewhere.join("other.exe"));
        assert_eq!(find_in(&data, &installed), Some(installed.join(PROGRAM)));
        say(Path::new(r"\\example.invalid\s\prism-reliability-app.exe"));
        assert_eq!(find_in(&data, &installed), Some(installed.join(PROGRAM)));
    }
}
