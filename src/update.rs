//! Newer versions of agentandem itself: how to find one, install it and go on with it.
use crate::agents;
use crate::board::Res;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The same script a user installs with, so there is one way to install.
pub const INSTALL: &str = if cfg!(windows) { include_str!("../install.ps1") } else { include_str!("../install.sh") };
const RELEASES: &str = "https://github.com/Xterbase/Agentandem/releases";

/// Where the install script puts the program, when this is that program. A copy built from source is not replaced.
pub fn installed() -> Option<PathBuf> {
    let file = if cfg!(windows) {
        PathBuf::from(env::var_os("LOCALAPPDATA")?).join(r"agentandem\agentandem.exe")
    } else {
        env::home_dir()?.join(".local/bin/agentandem")
    };
    (env::current_exe().ok()?.canonicalize().ok()? == file.canonicalize().ok()?).then_some(file)
}

/// The latest release when it is newer than this program; none also when there is no network or no release.
pub fn look() -> Option<String> {
    let releases = env::var("AGENTANDEM_RELEASES").unwrap_or(RELEASES.into());
    let mut command = Command::new("curl"); // part of macOS and of Windows since 2018
    command.args(["-fsSIL", "--max-time", "15"]).arg(format!("{releases}/latest"));
    let done = agents::run(command, String::new(), Duration::from_secs(20), &AtomicBool::new(false)).ok()?;
    latest(&done.out).filter(|found| newer(found, VERSION))
}

/// GitHub answers with the address of the latest release, which ends in its tag.
pub fn latest(headers: &str) -> Option<String> {
    let places = headers.lines().filter_map(|line| line.split_once(':'));
    let places = places.filter(|(name, _)| name.eq_ignore_ascii_case("location"));
    let tag = places.filter_map(|(_, place)| place.trim().rsplit_once("/releases/tag/v")).next_back()?.1;
    numbers(tag).map(|_| tag.into())
}

pub fn newer(found: &str, than: &str) -> bool {
    numbers(found) > numbers(than)
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    let parts: Vec<u32> = version.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    (parts.len() == 3).then_some(parts)
}

/// Go on as the program that was just installed, in the same terminal. Returns only when that fails.
pub fn restart(program: &Path) -> Res<()> {
    let mut command = Command::new(program);
    command.args(["show", "--again"]);
    #[cfg(unix)]
    return Err(std::os::unix::process::CommandExt::exec(&mut command).into());
    // Windows cannot replace a running program, so this one waits: the terminal belongs to it
    #[cfg(not(unix))]
    std::process::exit(command.status()?.code().unwrap_or(1));
}
