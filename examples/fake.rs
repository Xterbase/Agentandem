//! A stand-in for the agent programs in the tests. Copied under an agent's name, it gives the answers written in
//! `<name>.json` next to it, in order, and logs every call to `calls.jsonl`.
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::Command;
use std::{env, fs, process, thread, time::Duration};

fn main() {
    let exe = env::current_exe().unwrap();
    let (folder, name) = (exe.parent().unwrap(), exe.file_stem().unwrap().to_str().unwrap());
    let args: Vec<String> = env::args().skip(1).collect();
    if args == ["wait"] {
        return thread::sleep(Duration::from_secs(60));
    }
    let after = |flag: &str| args.iter().position(|arg| arg == flag).map(|at| args[at + 1].clone());
    let mut prompt = String::new();
    match after("--prompt-file") {
        Some(file) => prompt = fs::read_to_string(file).unwrap(),
        None => match args[0].strip_prefix("-p=") {
            Some(text) => prompt = text.into(),
            None => drop(std::io::stdin().read_to_string(&mut prompt)),
        },
    }
    let file = folder.join(format!("{name}.json"));
    let mut answers: Vec<String> = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let answer = answers.remove(0);
    fs::write(&file, json!(answers).to_string()).unwrap();
    let resume = after("--resume").or(after("resume")).or(after("--conversation"));
    let call: Value = json!({
        "agent": name, "prompt": prompt, "cwd": env::current_dir().unwrap(), "resume": resume, "id": resume.clone().or(after("--session-id")), "model": after("--model"), "effort": after("--effort"),
    });
    let mut log = fs::File::options().create(true).append(true).open(folder.join("calls.jsonl")).unwrap();
    writeln!(log, "{call}").unwrap();
    match answer.as_str() {
        "GONE" => {
            eprintln!("No conversation found with session ID: x");
            process::exit(1);
        }
        "HANG" => {
            let mut child = Command::new(&exe);
            child.arg("wait");
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut child, 0); // as real agents do
            let mut child = child.spawn().unwrap();
            fs::write(folder.join("child"), child.id().to_string()).unwrap();
            let _ = child.wait();
        }
        _ if name == "codex" => {
            println!("{}", json!({"type": "thread.started", "thread_id": "thread-1"}));
            println!("{}", json!({"type": "item.completed", "item": {"type": "agent_message", "text": answer}}));
        }
        _ if name == "agy" => println!("{}", json!({"conversation_id": "talk-1", "response": answer})),
        _ => println!("{}", json!([{"type": "system"}, {"type": "result", "result": answer}])),
    }
}
