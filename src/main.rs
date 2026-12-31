//! agentandem: a local web board where several coding agents work together as peers.
mod agents;
mod board;
mod language;
mod server;
#[cfg(test)]
mod tests;
mod update;

use board::{Board, Res};
use language::say;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use std::{env, process, thread};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let done = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["show"] => show(true, None),
        ["show", "--no-open"] => show(false, None),
        ["show", "--again"] => show(true, again()), // after an update
        ["--version" | "-V"] => {
            println!("agentandem {}", update::VERSION);
            Ok(())
        }
        _ => Err("사용법: agentandem show [--no-open]".into()),
    };
    if let Err(error) = done {
        eprintln!("{}", say(&error.to_string(), &[]));
        process::exit(1);
    }
}

/// The port and token before an update, so that the page that is open goes on working.
fn again() -> Option<(u16, String)> {
    let address = fs::read_to_string(places().ok()?.0.join("address")).ok()?;
    let (port, token) = address.strip_prefix("http://127.0.0.1:")?.split_once("/#")?;
    Some((port.parse().ok()?, token.into()))
}

/// The folder for the records, and the one of the old name to take them over from.
fn places() -> Res<(PathBuf, Option<PathBuf>)> {
    Ok(match env::var_os("AGENTANDEM_HOME") {
        Some(home) => (home.into(), None),
        None => {
            let user = env::home_dir().ok_or("홈 폴더를 찾을 수 없습니다.")?;
            (user.join(".agentandem"), Some(user.join(".shareboard")))
        }
    })
}

fn show(open: bool, before: Option<(u16, String)>) -> Res<()> {
    let (home, old) = places()?;
    fs::create_dir_all(&home)?;
    #[cfg(unix)]
    fs::set_permissions(&home, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    // The page opens on the folder it was started from, when that is a project folder.
    let start = env::current_dir().ok().and_then(|folder| board::usable_folder(folder.to_str()?).ok());
    let start = start.map(|folder| format!("/{}", encode(&folder))).unwrap_or_default();

    // One server for all folders, so two boards never edit the same files at once. The address is in its own file,
    // because Windows does not let others read a locked one.
    let address = home.join("address");
    let Some(lock) = board::lock(&home)? else {
        let url = fs::read_to_string(address)? + &start;
        println!("{}", say("이미 열려 있습니다: {}", &[&url]));
        if open {
            browse(&url);
        }
        return Ok(());
    };

    if let Some(old) = old {
        board::adopt(&old, &home)?;
    }
    let board = Arc::new(Board::new(&home, agents::search_path())?);
    let checker = board.clone();
    thread::spawn(move || checker.check_all()); // takes seconds, so the page opens without waiting for it
    let looker = board.clone();
    thread::spawn(move || {
        loop {
            looker.look_for_update();
            thread::sleep(Duration::from_secs(6 * 60 * 60));
        }
    });
    let closing = board.clone();
    ctrlc::set_handler(move || {
        if closing.updated() {
            return; // Windows: the new program got the Ctrl-C too, and this one ends after it
        }
        closing.close();
        process::exit(0);
    })?;
    let kept = before.and_then(|(port, token)| Some((bind(port)?, token)));
    let open = open && kept.is_none(); // the page is still there
    let (http, token) = match kept {
        Some(kept) => kept,
        None => (bind(0).ok_or("웹 화면을 열 포트가 없습니다.")?, board::random_hex(32)),
    };
    let port = http.server_addr().to_ip().ok_or("no port")?.port();
    let url = format!("http://127.0.0.1:{port}/#{token}"); // after '#', the token never leaves the browser in a URL
    fs::write(address, &url)?;
    println!("agentandem: {url}{start}\n{}", say("끝내려면 Ctrl-C를 누르세요.", &[]));
    if open {
        browse(&(url + &start));
    }
    server::serve(&http, &board, &token);
    if !board.updated() {
        return Ok(());
    }
    drop((http, lock)); // the new program takes both over
    println!("{}", say("새 버전으로 다시 켭니다.", &[]));
    update::restart(board.installed.as_deref().ok_or("설치한 프로그램이 사라졌습니다.")?)
}

fn bind(port: u16) -> Option<tiny_http::Server> {
    // after an update, the port may take a moment to be free
    (0..20).find_map(|time| {
        thread::sleep(Duration::from_millis(if time == 0 { 0 } else { 150 }));
        tiny_http::Server::http(("127.0.0.1", port)).ok()
    })
}

fn browse(url: &str) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    if !command.arg(url).status().is_ok_and(|status| status.success()) {
        println!("{}", say("브라우저를 열지 못했습니다. 위 주소를 직접 열어 주세요.", &[]));
    }
}

fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |made, byte| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => made + &char::from(byte).to_string(),
        _ => made + &format!("%{byte:02X}"),
    })
}
