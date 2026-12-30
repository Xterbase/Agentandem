//! The agent programs: how to find, check and start each one.
use serde_json::{Value, json};
use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub struct Agent {
    pub name: &'static str,
    pub program: &'static str,
    /// Levels the program accepts; empty when it has no such option.
    pub efforts: &'static [&'static str],
    pub install: &'static str,
    /// Opens the sign-in page in the browser and ends when done; empty when no account is needed.
    pub login: &'static [&'static str],
}

const CODEX: &str = if cfg!(windows) {
    "$env:CODEX_NON_INTERACTIVE = 1; irm https://chatgpt.com/codex/install.ps1 | iex"
} else {
    "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh"
};

pub const AGENTS: [Agent; 5] = [
    Agent {
        name: "claude",
        program: "claude",
        efforts: &["low", "medium", "high", "xhigh", "max"],
        install: if cfg!(windows) {
            "irm https://claude.ai/install.ps1 | iex"
        } else {
            "curl -fsSL https://claude.ai/install.sh | bash"
        },
        login: &["auth", "login"],
    },
    Agent {
        name: "gpt",
        program: "codex",
        efforts: &["low", "medium", "high", "xhigh", "max"],
        install: CODEX,
        login: &["login"],
    },
    // Antigravity CLI: Gemini CLI stopped serving personal accounts on 2026-06-18
    Agent {
        name: "gemini",
        program: "agy",
        efforts: &[], // part of the model name
        install: if cfg!(windows) {
            "irm https://antigravity.google/cli/install.ps1 | iex"
        } else {
            "curl -fsSL https://antigravity.google/cli/install.sh | bash"
        },
        login: &["login"],
    },
    Agent {
        name: "grok",
        program: "grok",
        efforts: &["low", "medium", "high", "xhigh"],
        install: if cfg!(windows) {
            "irm https://x.ai/cli/install.ps1 | iex"
        } else {
            "curl -fsSL https://x.ai/cli/install.sh | bash"
        },
        login: &["login", "--oauth"],
    },
    // A model alone cannot edit files, so Codex drives the one in Ollama or LM Studio.
    Agent { name: "local", program: "codex", efforts: &["low", "medium", "high"], install: CODEX, login: &[] },
];

/// Not Ollama's own script on macOS: that one may ask for a password in the terminal.
pub const OLLAMA: &str = if cfg!(windows) {
    "irm https://ollama.com/install.ps1 | iex"
} else {
    "zip=$(mktemp -d)/ollama.zip && curl -fsSL https://ollama.com/download/Ollama-darwin.zip -o $zip && ditto -xk $zip /Applications && rm $zip"
};
/// Fetched when there is no local model yet.
pub const FIRST_MODEL: &str = "gpt-oss:20b";

/// Claude and Grok have a write sandbox only on macOS. Elsewhere they get no shell, because a shell command could
/// write anywhere. Codex and Antigravity bring their own sandbox and refuse what it cannot hold.
pub const SANDBOX: bool = cfg!(target_os = "macos");

/// What an agent is told about its tools where there is no sandbox.
pub fn limits(name: &str) -> &'static str {
    match name {
        _ if SANDBOX => "",
        "grok" => " You can only read files here: ask a colleague to edit.",
        "claude" => " You can edit files but have no shell here: tell the user which commands to run.",
        _ => "",
    }
}

/// Runs one of the install commands above.
pub fn shell(script: &str) -> Command {
    let mut command = Command::new(if cfg!(windows) { "powershell" } else { "bash" });
    command.args(if cfg!(windows) { &["-NoProfile", "-Command"][..] } else { &["-c"] }).arg(script);
    // PowerShell 7 leaves its own module folders here, and Windows PowerShell then cannot load Get-FileHash
    #[cfg(windows)]
    command.env_remove("PSModulePath");
    command
}

/// PATH and the folders the installers use: a program installed just now is not on the PATH this process got.
pub fn search_path() -> OsString {
    let home = env::home_dir().unwrap_or_default();
    let path = env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = env::split_paths(&path).collect();
    folders.extend([home.join(".local/bin"), home.join(".grok/bin")]);
    folders.push("/Applications/Ollama.app/Contents/Resources".into());
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        folders.extend(["Programs/OpenAI/Codex/bin", "agy/bin", "Programs/Ollama"].map(|folder| local.join(folder)));
    }
    env::join_paths(folders).unwrap_or(path)
}

/// The full path of a program. Windows does not start `name.cmd` files (npm installs) by bare name.
pub fn find(name: &str, path: &OsStr) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| endings.iter().map(move |ending| folder.join(format!("{name}{ending}"))))
        .find(|file| file.is_file())
}

