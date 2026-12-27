//! Getting Prism Reliability from Prism Hub, when it isn't on this computer.
//!
//! The button opens Prism Hub, which lists and installs every Prism app, or, without the hub, the hub's download page in the
//! person's own browser. Starting Prism Reliability with the coding is in `reliability_app.rs`.
//! Nothing is sent, and this program itself makes no connection.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where Prism Hub is downloaded.
const HUB_PAGE: &str = "https://github.com/jasonswrench-beep/prism-hub/releases/latest";

/// The hub's name, which is also the folder its installer makes and the name Windows lists it by.
const HUB: &str = "Prism Hub";
const PROGRAM: &str = if cfg!(windows) { "prism-hub.exe" } else { "prism-hub" };

/// The folders the hub can be in: the one Windows lists it in, then the one its installer offers.
fn folders() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        let inside = format!("Applications/{HUB}.app/Contents/MacOS");
        let own = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(&inside));
        return std::iter::once(Path::new("/").join(&inside)).chain(own).collect();
    }
    let usual = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()).map(|p| p.join(HUB));
    listed_folder(HUB).into_iter().chain(usual).collect()
}

fn find_in(folders: &[PathBuf]) -> Option<PathBuf> {
    folders.iter().map(|f| f.join(PROGRAM)).find(|p| p.is_file())
}

/// The folder in Windows' own list of this person's installed apps, for an app installed somewhere else than usual.
#[cfg(windows)]
fn listed_folder(name: &str) -> Option<PathBuf> {
    let key = windows_registry::CURRENT_USER.open(format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}")).ok()?;
    local_folder(&key.get_string("InstallLocation").ok()?)
}

#[cfg(not(windows))]
fn listed_folder(_name: &str) -> Option<PathBuf> {
    None
}

/// A folder as Windows lists it, sometimes in quotes. Only one on a drive with a letter is used, never a network or device path.
#[cfg_attr(not(windows), allow(dead_code))]
fn local_folder(text: &str) -> Option<PathBuf> {
    let path = text.trim().trim_matches('"');
    let b = path.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')).then(|| PathBuf::from(path))
}

/// Opens Prism Hub ("hub"), or its download page ("page") when the hub isn't on this computer or doesn't start.
pub fn open() -> Result<&'static str, String> {
    if find_in(&folders()).is_some_and(|hub| start(&hub).is_ok()) {
        return Ok("hub");
    }
    if open_page(HUB_PAGE) {
        return Ok("page");
    }
    Err(format!("the browser could not be opened; Prism Hub, which installs Prism Reliability, is at {HUB_PAGE}"))
}

fn start(program: &Path) -> std::io::Result<()> {
    let mut child = Command::new(program).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Opens a page in the person's own browser. Only the fixed address above is ever given to it.
#[cfg(windows)]
fn open_page(address: &'static str) -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(window: *mut std::ffi::c_void, verb: *const u16, file: *const u16, parameters: *const u16, folder: *const u16, show: i32) -> isize;
    }
    const SW_SHOWNORMAL: i32 = 1;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, file) = (wide("open"), wide(address));
    // SAFETY: both texts end in a zero and outlive the call; every other pointer may be null. More than 32 means it worked.
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) > 32 }
}

#[cfg(not(windows))]
fn open_page(address: &'static str) -> bool {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    Command::new(opener).arg(address).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_in_the_first_folder_that_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let (listed, usual) = (dir.path().join("listed"), dir.path().join("usual"));
        let folders = [listed.clone(), usual.clone()];
        assert_eq!(find_in(&folders), None, "neither folder is there");
        for f in &folders {
            std::fs::create_dir_all(f).unwrap();
        }
        std::fs::create_dir(listed.join(PROGRAM)).unwrap();
        std::fs::write(usual.join(PROGRAM), "x").unwrap();
        assert_eq!(find_in(&folders), Some(usual.join(PROGRAM)), "a folder of that name is not the program");
        std::fs::remove_dir(listed.join(PROGRAM)).unwrap();
        std::fs::write(listed.join(PROGRAM), "x").unwrap();
        assert_eq!(find_in(&folders), Some(listed.join(PROGRAM)), "the folder Windows lists comes first");
    }

    #[test]
    fn only_a_folder_on_a_drive_with_a_letter_is_taken_from_windows_list() {
        assert_eq!(local_folder(r#""D:\Apps\Prism Hub""#), Some(PathBuf::from(r"D:\Apps\Prism Hub")));
        assert_eq!(local_folder(r"C:\Prism Hub"), Some(PathBuf::from(r"C:\Prism Hub")));
        for bad in ["", "\"\"", r"\\example.invalid\share\Prism Hub", r"\\?\C:\Prism Hub", "Prism Hub", r"C:\"] {
            assert_eq!(local_folder(bad), None, "{bad}");
        }
    }
}
