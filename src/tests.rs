//! Runs the board with stand-in agent programs (examples/fake.rs), so no real agent or account is used.
use crate::agents::{self, Output};
use crate::board::{Board, MAX_ASKS, adopt, lock, parse_ask, random_hex, usable_folder};
use crate::language;
use crate::server;
use crate::update;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

struct Fixture {
    folder: PathBuf,
    board: Arc<Board>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.board.close();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Fixture {
    fn new() -> Fixture {
        let folder = env::temp_dir().join(format!("agentandem-{}", random_hex(8)));
        for name in ["a", "b", "bin"] {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
        let fake = format!("examples/fake{}", env::consts::EXE_SUFFIX);
        let exe = env::current_exe().unwrap();
        let fake = exe.ancestors().map(|above| above.join(&fake)).find(|file| file.is_file()).expect("cargo built it");
        for name in ["claude", "codex", "agy", "grok"] {
            let file = |name: &str| format!("{name}{}", env::consts::EXE_SUFFIX);
            fs::copy(&fake, folder.join("bin").join(file(name))).unwrap();
        }
        let board = Arc::new(Board::new(&folder, folder.join("bin").into()).unwrap());
        let fixture = Fixture { folder, board };
        fixture.team(None, "a", &["claude", "gpt", "gemini", "grok"], "claude");
        fixture
    }

    fn path(&self, name: &str) -> String {
        usable_folder(self.folder.join(name).to_str().unwrap()).unwrap()
    }

    fn restart(&mut self) {
        self.board = Arc::new(Board::new(&self.folder, self.folder.join("bin").into()).unwrap());
    }

    fn team(&self, session: Option<i64>, folder: &str, names: &[&str], main: &str) {
        let team: Value =
            names.iter().map(|name| (name.to_string(), json!({}))).collect::<serde_json::Map<_, _>>().into();
        self.board.set_team(session, &self.path(folder), &team, main).unwrap();
    }

    fn answers(&self, agent: &str, answers: &[&str]) {
        fs::write(self.folder.join(format!("bin/{agent}.json")), json!(answers).to_string()).unwrap();
    }

    fn run(&self, session: Option<i64>, folder: &str, text: &str) -> i64 {
        let session = self.board.send(session, &self.path(folder), text).unwrap();
        self.wait();
        session
    }

    fn wait(&self) {
        let start = Instant::now();
        while self.board.running() {
            assert!(start.elapsed() < Duration::from_secs(30), "still running");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn messages(&self, session: i64) -> Vec<Value> {
        self.board.state(session, 0).unwrap()["messages"].as_array().unwrap().clone()
    }

    fn flow(&self, session: i64) -> Vec<String> {
        let text = |message: &Value, name: &str| message[name].as_str().unwrap().to_string();
        let line = |m: &Value| format!("{} > {} {}", text(m, "sender"), text(m, "recipient"), text(m, "kind"));
        self.messages(session).iter().map(line).collect()
    }

    fn calls(&self) -> Vec<Value> {
        let log = fs::read_to_string(self.folder.join("bin/calls.jsonl")).unwrap();
        log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }
}

fn has(call: &Value, text: &str) -> bool {
    call["prompt"].as_str().unwrap().contains(text)
}

#[test]
fn a_colleague_can_ask_back() {
    let f = Fixture::new();
    f.answers("claude", &["Looking.\nTO grok: check line 42", "line 42 of a.py", "done"]);
    f.answers("grok", &["**TO claude:** which file?", "it is wrong"]);
    let session = f.run(None, "a", "fix it");
    let want = [
        "user > claude instruction",
        "claude > grok ask",
        "grok > claude ask",
        "claude > grok reply",
        "grok > claude reply",
        "claude > user reply",
    ];
    assert_eq!(f.flow(session), want);
    assert_eq!(f.messages(session)[1]["body"], "Looking.\ncheck line 42");
}

#[test]
fn asking_has_a_limit() {
    let f = Fixture::new();
    f.answers("claude", &["TO grok: again"; 20]);
    f.answers("grok", &["ok"; 20]);
    let flow = f.flow(f.run(None, "a", "loop"));
    assert_eq!(flow.iter().filter(|line| line.ends_with("ask")).count(), MAX_ASKS);
    assert_eq!(flow.last().unwrap(), "claude > user reply");
    assert!(has(f.calls().last().unwrap(), "cannot ask a colleague"));
}

#[test]
fn a_session_continues_after_a_restart_with_another_main() {
    let mut f = Fixture::new();
    f.answers("claude", &["first answer", "third answer"]);
    f.answers("grok", &["second answer"]);
    let session = f.run(None, "a", "one");
    f.restart();
    f.team(Some(session), "a", &["claude", "grok"], "grok");
    f.run(Some(session), "a", "two");
    f.team(Some(session), "a", &["claude", "grok"], "claude");
    f.run(Some(session), "a", "three");
    let calls = f.calls();
    assert!(calls[0]["resume"].is_null() && calls[1]["resume"].is_null());
    assert_eq!(calls[2]["resume"], calls[0]["id"]);
    assert!(has(&calls[1], "[claude -> user] first answer")); // a newcomer catches up
    assert!(has(&calls[2], "[grok -> user] second answer"));
    assert!(!has(&calls[2], "first answer")); // its own words are not repeated
}

#[test]
fn a_lost_agent_session_starts_over() {
    let f = Fixture::new();
    f.answers("claude", &["one", "GONE", "two"]);
    let session = f.run(None, "a", "a");
    f.run(Some(session), "a", "b");
    assert_eq!(f.messages(session).last().unwrap()["body"], "two");
    let calls = f.calls();
    assert!(calls[1]["resume"].is_string() && calls[2]["resume"].is_null());
    assert!(has(&calls[2], "[claude -> user] one"));
}

#[test]
fn stop_ends_the_agent_and_its_children() {
    let f = Fixture::new();
    f.answers("claude", &["HANG"]);
    let session = f.board.send(None, &f.path("a"), "wait").unwrap();
    fs::create_dir(f.folder.join("a/inside")).unwrap();
    for busy in ["a", "a/inside", "."] {
        let error = f.board.send(None, &f.path(busy), "second").unwrap_err().to_string();
        assert!(error.contains("진행 중"), "{error}");
    }
    let start = Instant::now();
    let child = loop {
        match fs::read_to_string(f.folder.join("bin/child")) {
            Ok(pid) if !pid.is_empty() => break pid,
            _ => assert!(start.elapsed() < Duration::from_secs(20), "never started"),
        }
        thread::sleep(Duration::from_millis(20));
    };
    assert!(alive(&child));
    f.board.stop(Some(session));
    f.wait();
    assert_eq!(f.flow(session).last().unwrap(), "agentandem > user notice");
    let start = Instant::now();
    while alive(&child) {
        assert!(start.elapsed() < Duration::from_secs(5), "the child survived");
        thread::sleep(Duration::from_millis(50));
    }
}

fn alive(pid: &str) -> bool {
    let mut command = if cfg!(windows) { Command::new("tasklist") } else { Command::new("ps") };
    let filter = format!("PID eq {pid}");
    let args = if cfg!(windows) { vec!["/NH", "/FI", &filter] } else { vec!["-o", "pid=", "-p", pid] };
    String::from_utf8_lossy(&command.args(args).output().unwrap().stdout).split_whitespace().any(|word| word == pid)
}

#[test]
fn a_crash_leaves_a_notice() {
    let mut f = Fixture::new();
    f.answers("claude", &["x"]);
    let session = f.run(None, "a", "a");
    let db = rusqlite::Connection::open(f.folder.join("agentandem.db")).unwrap();
    db.execute("UPDATE messages SET recipient = 'claude'", []).unwrap();
    f.restart();
    assert_eq!(f.flow(session).last().unwrap(), "agentandem > user notice");
}

#[test]
fn each_session_keeps_its_folder_and_team() {
    let f = Fixture::new();
    f.answers("claude", &["from a", "again"]);
    f.answers("codex", &["from b"]);
    let first = f.run(None, "a", "in a");
    f.board.open_folder(&f.path("b")).unwrap();
    let state = f.board.state(0, 0).unwrap();
    assert_eq!((&state["folders"][0]["path"], &state["folders"][0]["main"]), (&json!(f.path("b")), &json!("claude")));
    f.team(None, "b", &["gpt"], "gpt");
    f.run(None, "b", "in b");
    f.run(Some(first), "a", "in a again");
    let calls = f.calls();
    let seen = calls.iter().map(|c| (c["agent"].as_str().unwrap(), usable_folder(c["cwd"].as_str().unwrap()).unwrap()));
    let want = [("claude", f.path("a")), ("codex", f.path("b")), ("claude", f.path("a"))];
    assert_eq!(seen.collect::<Vec<_>>(), want);
}

#[test]
fn agents_that_name_their_own_session_are_resumed() {
    let f = Fixture::new();
    f.answers("codex", &["one\nTO gemini: help", "two", "three"]);
    f.answers("agy", &["helped", "again"]);
    f.team(None, "a", &["gpt", "gemini"], "gpt");
    let session = f.run(None, "a", "x");
    f.team(Some(session), "a", &["gpt", "gemini"], "gemini");
    f.run(Some(session), "a", "y");
    f.team(Some(session), "a", &["gpt", "gemini"], "gpt");
    f.run(Some(session), "a", "z");
    let resumed: Vec<_> = f.calls().iter().map(|call| call["resume"].as_str().unwrap_or("-").to_string()).collect();
    assert_eq!(resumed, ["-", "-", "thread-1", "talk-1", "thread-1"]);
    assert!(has(&f.calls()[1], "help"));
}

#[test]
fn old_qwen_sessions_become_local() {
    let mut f = Fixture::new();
    f.answers("claude", &["x"]);
    let session = f.run(None, "a", "a");
    let db = rusqlite::Connection::open(f.folder.join("agentandem.db")).unwrap();
    let old = r#"{"claude":{},"qwen":{"model":"qwen4:35b-a3b"}}"#;
    db.execute("UPDATE sessions SET agents = ?, main = 'qwen'", [old]).unwrap();
    f.restart();
    let state = f.board.state(session, 0).unwrap();
    assert_eq!(state["sessions"][0]["agents"]["local"]["model"], "qwen4:35b-a3b");
    assert_eq!(state["sessions"][0]["main"], "local");
}

#[test]
fn shareboard_sessions_are_kept() {
    let mut f = Fixture::new();
    f.answers("claude", &["one", "two"]);
    let session = f.run(None, "a", "a");
    let old = f.folder.join("old");
    fs::create_dir(&old).unwrap();
    let from = old.join("shareboard.db");
    let db = rusqlite::Connection::open(f.folder.join("agentandem.db")).unwrap();
    db.execute("INSERT INTO messages VALUES (99, ?, 'shareboard', 'user', 'notice', 'x', 0, NULL, NULL, 0)", [session])
        .unwrap();
    db.execute("VACUUM INTO ?", [from.to_str().unwrap()]).unwrap();
    drop(db);

    let home = f.folder.join("home");
    fs::create_dir(&home).unwrap();
    let open = lock(&old).unwrap().expect("nothing else has it open");
    assert!(lock(&old).unwrap().is_none());
    assert!(adopt(&old, &home).unwrap_err().to_string().contains("shareboard"));
    drop(open);
    fs::write(home.join("agentandem.db.new"), "cut off").unwrap();
    adopt(&old, &home).unwrap();
    f.board = Arc::new(Board::new(&home, f.folder.join("bin").into()).unwrap());
    assert_eq!(f.flow(session).last().unwrap(), "agentandem > user notice");
    f.run(Some(session), "a", "b");
    assert!(!f.calls()[1]["resume"].is_null());

    adopt(&old, &home).unwrap(); // the second start must not bring the old records back
    assert_eq!(f.messages(session).len(), 5);
    assert!(from.is_file());
}

#[test]
fn model_and_effort_reach_the_agent() {
    let f = Fixture::new();
    f.answers("claude", &["ok"]);
    f.board.set_team(None, &f.path("a"), &json!({"claude": {"model": "opus", "effort": "high"}}), "claude").unwrap();
    f.run(None, "a", "x");
    assert_eq!((&f.calls()[0]["model"], &f.calls()[0]["effort"]), (&json!("opus"), &json!("high")));
    for bad in [json!({"model": "--yolo"}), json!({"model": "a b"}), json!({"effort": "extreme"})] {
        assert!(f.board.set_team(None, &f.path("a"), &json!({"claude": bad}), "claude").is_err());
    }
}

#[test]
fn ask_lines() {
    for (text, want) in [
        ("TO grok: `a.py` ok?", Some("`a.py` ok?")),
        ("**TO grok:** look", Some("look")),
        ("**TO grok**: look", Some("look")),
        ("한글 먼저\n`TO Grok:`\nlook", Some("한글 먼저\n\nlook")),
        ("TO nobody: look", None),
        ("I sent it TO grok: yes", None),
        ("TO grok", None),
    ] {
        assert_eq!(parse_ask(text, &["grok"]).map(|ask| ask.1).as_deref(), want, "{text}");
    }
}

#[test]
fn output_is_read() {
    let read = |out: &str, err: &str| agents::read_answer(&Output { out: out.into(), err: err.into(), success: true });
    assert_eq!(read(r#"{"type":"error","message":"Not signed in"}"#, "").err().unwrap().0, "Not signed in");
    assert_eq!(read("", "boom\n").err().unwrap().0, "boom");
    let failed = "{\"type\":\"thread.started\",\"thread_id\":\"t\"}\n{\"type\":\"turn.failed\",\"error\":{\"message\":\"limit\"}}";
    assert_eq!(read(failed, "").err().unwrap().0, "limit");
    assert_eq!(read(r#"{"status":"ERROR","response":"","error":"no quota"}"#, "").err().unwrap().0, "no quota");
    assert_eq!(agents::agy_models("gemini-4-argon-high  Gemini Argon (High)\n"), ["gemini-4-argon-high"]);
    let answer = read(r#"{"result":"hi","session_id":"s","permission_denials":[{}]}"#, "").ok().unwrap();
    assert_eq!((answer.text.as_str(), answer.session.as_deref(), answer.refused), ("hi", Some("s"), 1));
    assert_eq!(
        agents::grok_models("Available models:\n  * grok-4.7 (default)\n  - grok-4.6\n"),
        ["grok-4.7", "grok-4.6"]
    );
}

#[test]
fn unusable_folders_are_refused() {
    let home = env::home_dir().unwrap();
    for path in [home.to_str().unwrap(), home.ancestors().last().unwrap().to_str().unwrap(), "relative", ""] {
        assert!(usable_folder(path).is_err(), "{path}");
    }
}

#[test]
fn only_the_page_may_use_the_api() {
    let f = Fixture::new();
    let http = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let host = http.server_addr().to_string();
    let board = f.board.clone();
    thread::spawn(move || server::serve(&http, &board, "secret"));
    let status = |given: &str, name: &str| {
        let mut stream = TcpStream::connect(&host).unwrap();
        let path = "/api/state?session=0&after=0";
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {name}\r\nX-Agentandem-Token: {given}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer[9..12].to_string()
    };
    assert_eq!(status("secret", &host), "200");
    assert_eq!(status("", &host), "403");
    assert_eq!(status("wrong!", &host), "403");
    assert_eq!(status("secret", "evil.example"), "403");
}

#[test]
fn a_missing_agent_is_installed_and_signed_in() {
    let f = Fixture::new();
    let claude = &agents::AGENTS[0];
    let program = f.folder.join("bin").join(format!("claude{}", env::consts::EXE_SUFFIX));
    let package = f.folder.join("package");
    fs::rename(&program, &package).unwrap();
    f.board.check_all();
    assert_eq!(f.board.state(0, 0).unwrap()["agents"][0]["status"], "missing");
    let error = f.board.set_up(claude, "echo boom", &AtomicBool::new(false)).unwrap_err().to_string();
    assert!(error.contains("boom"), "{error}");
    f.answers("claude", &["GONE", "signed in"]); // to `auth status`, then to `auth login`
    let install = format!("cp '{}' '{}'", package.display(), program.display());
    f.board.set_up(claude, &install, &AtomicBool::new(false)).unwrap();
    assert_eq!(f.board.state(0, 0).unwrap()["agents"][0]["status"], "signing_in");
    assert_eq!(f.calls().len(), 2);
    assert!(f.board.connect("other").is_err());
}

#[test]
fn connecting_can_be_cancelled() {
    let f = Fixture::new();
    f.answers("claude", &["GONE", "HANG", "GONE"]);
    f.board.connect("claude").unwrap();
    assert!(f.board.connect("claude").is_err());
    let status = || f.board.state(0, 0).unwrap()["agents"][0]["status"].as_str().unwrap().to_string();
    let until = |want: &str| {
        let start = Instant::now();
        while status() != want {
            assert!(start.elapsed() < Duration::from_secs(20), "{} is not {want}", status());
            thread::sleep(Duration::from_millis(20));
        }
    };
    until("signing_in");
    f.board.cancel("claude");
    until("signed_out");
    assert!(f.board.state(0, 0).unwrap()["agents"][0]["problem"].is_null());
}

#[test]
fn a_newer_version_is_recognized() {
    let headers = "HTTP/2 301\r\nlocation: https://github.com/a/b/releases/latest\r\n\r\nHTTP/2 302\r\n\
        Location: https://github.com/a/b/releases/tag/v0.10.0\r\n\r\nHTTP/2 200\r\n";
    assert_eq!(update::latest(headers).as_deref(), Some("0.10.0"));
    assert_eq!(update::latest("location: https://github.com/a/b/releases\r\n"), None); // nothing released yet
    assert_eq!(update::latest("location: https://github.com/a/b/releases/tag/v1.0.0-beta\r\n"), None);
    assert!(update::newer("0.10.0", "0.9.9") && update::newer("1.0.0", "0.1.0"));
    assert!(!update::newer("0.1.0", "0.1.0") && !update::newer("0.0.9", "0.1.0"));
}

#[test]
fn an_update_waits_for_work_and_blocks_it() {
    let f = Fixture::new();
    let state = || f.board.state(0, 0).unwrap()["update"].clone();
    assert!(f.board.update("exit 0").is_err()); // nothing newer
    f.board.offer("9.9.9");

    f.answers("claude", &["HANG"]);
    let session = f.board.send(None, &f.path("a"), "wait").unwrap();
    assert!(f.board.update("exit 0").unwrap_err().to_string().contains("진행 중"));
    f.board.stop(Some(session));
    f.wait();

    f.board.update("echo boom; exit 1").unwrap();
    assert!(f.board.send(None, &f.path("a"), "x").unwrap_err().to_string().contains("업데이트"));
    assert!(f.board.connect("claude").is_err());
    let start = Instant::now();
    // long, because a busy Windows computer on GitHub once took over 30 seconds to start PowerShell
    while state()["installing"] == true {
        assert!(start.elapsed() < Duration::from_secs(120), "still installing");
        thread::sleep(Duration::from_millis(20));
    }
    assert!(state()["problem"].as_str().unwrap().contains("boom") && !f.board.updated());

    f.board.update("exit 0").unwrap();
    while !f.board.updated() {
        assert!(start.elapsed() < Duration::from_secs(120), "never updated");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Every Korean text in the sources, with `{}` for the values in it.
fn korean_texts() -> BTreeSet<String> {
    let korean = |text: &&str| text.chars().any(|c| ('가'..='힣').contains(&c));
    let mut found = BTreeSet::new();
    for file in ["agents", "board", "main", "server"] {
        let source = fs::read_to_string(format!("src/{file}.rs")).unwrap();
        for text in source.split('"').filter(korean) {
            let mut parts = text.split('{');
            let mut plain = parts.next().unwrap().to_string();
            parts.for_each(|part| plain += &format!("{{}}{}", part.split_once('}').unwrap().1));
            found.insert(plain);
        }
    }
    let page = fs::read_to_string("src/page.html").unwrap();
    let (html, script) = page.split_once("<script").unwrap();
    let code = |line| str::split(line, "//").next().unwrap(); // no Korean text has an address in it
    found.extend(script.lines().map(code).flat_map(|line| line.split('"')).filter(korean).map(String::from));
    let html = html.replace("Language · 언어", "").replace("한국어", ""); // shown in both languages
    found.extend(html.split(['"', '<', '>']).filter(korean).map(String::from));
    found
}

#[test]
fn every_text_has_english() {
    let english: serde_json::Map<String, Value> = serde_json::from_str(language::ENGLISH).unwrap();
    assert_eq!(korean_texts(), english.keys().cloned().collect());
    for (korean, english) in &english {
        let english = english.as_str().unwrap();
        assert_eq!(korean.matches("{}").count(), english.matches("{}").count(), "{korean}");
    }
}