/// One turn to run.
pub struct Turn<'a> {
    pub prompt: &'a str,
    /// Where to put the prompt for a program that reads it from a file.
    pub file: &'a Path,
    pub session: &'a str,
    pub resume: bool,
    pub model: &'a str,
    pub effort: &'a str,
}

/// The command for one turn and its input: a prompt can be longer than a Windows command line, so it goes through
/// stdin or a file where the program allows that. Every variant must keep writes inside the project folder.
pub fn command(name: &str, program: &Path, turn: &Turn) -> std::io::Result<(Command, String)> {
    let mut command = Command::new(program);
    let mut input = turn.prompt.to_string();
    let mut model = turn.model.to_string();
    let mut session = Some(if turn.resume { "--resume" } else { "--session-id" });
    match name {
        "claude" => {
            command.args(["-p", "--output-format", "json", "--strict-mcp-config", "--permission-mode", "acceptEdits"]);
            if SANDBOX {
                command.args(["--tools", "Bash,Read,Edit,Write,Grep,Glob", "--settings"]).arg(
                    r#"{"sandbox":{"enabled":true,"autoAllowBashIfSandboxed":true,"allowUnsandboxedCommands":false}}"#,
                );
            } else {
                command.args(["--tools", "Read,Edit,Write,Grep,Glob"]);
            }
        }
        "grok" => {
            std::fs::write(turn.file, std::mem::take(&mut input))?;
            command.arg("--prompt-file").arg(turn.file).args(["--output-format", "json", "--no-subagents"]);
            if SANDBOX {
                command.args(["--sandbox", "workspace", "--permission-mode", "acceptEdits", "--allow", "Bash"]);
            } else {
                // Read only: a user's own "always-approve" setting beats every path rule given here (tried on 1.0.106).
                command.args(["--tools", "read_file,list_dir,grep", "--permission-mode", "dontAsk"]);
            }
        }
        "gemini" => {
            // shortcut: fails on Windows when a prompt passes 32,000 characters, use its stream-json input then
            command.arg(format!("-p={}", std::mem::take(&mut input))).args(["--output-format", "json"]);
            command.args(["--mode", "accept-edits", "--sandbox", "--settings"]).arg(
                r#"{"toolPermission":"proceed-in-sandbox","enableTerminalSandbox":true,"allowNonWorkspaceAccess":false}"#,
            );
            session = turn.resume.then_some("--conversation");
        }
        _ => {
            command.args(["exec", "--json", "--skip-git-repo-check", "--sandbox", "workspace-write"]);
            command.args(["--config", r#"approval_policy="never""#]);
            if name == "local" {
                // Codex would download a model it does not find, so name one that is there.
                let found = local_models().into_iter().find(|known| model.is_empty() || known.1 == model);
                let Some((provider, known)) = found else {
                    return Err(std::io::Error::other("켜져 있는 로컬 모델이 없습니다. 톱니바퀴에서 연결해 주세요."));
                };
                command.args(["--oss", "--local-provider", provider]);
                model = known;
            }
            session = turn.resume.then_some("resume");
        }
    }
    if let Some(session) = session {
        command.args([session, turn.session]);
    }
    for (option, value) in [("--model", model.as_str()), ("--effort", turn.effort)] {
        if !value.is_empty() {
            command.args([option, value]);
        }
    }
    Ok((command, input))
}

/// Starts Ollama and leaves it running.
pub fn serve(ollama: &Path) -> std::io::Result<()> {
    let mut command = Command::new(ollama);
    command.arg("serve").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map(drop)
}

pub struct Output {
    pub out: String,
    pub err: String,
    pub success: bool,
}

/// Run a program to its end, or end it and everything it started when `stop` is set or time is up.
pub fn run(mut command: Command, input: String, limit: Duration, stop: &AtomicBool) -> std::io::Result<Output> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes()); // fails when the program ends without reading
    });
    let out = collect(child.stdout.take().expect("piped"));
    let err = collect(child.stderr.take().expect("piped"));
    let start = Instant::now();
    let mut late = false;
    let success = loop {
        if let Some(status) = child.try_wait()? {
            break status.success();
        }
        late = start.elapsed() > limit;
        if late || stop.load(Ordering::SeqCst) {
            end(&mut child);
            break false;
        }
        thread::sleep(Duration::from_millis(50));
    };
    // A background process left behind may hold the pipes open, so do not wait for it for long.
    let patience = Instant::now();
    while Arc::strong_count(&out) + Arc::strong_count(&err) > 2 && patience.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(10));
    }
    let text = |bytes: &Mutex<Vec<u8>>| String::from_utf8_lossy(&bytes.lock().unwrap()).into_owned();
    if late {
        let minutes = limit.as_secs() / 60;
        return Ok(Output {
            out: String::new(), err: format!("{minutes}분 안에 끝나지 않아 중단했습니다."), success
        });
    }
    Ok(Output { out: text(&out), err: text(&err), success })
}

