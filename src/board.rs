//! The records of every project folder, and the instructions being worked on.
use crate::agents::{self, AGENTS, Agent};
use crate::update;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;

const USER: &str = "user";
const BOARD: &str = "agentandem";
pub const MAX_ASKS: usize = 8; // agent-to-agent requests per instruction
const TURN: Duration = Duration::from_secs(30 * 60);
const INSTALL: Duration = Duration::from_secs(10 * 60);
const LOGIN: Duration = Duration::from_secs(5 * 60);
const DOWNLOAD: Duration = Duration::from_secs(3 * 60 * 60);
const MAX_TEXT: usize = 20_000;
const CLIP_ONE: usize = 4_000; // catch-up size, in characters
const CLIP_ALL: usize = 16_000;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS projects (path TEXT PRIMARY KEY, agents TEXT NOT NULL, main TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sessions (
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, title TEXT NOT NULL, updated REAL NOT NULL,
  agents TEXT NOT NULL DEFAULT '[]', main TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS agent_sessions (
  session INTEGER NOT NULL, agent TEXT NOT NULL, cli_id TEXT NOT NULL, last_seen INTEGER NOT NULL,
  PRIMARY KEY (session, agent));
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY, session INTEGER NOT NULL, sender TEXT NOT NULL, recipient TEXT NOT NULL,
  kind TEXT NOT NULL, body TEXT NOT NULL, refused INTEGER NOT NULL DEFAULT 0,
  prompt TEXT, raw TEXT, created REAL NOT NULL);
CREATE INDEX IF NOT EXISTS messages_by_session ON messages (session, id);
";

/// Qwen Code was replaced by the local agent, which runs the same models.
const RENAME: &str = "
UPDATE sessions SET agents = replace(agents, '\"qwen\"', '\"local\"'), main = replace(main, 'qwen', 'local');
UPDATE projects SET agents = replace(agents, '\"qwen\"', '\"local\"'), main = replace(main, 'qwen', 'local');
";

/// Held while a board is open on this home folder; none when another one holds it.
pub fn lock(home: &Path) -> Res<Option<File>> {
    // Windows locks only a file that is also open for reading
    let file = File::options().create(true).read(true).append(true).open(home.join("board.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

/// The board was called shareboard. Copy its records, so its sessions go on here and the old ones stay as they were.
pub fn adopt(old: &Path, home: &Path) -> Res<()> {
    let (from, to) = (old.join("shareboard.db"), home.join("agentandem.db"));
    if to.exists() || !from.is_file() {
        return Ok(());
    }
    let _lock = lock(old)?.ok_or("예전 이름의 shareboard가 켜져 있습니다. 먼저 끄고 다시 실행해 주세요.")?;
    // under another name until it is whole, so a copy that was cut off is made again
    let copy = home.join("agentandem.db.new");
    if copy.exists() {
        fs::remove_file(&copy)?;
    }
    let path = copy.to_str().ok_or("폴더 이름을 읽을 수 없습니다.")?;
    Connection::open(from)?.execute("VACUUM INTO ?", [path])?;
    let db = Connection::open(&copy)?;
    db.execute("UPDATE messages SET sender = ? WHERE sender = 'shareboard'", [BOARD])?;
    db.close().map_err(|(_, error)| error)?;
    fs::rename(copy, to)?;
    Ok(())
}

type Team = Map<String, Value>; // agent -> {"model", "effort"}

/// One instruction being worked on.
#[derive(Clone)]
struct Run {
    session: i64,
    project: String,
    team: Team,
    main: String,
    agent: String,
    since: Instant,
    stop: Arc<AtomicBool>,
}

struct State {
    db: Connection,
    runs: HashMap<i64, Run>,
    opened: Vec<String>, // folders picked since the start that have no records yet
    status: HashMap<&'static str, (&'static str, Vec<String>)>, // agent -> what `agents::check` found
    problems: HashMap<&'static str, String>, // agent -> why it could not be connected
    connecting: HashMap<&'static str, Arc<AtomicBool>>, // agent -> set to give up installing or signing in
    update: Update,
}

/// What is known about a newer version of agentandem itself.
#[derive(Default)]
struct Update {
    version: Option<String>,
    installing: bool,
    problem: Option<String>,
}

pub struct Board {
    state: Mutex<State>,
    home: PathBuf,
    path: OsString,                 // where to look for the agent programs
    updated: AtomicBool,            // set when a new version is in place and this program should make way for it
    pub installed: Option<PathBuf>, // this program, looked up at the start: later its file is another one
}

/// A message to store.
struct Post<'a> {
    sender: &'a str,
    recipient: &'a str,
    kind: &'a str,
    body: &'a str,
    refused: usize,
    prompt: Option<&'a str>,
    raw: Option<&'a str>,
}

impl State {
    fn post(&self, session: i64, post: Post) -> Res<i64> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
        self.db.execute("UPDATE sessions SET updated = ? WHERE id = ?", params![now, session])?;
        self.db.execute(
            "INSERT INTO messages (session, sender, recipient, kind, body, refused, prompt, raw, created)
             VALUES (?,?,?,?,?,?,?,?,?)",
            params![
                session,
                post.sender,
                post.recipient,
                post.kind,
                post.body,
                post.refused as i64,
                post.prompt,
                post.raw,
                now
            ],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    /// Tell the user something from the board itself.
    fn tell(&self, session: i64, kind: &str, body: &str) -> Res<i64> {
        let post = Post { sender: BOARD, recipient: USER, kind, body, refused: 0, prompt: None, raw: None };
        self.post(session, post)
    }

    /// The team a new session in this folder starts with: the folder's last one, else the last one used.
    fn team(&self, project: &str) -> Res<(Team, String)> {
        let read = |row: &Row| Ok((row.get::<_, String>(0)?, row.get(1)?));
        let mut found =
            self.db.query_row("SELECT agents, main FROM projects WHERE path = ?", [project], read).optional()?;
        if found.is_none() {
            let last = "SELECT agents, main FROM sessions ORDER BY updated DESC LIMIT 1";
            found = self.db.query_row(last, [], read).optional()?;
        }
        Ok(found.map(|(agents, main)| (load_team(&agents), main)).unwrap_or_default())
    }

    /// The folder, team and main of a session.
    fn session(&self, session: i64) -> Res<(String, Team, String)> {
        let sql = "SELECT project, agents, main FROM sessions WHERE id = ?";
        let row = self.db.query_row(sql, [session], |row| Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?)));
        let (project, agents, main) = row.optional()?.ok_or("없는 세션입니다.")?;
        Ok((project, load_team(&agents), main))
    }

    fn save_team(&self, project: &str, team: &Team, main: &str) -> Res<()> {
        let team = Value::from(team.clone()).to_string();
        self.db.execute("INSERT OR REPLACE INTO projects VALUES (?,?,?)", [project, &team, main])?;
        Ok(())
    }
}

impl Board {
    pub fn new(home: &Path, path: OsString) -> Res<Board> {
        let db = Connection::open(home.join("agentandem.db"))?;
        db.busy_timeout(Duration::from_secs(30))?;
        db.execute_batch(SCHEMA)?;
        db.execute_batch(RENAME)?;
        let state = State {
            db,
            runs: HashMap::new(),
            opened: vec![],
            status: HashMap::new(),
            problems: HashMap::new(),
            connecting: HashMap::new(),
            update: Update::default(),
        };
        let cut_off: Vec<i64> = state
            .db
            .prepare(
                "SELECT session FROM messages WHERE id IN (SELECT MAX(id) FROM messages GROUP BY session)
                 AND recipient != ?",
            )?
            .query_map([USER], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for session in cut_off {
            state.tell(session, "notice", "agentandem이 꺼져서 작업이 중단되었습니다.")?;
        }
        let installed = update::installed();
        Ok(Board { state: Mutex::new(state), home: home.into(), path, updated: AtomicBool::new(false), installed })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look which agents are installed and signed in.
    pub fn check_all(&self) {
        thread::scope(|scope| {
            for agent in &AGENTS {
                scope.spawn(|| {
                    let found = agents::check(agent.name, &self.path);
                    let mut state = self.lock();
                    if state.status.get(agent.name).is_none_or(|_| !state.connecting.contains_key(agent.name)) {
                        state.status.insert(agent.name, found);
                    }
                });
            }
        });
    }

    /// Install an agent when it is missing and sign in, in the background; the page shows how it goes.
    pub fn connect(self: &Arc<Self>, name: &str) -> Res<()> {
        let agent = AGENTS.iter().find(|agent| agent.name == name).ok_or("없는 에이전트입니다.")?;
        let mut state = self.lock();
        if state.update.installing {
            return Err("업데이트하는 중입니다. 다시 켜진 뒤에 해 주세요.".into());
        }
        if state.connecting.contains_key(agent.name) {
            return Err("이미 연결하는 중입니다.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        state.connecting.insert(agent.name, stop.clone());
        state.problems.remove(agent.name);
        let board = self.clone();
        thread::spawn(move || {
            let result = board.set_up(agent, agent.install, &stop);
            let found = agents::check(agent.name, &board.path);
            let mut state = board.lock();
            if let Err(error) = result
                && found.0 != "ready"
                && !stop.load(Ordering::SeqCst)
            {
                state.problems.insert(agent.name, error.to_string());
            }
            state.status.insert(agent.name, found);
            state.connecting.remove(agent.name);
        });
        Ok(())
    }

    /// Look for a newer version. Only a copy made by the install script can be replaced by it.
    pub fn look_for_update(&self) {
        if self.installed.is_some() {
            let version = update::look();
            self.lock().update.version = version;
        }
    }

    /// Install the newer version in the background; `updated` tells when it is in place.
    pub fn update(self: &Arc<Self>, script: &'static str) -> Res<()> {
        let mut state = self.lock();
        if state.update.installing {
            return Err("이미 업데이트하는 중입니다.".into());
        }
        if state.update.version.is_none() {
            return Err("새 버전이 없습니다.".into());
        }
        if !state.runs.is_empty() || !state.connecting.is_empty() {
            return Err("진행 중인 작업이 끝난 뒤에 업데이트할 수 있습니다.".into());
        }
        (state.update.installing, state.update.problem) = (true, None);
        let board = self.clone();
        thread::spawn(move || match board.replace(script) {
            Ok(()) => board.updated.store(true, Ordering::SeqCst), // still "installing" until the new program answers
            Err(error) => {
                let mut state = board.lock();
                (state.update.installing, state.update.problem) = (false, Some(error.to_string()));
            }
        });
        Ok(())
    }

    fn replace(&self, script: &str) -> Res<()> {
        let never = AtomicBool::new(false);
        finished(agents::run(agents::shell(script), String::new(), INSTALL, &never)?, "업데이트하지 못했습니다. {}")
    }

    pub fn updated(&self) -> bool {
        self.updated.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub fn offer(&self, version: &str) {
        self.lock().update.version = Some(version.into());
    }

    pub fn set_up(&self, agent: &'static Agent, install: &str, stop: &AtomicBool) -> Res<()> {
        let show = |status| self.lock().status.insert(agent.name, (status, vec![]));
        let stopped = || stop.load(Ordering::SeqCst);
        if agents::find(agent.program, &self.path).is_none() {
            show("installing");
            self.install(agent.program, install, stop)?;
        }
        if stopped() || agents::check(agent.name, &self.path).0 == "ready" {
            return Ok(());
        }
        if agent.login.is_empty() {
            show("installing");
            if agents::find("ollama", &self.path).is_none() {
                self.install("ollama", agents::OLLAMA, stop)?;
            }
            let program = agents::find("ollama", &self.path).ok_or("설치한 프로그램이 사라졌습니다.")?;
            if agents::fetch(11434, "/api/tags").is_null() {
                agents::serve(&program)?;
            }
            let start = Instant::now();
            while agents::fetch(11434, "/api/tags").is_null() && !stopped() {
                if start.elapsed() > Duration::from_secs(30) {
                    return Err("Ollama가 켜지지 않았습니다.".into());
                }
                thread::sleep(Duration::from_millis(500));
            }
            if stopped() || !agents::local_models().is_empty() {
                return Ok(());
            }
            show("downloading");
            let mut command = Command::new(program);
            command.args(["pull", agents::FIRST_MODEL]);
            return finished(agents::run(command, String::new(), DOWNLOAD, stop)?, "모델을 받지 못했습니다. {}");
        }
        show("signing_in");
        let program = agents::find(agent.program, &self.path).ok_or("설치한 프로그램이 사라졌습니다.")?;
        let mut command = Command::new(program);
        command.args(agent.login);
        finished(agents::run(command, String::new(), LOGIN, stop)?, "로그인하지 못했습니다. {}")
    }

    fn install(&self, program: &str, script: &str, stop: &AtomicBool) -> Res<()> {
        let output = agents::run(agents::shell(script), String::new(), INSTALL, stop)?;
        // `curl | bash` succeeds even when the download fails, so only the program itself counts
        let success = agents::find(program, &self.path).is_some();
        finished(agents::Output { success, ..output }, "설치하지 못했습니다. {}")
    }

    pub fn cancel(&self, name: &str) {
        if let Some(stop) = self.lock().connecting.get(name) {
            stop.store(true, Ordering::SeqCst);
        }
    }

    pub fn set_team(&self, session: Option<i64>, project: &str, agents: &Value, main: &str) -> Res<()> {
        let agents = agents.as_object().ok_or("에이전트 목록이 올바르지 않습니다.")?;
        let mut team = Team::new();
        for agent in &AGENTS {
            let Some(chosen) = agents.get(agent.name) else { continue };
            let model = chosen["model"].as_str().unwrap_or_default();
            let effort = chosen["effort"].as_str().unwrap_or_default();
            if !usable_model(model) {
                return Err("모델 이름이 올바르지 않습니다.".into());
            }
            if !effort.is_empty() && !agent.efforts.contains(&effort) {
                return Err("effort 값이 올바르지 않습니다.".into());
            }
            team.insert(agent.name.into(), json!({"model": model, "effort": effort}));
        }
        let main = if team.contains_key(main) { main } else { team.keys().next().map_or("", String::as_str) };
        let state = self.lock();
        let project = match session {
            None => usable_folder(project)?,
            Some(id) => {
                let project = state.session(id)?.0;
                if state.runs.contains_key(&id) {
                    return Err("작업 중에는 에이전트를 바꿀 수 없습니다.".into());
                }
                let agents = Value::from(team.clone()).to_string();
                state.db.execute("UPDATE sessions SET agents = ?, main = ? WHERE id = ?", params![agents, main, id])?;
                project
            }
        };
        state.save_team(&project, &team, main)
    }

    pub fn open_folder(&self, path: &str) -> Res<String> {
        let path = usable_folder(path)?;
        let mut state = self.lock();
        if !state.opened.contains(&path) {
            state.opened.insert(0, path.clone());
        }
        Ok(path)
    }

    pub fn state(&self, session: i64, after: i64) -> Res<Value> {
        let state = self.lock();
        let messages: Vec<Value> = state
            .db
            .prepare(
                "SELECT id, sender, recipient, kind, body, refused, created FROM messages
                 WHERE session = ? AND id > ? ORDER BY id",
            )?
            .query_map([session, after], |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?, "sender": row.get::<_, String>(1)?,
                    "recipient": row.get::<_, String>(2)?, "kind": row.get::<_, String>(3)?,
                    "body": row.get::<_, String>(4)?, "refused": row.get::<_, i64>(5)?,
                    "created": row.get::<_, f64>(6)?,
                }))
            })?
            .collect::<Result<_, _>>()?;
        let mut paths = state.opened.clone();
        let sessions: Vec<Value> = state
            .db
            .prepare("SELECT id, title, project, agents, main FROM sessions ORDER BY updated DESC")?
            .query_map([], |row| {
                let id: i64 = row.get(0)?;
                let project: String = row.get(2)?;
                paths.push(project.clone());
                let running = state.runs.get(&id);
                Ok(json!({
                    "id": id, "title": row.get::<_, String>(1)?, "project": project,
                    "agents": load_team(&row.get::<_, String>(3)?), "main": row.get::<_, String>(4)?,
                    "running": running.map(|run| json!({"agent": run.agent, "seconds": run.since.elapsed().as_secs()})),
                }))
            })?
            .collect::<Result<_, _>>()?;
        for path in state.db.prepare("SELECT path FROM projects")?.query_map([], |row| row.get(0))? {
            paths.push(path?);
        }
        let mut folders: Vec<Value> = vec![];
        for path in paths {
            if folders.iter().all(|known| known["path"] != path) && Path::new(&path).is_dir() {
                let (agents, main) = state.team(&path)?;
                folders.push(json!({"path": path, "agents": agents, "main": main}));
            }
        }
        let agents: Vec<Value> = AGENTS
            .iter()
            .map(|agent| {
                let (status, models) = state.status.get(agent.name).cloned().unwrap_or(("checking", vec![]));
                json!({
                    "name": agent.name, "status": status, "models": models, "efforts": agent.efforts,
                    "install": agent.install, "problem": state.problems.get(agent.name),
                })
            })
            .collect();
        Ok(json!({
            "agents": agents, "sandbox": agents::SANDBOX, "folders": folders, "sessions": sessions,
            "messages": messages, "version": update::VERSION, "installed": self.installed.is_some(),
            "update": {
                "version": state.update.version, "installing": state.update.installing, "problem": state.update.problem,
            },
        }))
    }

    pub fn send(self: &Arc<Self>, session: Option<i64>, project: &str, text: &str) -> Res<i64> {
        let text = text.trim();
        let title: String = text.lines().next().ok_or("작업 지시를 입력해 주세요.")?.chars().take(60).collect();
        if text.chars().count() > MAX_TEXT {
            return Err(format!("작업 지시는 {MAX_TEXT}자까지 보낼 수 있습니다.").into());
        }
        let mut state = self.lock();
        if state.update.installing {
            return Err("업데이트하는 중입니다. 다시 켜진 뒤에 해 주세요.".into());
        }
        let (project, team, main) = match session {
            None => {
                let project = usable_folder(project)?;
                let (team, main) = state.team(&project)?;
                (project, team, main)
            }
            Some(id) => {
                let (project, team, main) = state.session(id)?;
                (usable_folder(&project)?, team, main)
            }
        };
        let folder = Path::new(&project);
        // two teams must not edit the same files at once
        if state
            .runs
            .values()
            .any(|run| folder.starts_with(&run.project) || Path::new(&run.project).starts_with(folder))
        {
            return Err("이 폴더에서 다른 작업이 진행 중입니다.".into());
        }
        if main.is_empty() {
            return Err("먼저 에이전트를 선택해 주세요.".into());
        }
        let session = match session {
            Some(id) => id,
            None => {
                state.db.execute(
                    "INSERT INTO sessions (project, title, updated, agents, main) VALUES (?,?,0,?,?)",
                    [&project, &title, &Value::from(team.clone()).to_string(), &main],
                )?;
                let id = state.db.last_insert_rowid();
                state.save_team(&project, &team, &main)?;
                id
            }
        };
        let first = state.post(
            session,
            Post {
                sender: USER,
                recipient: &main,
                kind: "instruction",
                body: text,
                refused: 0,
                prompt: None,
                raw: None,
            },
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let run = Run { session, project, team, agent: main.clone(), main, since: Instant::now(), stop };
        state.runs.insert(session, run.clone());
        let board = self.clone();
        thread::spawn(move || {
            let _done = Done(&board, session);
            if let Err(error) = board.relay(&run, first) {
                let _ = board.lock().tell(session, "error", &format!("agentandem 내부 오류: {error}"));
            }
        });
        Ok(session)
    }

    /// Pass messages between the agents until main's answer reaches the user.
    fn relay(&self, run: &Run, mut incoming: i64) -> Res<()> {
        let mut waiting = vec![(USER.to_string(), run.main.clone())]; // who asked whom; the last pair is being answered
        let mut asks = 0;
        while let Some((asker, agent)) = waiting.last().cloned() {
            if let Some(shown) = self.lock().runs.get_mut(&run.session) {
                (shown.agent, shown.since) = (agent.clone(), Instant::now());
            }
            let others: Vec<&str> = run.team.keys().map(String::as_str).filter(|name| *name != agent).collect();
            let (result, prompt, raw) = self.turn(run, &agent, &asker, &others, incoming, MAX_ASKS - asks)?;
            let state = self.lock();
            if run.stop.load(Ordering::SeqCst) {
                state.tell(run.session, "notice", "사용자가 작업을 정지했습니다.")?;
                return Ok(());
            }
            let (kind, target, body, refused) = match result {
                Err((error, refused)) => ("error", None, error, refused),
                Ok(answer) => match parse_ask(&answer.text, &others).filter(|_| asks < MAX_ASKS) {
                    Some((target, request)) => ("ask", Some(target), request, answer.refused),
                    None => ("reply", None, answer.text, answer.refused),
                },
            };
            let recipient = target.as_deref().unwrap_or(&asker);
            let (prompt, raw) = (Some(prompt.as_str()), Some(raw.as_str()));
            incoming =
                state.post(run.session, Post { sender: &agent, recipient, kind, body: &body, refused, prompt, raw })?;
            match target {
                Some(target) => {
                    asks += 1;
                    waiting.push((agent, target));
                }
                None => {
                    waiting.pop();
                }
            }
        }
        Ok(())
    }

    /// Run one turn of one agent, resuming its own conversation when it has one.
    #[allow(clippy::type_complexity)]
    fn turn(
        &self,
        run: &Run,
        agent: &str,
        asker: &str,
        others: &[&str],
        incoming: i64,
        asks_left: usize,
    ) -> Res<(Result<agents::Answer, (String, usize)>, String, String)> {
        loop {
            let (known, prompt) = {
                let state = self.lock();
                let sql = "SELECT cli_id, last_seen FROM agent_sessions WHERE session = ? AND agent = ?";
                let read = |row: &Row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?));
                let known = state.db.query_row(sql, params![run.session, agent], read).optional()?;
                let last_seen = known.as_ref().map_or(0, |known| known.1);
                let missed = missed(&state.db, run.session, agent, last_seen, incoming)?;
                let sql = "SELECT sender, kind, body FROM messages WHERE id = ?";
                let message = state.db.query_row(sql, [incoming], |row| {
                    let (sender, kind, body): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
                    Ok(format!("New message from {sender} ({kind}):\n{body}"))
                })?;
                (known, prompt(agent, asker, &run.main, others, asks_left, &missed, &message))
            };
            let resume = known.is_some();
            let cli_id = known.map_or_else(random_uuid, |known| known.0);
            let known = AGENTS.iter().find(|known| known.name == agent).ok_or("없는 에이전트입니다.")?;
            let program = agents::find(known.program, &self.path)
                .ok_or_else(|| format!("{agent}가 설치되어 있지 않습니다. 톱니바퀴에서 연결해 주세요."))?;
            let prompt_file = self.home.join(format!("prompt-{}.txt", run.session));
            let option = |name: &str| run.team[agent][name].as_str().unwrap_or_default();
            let turn = agents::Turn {
                prompt: &prompt,
                file: &prompt_file,
                session: &cli_id,
                resume,
                model: option("model"),
                effort: option("effort"),
            };
            let (mut command, input) = match agents::command(agent, &program, &turn) {
                Ok(made) => made,
                Err(error) => return Ok((Err((error.to_string(), 0)), prompt, String::new())),
            };
            command.current_dir(&run.project);
            let output = agents::run(command, input, TURN, &run.stop);
            let _ = fs::remove_file(&prompt_file);
            let output = match output {
                Ok(output) => output,
                Err(error) => return Ok((Err((format!("{agent} 실행 실패: {error}"), 0)), prompt, String::new())),
            };
            let result = agents::read_answer(&output);
            let state = self.lock();
            match &result {
                Err((error, _)) if resume && agents::session_gone(error) && !run.stop.load(Ordering::SeqCst) => {
                    // The agent's own history was deleted: start over, the board's log fills it in.
                    let sql = "DELETE FROM agent_sessions WHERE session = ? AND agent = ?";
                    state.db.execute(sql, params![run.session, agent])?;
                    continue;
                }
                Ok(answer) => {
                    let id = answer.session.as_ref().unwrap_or(&cli_id);
                    let sql = "INSERT OR REPLACE INTO agent_sessions VALUES (?,?,?,?)";
                    state.db.execute(sql, params![run.session, agent, id, incoming])?;
                }
                Err(_) => {}
            }
            return Ok((result, prompt, output.out));
        }
    }

    pub fn stop(&self, session: Option<i64>) {
        if let Some(run) = session.and_then(|id| self.lock().runs.get(&id).cloned()) {
            run.stop.store(true, Ordering::SeqCst);
        }
    }

    pub fn running(&self) -> bool {
        !self.lock().runs.is_empty()
    }

    /// Stop everything and wait for it to end.
    pub fn close(&self) {
        {
            let state = self.lock();
            let stops = state.runs.values().map(|run| &run.stop).chain(state.connecting.values());
            stops.for_each(|stop| stop.store(true, Ordering::SeqCst));
        }
        let start = Instant::now();
        while (self.running() || !self.lock().connecting.is_empty()) && start.elapsed() < Duration::from_secs(12) {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn finished(output: agents::Output, problem: &str) -> Res<()> {
    if output.success {
        return Ok(());
    }
    Err(problem.replace("{}", &agents::tail(&format!("{}\n{}", output.out, output.err), 600)).into())
}

/// Takes the run off the board however its thread ends, so a session never stays "running".
struct Done<'a>(&'a Board, i64);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.lock().runs.remove(&self.1);
    }
}

/// The board messages an agent has not seen yet, clipped, oldest first.
fn missed(db: &Connection, session: i64, agent: &str, last_seen: i64, incoming: i64) -> Res<Vec<String>> {
    // a fresh start (last_seen 0) also needs the agent's own words
    let mut query = db.prepare(
        "SELECT sender, recipient, body FROM messages
         WHERE session = ?1 AND id > ?2 AND id < ?3 AND (sender != ?4 OR ?2 = 0) ORDER BY id DESC",
    )?;
    let mut rows = query.query(params![session, last_seen, incoming, agent])?;
    let (mut lines, mut size) = (vec![], 0);
    while let Some(row) = rows.next()? {
        let (sender, recipient, body): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let line = format!("[{sender} -> {recipient}] {}", body.chars().take(CLIP_ONE).collect::<String>());
        size += line.chars().count();
        if size > CLIP_ALL {
            lines.push("(earlier messages left out)".into());
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    Ok(lines)
}

fn prompt(
    agent: &str,
    asker: &str,
    main: &str,
    others: &[&str],
    asks_left: usize,
    missed: &[String],
    message: &str,
) -> String {
    let mut parts = vec![
        format!("You are {agent}, one of several coding agents working in this project folder through agentandem."),
        "The agents are colleagues with equal standing. Anyone may ask, suggest, object or decline with a reason."
            .into(),
        format!(
            "{main} is main: it receives the user's instruction, coordinates and reports back, but it is not anyone's \
             boss. When a disagreement stays open, main gives the user both views."
        ),
    ];
    parts.push(match others {
        [first, ..] if asks_left > 0 => format!(
            "Colleagues you can ask: {}. To ask one, end your turn with a message that has a line starting with \
             'TO {first}:' (their name) followed by the request. Ask one colleague at a time; the answer arrives in \
             your next turn. Requests left for this instruction: {asks_left}. Ask only when it helps. Never start \
             another agent yourself from the shell.",
            others.join(", ")
        ),
        _ => "You cannot ask a colleague in this turn. Answer with what you have.".into(),
    });
    parts.push(format!(
        "Without a TO line, your final message goes to {asker}. Work only inside this folder.{} Be brief, say what you \
         checked and what you did not, and write in the language the user uses.",
        agents::limits(agent)
    ));
    if !missed.is_empty() {
        parts.push(format!("Board messages you have not seen:\n{}", missed.join("\n")));
    }
    parts.push(message.into());
    parts.join("\n\n")
}

/// The colleague and the request, when an answer has a line like `TO grok: ...`, also in bold or code marks.
pub fn parse_ask(text: &str, others: &[&str]) -> Option<(String, String)> {
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if let Some((name, rest)) = ask_line(line) {
            let name = name.to_lowercase();
            if others.contains(&name.as_str()) {
                let after = &text[start + line.len() - rest.len()..];
                return Some((name, format!("{}{after}", &text[..start]).trim().into()));
            }
        }
        start += line.len();
    }
    None
}

fn ask_line(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start_matches(['#', '>', ' ']);
    let rest = line.trim_start_matches(['*', '_', '`']);
    let marks = &line[..line.len() - rest.len()];
    let unmark = |text: &'_ str| -> usize { if text.starts_with(marks) { marks.len() } else { 0 } };
    let rest = rest.strip_prefix("TO ")?.trim_start_matches(' ');
    let size = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '-').filter(|size| *size > 0)?;
    let (name, rest) = rest.split_at(size);
    let rest = rest[unmark(rest)..].trim_start_matches(' ').strip_prefix(':')?;
    Some((name, rest[unmark(rest)..].trim_start_matches(' ')))
}

/// A real, absolute project folder; never the whole home folder.
pub fn usable_folder(path: &str) -> Res<String> {
    if !Path::new(path).is_absolute() {
        return Err("프로젝트 폴더를 선택해 주세요.".into());
    }
    let folder = Path::new(path).canonicalize().ok().filter(|folder| folder.is_dir());
    let folder = folder.ok_or_else(|| format!("폴더를 찾을 수 없습니다: {path}"))?;
    if env::home_dir().and_then(|home| home.canonicalize().ok()).is_none_or(|home| home.starts_with(&folder)) {
        return Err("홈 폴더 전체는 열 수 없습니다. 그 안의 프로젝트 폴더를 선택해 주세요.".into());
    }
    let folder = folder.to_str().ok_or("폴더 이름을 읽을 수 없습니다.")?;
    // Windows gives \\?\C:\..., which many programs do not accept as a working folder
    Ok(match folder.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.into(),
        _ => folder.into(),
    })
}

/// Empty for the agent's default. Never starts with '-', so it cannot become an option.
fn usable_model(model: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric();
    model.is_empty()
        || model.len() <= 100 && model.starts_with(plain) && model.chars().all(|c| plain(c) || "_.:/@[]-".contains(c))
}

/// Older records hold a plain list of names.
fn load_team(text: &str) -> Team {
    match serde_json::from_str(text) {
        Ok(Value::Object(team)) => team,
        Ok(Value::Array(names)) => names.iter().filter_map(|name| Some((name.as_str()?.into(), json!({})))).collect(),
        _ => Team::new(),
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes
}

/// At most 32 random bytes, as text.
pub fn random_hex(bytes: usize) -> String {
    random::<32>()[..bytes].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn random_uuid() -> String {
    let mut bytes = random::<16>();
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}
