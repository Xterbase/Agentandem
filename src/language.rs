//! Korean and English. The program is written in Korean, and english.json holds the English for every text.
//! The page chooses its own language and translates what the board sends it; this is for the terminal.
use serde_json::{Map, Value};
use std::sync::LazyLock;

pub const ENGLISH: &str = include_str!("english.json");

static KOREAN: LazyLock<bool> = LazyLock::new(korean);

/// A text in the language of the system, with the values put in place of each `{}`.
pub fn say(text: &str, values: &[&str]) -> String {
    let text = if *KOREAN { text.into() } else { english(text) };
    values.iter().fold(text, |text, value| text.replacen("{}", value, 1))
}

/// The text itself when there is no English for it, such as an error of the system.
pub fn english(text: &str) -> String {
    let texts: Map<String, Value> = serde_json::from_str(ENGLISH).expect("english.json is part of the program");
    texts.get(text).and_then(Value::as_str).unwrap_or(text).into()
}

/// The first language of macOS. LANG may be missing or follow the region instead.
#[cfg(target_os = "macos")]
fn korean() -> bool {
    let done = std::process::Command::new("defaults").args(["read", "-g", "AppleLanguages"]).output();
    done.is_ok_and(|done| {
        String::from_utf8_lossy(&done.stdout)
            .lines()
            .nth(1)
            .is_some_and(|line| line.contains("\"ko-") || line.contains("\"ko\""))
    })
}

#[cfg(windows)]
fn korean() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        safe fn GetUserDefaultUILanguage() -> u16;
    }
    GetUserDefaultUILanguage() & 0x3ff == 0x12 // the low bits are the language, the others the country
}

#[cfg(not(any(target_os = "macos", windows)))]
fn korean() -> bool {
    std::env::var("LANG").is_ok_and(|language| language.starts_with("ko"))
}