/// Read a pipe in the background; the reader drops its share of the buffer at the end of the pipe.
fn collect(mut pipe: impl Read + Send + 'static) -> Arc<Mutex<Vec<u8>>> {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let share = buffer.clone();
    thread::spawn(move || {
        let mut part = [0; 8192];
        while let Ok(size @ 1..) = pipe.read(&mut part) {
            share.lock().unwrap().extend_from_slice(&part[..size]);
        }
    });
    buffer
}

/// End a program and everything it started; on Unix ask first, so it can clean up.
#[cfg(unix)]
fn end(child: &mut Child) {
    // Agents may run shell commands in their own process group, so list the children before they lose their parent.
    let table = Command::new("ps").args(["-axo", "pid=,ppid="]).output().map(|done| done.stdout).unwrap_or_default();
    let pairs: Vec<(u32, u32)> = String::from_utf8_lossy(&table)
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse);
            Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
        })
        .collect();
    let mut family = vec![child.id()];
    let mut next = 0;
    while next < family.len() {
        let parent = family[next];
        family.extend(pairs.iter().filter(|pair| pair.1 == parent).map(|pair| pair.0));
        next += 1;
    }
    let send = |sign: &str, target: String| {
        let _ = Command::new("kill").args([sign, "--", &target]).stderr(Stdio::null()).status();
    };
    let group = format!("-{}", child.id());
    send("-TERM", group.clone());
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) && matches!(child.try_wait(), Ok(None)) {
        thread::sleep(Duration::from_millis(50));
    }
    send("-KILL", group);
    for pid in &family[1..] {
        send("-KILL", pid.to_string());
    }
    let _ = child.wait();
}

// shortcut: /T misses a process whose parent already ended, use a job object if one ever survives a stop
#[cfg(windows)]
fn end(child: &mut Child) {
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &child.id().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

/// "missing", "offline" (no local model), "signed_out" or "ready", and the models to offer.
pub fn check(name: &str, path: &OsStr) -> (&'static str, Vec<String>) {
    let agent = AGENTS.iter().find(|agent| agent.name == name).expect("a known agent");
    let program = find(agent.program, path);
    if name == "local" {
        let models: Vec<String> = local_models().into_iter().map(|model| model.1).collect();
        return (if program.is_some() && !models.is_empty() { "ready" } else { "offline" }, models);
    }
    let Some(program) = program else { return ("missing", vec![]) };
    let ask = |args: &[&str]| {
        let mut command = Command::new(&program);
        command.args(args);
        let done = run(command, String::new(), Duration::from_secs(20), &AtomicBool::new(false)).ok();
        done.unwrap_or(Output { out: String::new(), err: String::new(), success: false })
    };
    let (ready, models) = match name {
        // aliases for the latest of each; the program has no list to ask for
        "claude" => (ask(&["auth", "status"]).success, ["fable", "opus", "sonnet", "haiku"].map(String::from).to_vec()),
        "gpt" => (ask(&["login", "status"]).success, codex_models(&ask(&["debug", "models"]).out)),
        "gemini" => {
            let ready = ask(&["login", "--status"]).success;
            (ready, if ready { agy_models(&ask(&["models"]).out) } else { vec![] })
        }
        _ => {
            let done = ask(&["models"]);
            (done.success && !done.out.contains("not authenticated"), grok_models(&done.out))
        }
    };
    (if ready { "ready" } else { "signed_out" }, models)
}

/// The models in a running Ollama or LM Studio, each with its provider name for Codex.
pub fn local_models() -> Vec<(&'static str, String)> {
    let ollama = fetch(11434, "/api/tags");
    let studio = fetch(1234, "/v1/models");
    // an agent needs a model that can call tools; older servers do not say
    let able =
        |model: &&Value| model["capabilities"].as_array().is_none_or(|known| known.iter().any(|name| name == "tools"));
    let names = |list: &Value, field: &str| -> Vec<String> {
        let models = list.as_array().into_iter().flatten().filter(able);
        models
            .filter_map(|model| model[field].as_str())
            .filter(|name| !name.contains("embed"))
            .map(String::from)
            .collect()
    };
    let ollama = names(&ollama["models"], "name").into_iter().map(|name| ("ollama", name));
    ollama.chain(names(&studio["data"], "id").into_iter().map(|name| ("lmstudio", name))).collect()
}

/// JSON from a server on this computer; null when it is not running.
pub fn fetch(port: u16, path: &str) -> Value {
    let ask = || -> std::io::Result<Vec<u8>> {
        let mut stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1))?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        write!(stream, "GET {path} HTTP/1.0\r\nHost: localhost:{port}\r\n\r\n")?;
        let mut answer = vec![];
        stream.take(5_000_000).read_to_end(&mut answer)?;
        Ok(answer)
    };
    let answer = ask().unwrap_or_default();
    let body = answer.windows(4).position(|part| part == b"\r\n\r\n").map_or(&[][..], |at| &answer[at + 4..]);
    serde_json::from_slice(body).unwrap_or_default()
}

