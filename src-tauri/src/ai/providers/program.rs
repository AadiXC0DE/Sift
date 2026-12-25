//! Finding and starting an AI program the user installed.

use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Find a program. Apps started from a dock or menu do not get the shell's
/// PATH, so the places its installers use are checked too: `in_home` below the
/// user's folder, and `elsewhere`.
pub fn find(name: &str, in_home: &[&str], elsewhere: &[PathBuf]) -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let mut folders: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = home.map(PathBuf::from) {
        folders.extend(in_home.iter().map(|f| home.join(f)));
    }
    if !cfg!(windows) {
        folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    folders.extend_from_slice(elsewhere);
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    folders
        .into_iter()
        .filter(|f| f.is_absolute())
        .map(|f| f.join(&file))
        .find(|p| p.is_file())
}

/// Where npm keeps global packages on Windows. It puts a script on PATH there;
/// the program itself is inside the package.
pub fn npm_package(path: &str) -> Option<PathBuf> {
    let data = std::env::var_os("APPDATA").filter(|_| cfg!(windows))?;
    Some(PathBuf::from(data).join("npm/node_modules").join(path))
}

/// The program in `folder`, without a window, ended when it is dropped.
/// `keys` are variables that would be billed instead of the user's plan.
pub fn command(program: &Path, folder: &Path, keys: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.current_dir(folder).kill_on_drop(true);
    for key in keys {
        command.env_remove(key);
    }
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

/// An empty folder that disappears with the request.
pub struct EmptyFolder(pub PathBuf);

impl EmptyFolder {
    pub fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("sift-ai-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for EmptyFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}
