//! The local web page and its API.
use crate::board::{self, Board, Res};
use crate::language::{self, ENGLISH};
use crate::update;
use serde_json::{Value, json};
use std::io::Read;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

const PAGE: &str = include_str!("page.html");
const MAX_BODY: usize = 200_000;

pub fn serve(http: &Server, board: &Arc<Board>, token: &str) {
    let Some(host) = http.server_addr().to_ip().map(|address| address.to_string()) else { return };
    while !board.updated() {
        let request = match http.recv_timeout(Duration::from_millis(500)) {
            Ok(Some(request)) => request,
            Ok(None) => continue,
            Err(_) => return,
        };
        let (board, token, host) = (board.clone(), token.to_string(), host.clone());
        thread::spawn(move || handle(request, &board, &token, &host));
    }
}

fn handle(mut request: Request, board: &Arc<Board>, token: &str, host: &str) {
    let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
    let (path, query) = (path.to_string(), query.to_string());
    if path == "/" && *request.method() == Method::Get {
        let nonce = board::random_hex(16);
        let policy =
            format!("default-src 'none'; connect-src 'self'; style-src 'nonce-{nonce}'; script-src 'nonce-{nonce}'");
        let page = PAGE.replace("{{nonce}}", &nonce).replace("{{english}}", ENGLISH);
        return reply(request, 200, page, "text/html", &policy);
    }
    let (status, body) = if !allowed(&request, token, host) {
        (403, json!({"error": "허용되지 않은 요청입니다."}))
    } else {
        match answer(&mut request, board, &path, &query) {
            Ok(Some(body)) => (200, body),
            Ok(None) => (404, json!({"error": "없는 주소입니다."})),
            Err(error) => (400, json!({"error": error.to_string()})),
        }
    };
    reply(request, status, body.to_string(), "application/json", "default-src 'none'");
}

/// The Host check stops DNS rebinding; the token header stops other pages and other local users.
fn allowed(request: &Request, token: &str, host: &str) -> bool {
    let header = |name: &'static str| {
        request.headers().iter().find(|header| header.field.equiv(name)).map_or("", |header| header.value.as_str())
    };
    let given = header("X-Agentandem-Token");
    let differs = given.bytes().zip(token.bytes()).fold(0, |sum, (a, b)| sum | (a ^ b)); // takes the same time always
    header("Host") == host && given.len() == token.len() && differs == 0
}

fn answer(request: &mut Request, board: &Arc<Board>, path: &str, query: &str) -> Res<Option<Value>> {
    if *request.method() == Method::Get {
        let numbers = query.strip_prefix("session=").and_then(|rest| rest.split_once("&after="));
        return match (path, numbers) {
            ("/api/state", Some((session, after))) => Ok(Some(board.state(session.parse()?, after.parse()?)?)),
            _ => Ok(None),
        };
    }
    let mut body = vec![];
    request.as_reader().take(MAX_BODY as u64 + 1).read_to_end(&mut body)?;
    if body.len() > MAX_BODY {
        return Err("요청이 너무 큽니다.".into());
    }
    let data: Value = serde_json::from_slice(&body)?;
    let session = match &data["session"] {
        Value::Null => None,
        value => Some(value.as_i64().ok_or("없는 세션입니다.")?),
    };
    let text = |name: &str| data[name].as_str().unwrap_or_default();
    Ok(Some(match path {
        "/api/send" => json!({"session": board.send(session, text("project"), text("text"))?}),
        "/api/team" => {
            board.set_team(session, text("project"), &data["agents"], text("main"))?;
            json!({})
        }
        // without a path, the user picks one
        "/api/folder" => match data["project"].as_str().map(String::from).or_else(|| ask_folder(text("language"))) {
            Some(folder) => json!({"project": board.open_folder(&folder)?}),
            None => json!({"project": null}),
        },
        "/api/stop" => {
            board.stop(session);
            json!({})
        }
        "/api/connect" => {
            board.connect(text("agent"))?;
            json!({})
        }
        "/api/cancel" => {
            board.cancel(text("agent"));
            json!({})
        }
        "/api/check" => {
            board.check_all();
            board.look_for_update();
            json!({})
        }
        "/api/update" => {
            board.update(update::INSTALL)?;
            json!({})
        }
        _ => return Ok(None),
    }))
}

fn reply(request: Request, status: u16, body: String, kind: &str, policy: &str) {
    let mut response = Response::from_string(body).with_status_code(status);
    for (name, value) in [
        ("Content-Type", format!("{kind}; charset=utf-8")),
        ("Cache-Control", "no-store".into()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "no-referrer".into()),
        ("Content-Security-Policy", format!("{policy}; frame-ancestors 'none'")),
    ] {
        response.add_header(Header::from_bytes(name, value).expect("plain header text"));
    }
    let _ = request.respond(response); // the page may be gone
}

/// Let the user pick a folder in the system dialog; None when cancelled.
fn ask_folder(language: &str) -> Option<String> {
    let done = if cfg!(windows) {
        let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; \
            $owner = New-Object Windows.Forms.Form -Property @{TopMost = $true}; \
            $dialog = New-Object Windows.Forms.FolderBrowserDialog; \
            if ($dialog.ShowDialog($owner) -eq 'OK') { [Console]::Write($dialog.SelectedPath) }";
        Command::new("powershell").args(["-NoProfile", "-STA", "-Command", script]).output()
    } else {
        let title = "프로젝트 폴더 선택";
        let title = if language == "en" { language::english(title) } else { title.into() };
        let script = format!(r#"POSIX path of (choose folder with prompt "{title}")"#);
        Command::new("osascript").args(["-e", "activate", "-e", &script]).output()
    };
    let path = String::from_utf8(done.ok()?.stdout).ok()?.trim_end_matches(['\r', '\n']).to_string();
    (!path.is_empty()).then_some(path)
}