fn codex_models(out: &str) -> Vec<String> {
    let list: Value = serde_json::from_str(out).unwrap_or_default();
    let shown = list["models"].as_array().into_iter().flatten().filter(|model| model["visibility"] == "list");
    shown.filter_map(|model| model["slug"].as_str()).map(String::from).collect()
}

/// Lines like `gemini-4-argon-high  Gemini Argon (High)`.
pub fn agy_models(out: &str) -> Vec<String> {
    let names = out.lines().filter_map(|line| line.split_whitespace().next());
    names.filter(|name| name.contains('-') && !name.ends_with("...")).map(String::from).collect()
}

pub fn grok_models(out: &str) -> Vec<String> {
    out.lines()
        .filter(|line| line.starts_with(' '))
        .filter_map(|line| line.trim_start().strip_prefix(['*', '-'])?.split_whitespace().next())
        .map(String::from)
        .collect()
}

/// The last characters of a text.
pub fn tail(text: &str, size: usize) -> String {
    let text: Vec<char> = text.trim().chars().collect();
    text[text.len().saturating_sub(size)..].iter().collect()
}

pub struct Answer {
    pub text: String,
    pub session: Option<String>,
    pub refused: usize,
}

/// Codex writes one event per line; this makes them one object like the others give.
fn codex_answer(out: &str) -> Value {
    let mut answer = json!({});
    for event in out.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
        match event["type"].as_str() {
            Some("thread.started") => answer["session_id"] = event["thread_id"].clone(),
            Some("item.completed") if event["item"]["type"] == "agent_message" => {
                answer["result"] = event["item"]["text"].clone();
            }
            Some("turn.failed") => {
                return json!({"type": "error", "message": event["error"]["message"]});
            }
            _ => {}
        }
    }
    if answer["session_id"].is_null() { Value::Null } else { answer }
}

/// Read an agent's JSON output; the error is what to show the user.
pub fn read_answer(output: &Output) -> Result<Answer, (String, usize)> {
    let mut data: Value = serde_json::from_str(output.out.trim()).unwrap_or_default();
    if data.is_null() {
        data = codex_answer(&output.out);
    }
    if let Value::Array(items) = &mut data {
        data = items.iter().rfind(|item| item["type"] == "result").cloned().unwrap_or_default();
    }
    if !data.is_object() {
        let source = if output.err.trim().is_empty() { &output.out } else { &output.err };
        let tail = tail(source, 1500);
        return Err((if tail.is_empty() { "에이전트가 아무 출력 없이 끝났습니다.".into() } else { tail }, 0));
    }
    let refused = data["permission_denials"].as_array().map_or(0, Vec::len);
    let text = [&data["result"], &data["response"], &data["message"], &data["error"]]
        .iter()
        .find_map(|value| value.as_str().map(str::trim).filter(|text| !text.is_empty()))
        .unwrap_or_default()
        .to_string();
    if data["is_error"] == true || data["type"] == "error" || data["status"] == "ERROR" || text.is_empty() {
        return Err((if text.is_empty() { "에이전트가 빈 답을 보냈습니다.".into() } else { text }, refused));
    }
    Ok(Answer {
        text,
        session: data["session_id"].as_str().or(data["conversation_id"].as_str()).map(String::from),
        refused,
    })
}

/// True when the agent no longer has the conversation it was asked to resume.
pub fn session_gone(error: &str) -> bool {
    let error = error.to_lowercase();
    let known = ["no conversation found", "no saved session", "no saved copy of session", "no rollout found"];
    known.iter().any(|text| error.contains(text)) || error.contains("conversation") && error.contains("not found")
}
