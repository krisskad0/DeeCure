// SPDX-License-Identifier: Apache-2.0
//! After an update the open window still runs the old program from memory. Linux then marks
//! `/proc/self/exe` as "(deleted)". The page asks `app_replaced`, and when it is true (and no
//! fix is running) it calls `restart_app`, which opens the new program and closes this one.
//! Spec: docs/02-architecture/updates.md

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, WebviewWindow};

use crate::tray;

/// The new program file, when `link` (what `/proc/self/exe` reads) says ours was replaced.
fn new_program(link: &Path) -> Option<PathBuf> {
    let path = PathBuf::from(link.to_str()?.strip_suffix(" (deleted)")?);
    path.is_file().then_some(path)
}

/// The new program file after an update replaced ours, if one did.
fn replaced() -> Option<PathBuf> {
    // `cargo build` replaces the program too, and `tauri dev` restarts by itself.
    if cfg!(debug_assertions) {
        return None;
    }
    new_program(&std::fs::read_link("/proc/self/exe").ok()?)
}

/// The arguments for the new copy: the same, and `--hidden` only when this window is hidden.
fn args_for(old: impl Iterator<Item = OsString>, hidden: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = old.filter(|a| a != "--hidden").collect();
    if hidden {
        args.push("--hidden".into());
    }
    args
}

/// True when an update replaced this program, so a restart opens the new version.
#[tauri::command]
pub fn app_replaced() -> bool {
    replaced().is_some()
}

/// Opens the new version (on the same page: the window saves it first) and closes this one.
#[tauri::command]
pub fn restart_app(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    let program = replaced().ok_or("DeeCure was not updated")?;
    let hidden = !window.is_visible().unwrap_or(true);
    // The new copy must not find this one and only ask it to show its window.
    tray::instance::release();
    match std::process::Command::new(&program)
        .args(args_for(std::env::args_os().skip(1), hidden))
        .spawn()
    {
        Ok(_) => {
            app.exit(0);
            Ok(())
        }
        Err(e) => {
            tray::instance::listen(app);
            Err(format!("could not open {}: {e}", program.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_replaced_program_that_is_there_counts() {
        let dir = std::env::temp_dir().join(format!("deecure-relaunch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("deecure-desktop");
        std::fs::write(&program, b"new").unwrap();
        let deleted = PathBuf::from(format!("{} (deleted)", program.display()));
        assert_eq!(new_program(&deleted), Some(program.clone()));
        // Not replaced: the same file still runs.
        assert_eq!(new_program(&program), None);
        // Removed, not replaced: nothing to open.
        std::fs::remove_file(&program).unwrap();
        assert_eq!(new_program(&deleted), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keeps_arguments_and_hides_only_a_hidden_window() {
        let old = || ["--hidden", "--other"].map(OsString::from).into_iter();
        assert_eq!(args_for(old(), false), vec![OsString::from("--other")]);
        assert_eq!(
            args_for(old(), true),
            vec![OsString::from("--other"), OsString::from("--hidden")]
        );
    }
}
