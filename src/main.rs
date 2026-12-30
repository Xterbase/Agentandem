//! agentandem: a local web board where several coding agents work together as peers.
mod agents;
mod board;
mod server;
#[cfg(test)]
mod tests;

use board::{Board, Res};
use std::fs::{self, File, TryLockError};
use std::process::Command;
use std::sync::Arc;
use std::{env, process, thread};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let done = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["show"] => show(true),
        ["show", "--no-open"] => show(false),
        ["--version" | "-V"] => {
            println!("agentandem {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => Err("사용법: agentandem show [--no-open]".into()),
    };
    if let Err(error) = done {
        eprintln!("{error}");
        process::exit(1);
    }
}

fn show(open: bool) -> Res<()> {
    let (home, old) = match env::var_os("AGENTANDEM_HOME") {
        Some(home) => (home.into(), None),
        None => {
            let user = env::home_dir().ok_or("홈 폴더를 찾을 수 없습니다.")?;
            (user.join(".agentandem"), Some(user.join(".shareboard")))
        }
    };
    fs::create_dir_all(&home)?;
    #[cfg(unix)]
    fs::set_permissions(&home, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    // The page opens on the folder it was started from, when that is a project folder.
    let start = env::current_dir().ok().and_then(|folder| board::usable_folder(folder.to_str()?).ok());
    let start = start.map(|folder| format!("/{}", encode(&folder))).unwrap_or_default();

    // One server for all folders, so two boards never edit the same files at once. The address is in its own file,
    // because Windows does not let others read a locked one.
    let lock = File::options().create(true).append(true).open(home.join("board.lock"))?;
    let address = home.join("address");
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            let url = fs::read_to_string(address)? + &start;
            println!("이미 열려 있습니다: {url}");
            if open {
                browse(&url);
            }
            return Ok(());
        }
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }

    if let Some(old) = old {
        board::adopt(&old, &home)?;
    }
    let board = Arc::new(Board::new(&home, agents::search_path())?);
    let checker = board.clone();
    thread::spawn(move || checker.check_all()); // takes seconds, so the page opens without waiting for it
    let closing = board.clone();
    ctrlc::set_handler(move || {
        closing.close();
        process::exit(0);
    })?;
    let token = board::random_hex(32);
    let http = tiny_http::Server::http("127.0.0.1:0").map_err(|error| error.to_string())?;
    let port = http.server_addr().to_ip().ok_or("no port")?.port();
    let url = format!("http://127.0.0.1:{port}/#{token}"); // after '#', the token never leaves the browser in a URL
    fs::write(address, &url)?;
    println!("agentandem: {url}{start}\n끝내려면 Ctrl-C를 누르세요.");
    if open {
        browse(&(url + &start));
    }
    server::serve(&http, &board, &token);
    Ok(())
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
        println!("브라우저를 열지 못했습니다. 위 주소를 직접 열어 주세요.");
    }
}

fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |made, byte| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => made + &char::from(byte).to_string(),
        _ => made + &format!("%{byte:02X}"),
    })
}
