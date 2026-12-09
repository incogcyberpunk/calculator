//! Settings you choose (`$XDG_CONFIG_HOME/calculator/settings`) and state the
//! app remembers between runs (`$XDG_STATE_HOME/calculator/state`). Both are
//! `key = value` lines. Unknown keys are kept as they are, so a newer version's
//! settings survive an older one; a value out of range falls back to the
//! default.

use std::io;
use std::path::{Path, PathBuf};

use super::write_atomic;
use crate::engine::{Angle, Base, Word};
use crate::session::Mode;

pub const LIMIT_MAX: usize = 1000;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Turn off this app's animations, whatever the desktop says.
    pub reduce_motion: bool,
    /// The angle unit each start begins with. The DEG/RAD button changes it
    /// for that run only, so a forgotten switch to radians does not quietly
    /// give wrong answers the next day.
    pub angle: Angle,
    /// How many calculations the tape keeps, 0 to 1000.
    pub history_limit: usize,
    other: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { reduce_motion: false, angle: Angle::Deg, history_limit: 200, other: Vec::new() }
    }
}

/// What the app remembers between runs.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub mode: Mode,
    pub base: Base,
    pub word: Word,
    other: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        State { mode: Mode::Scientific, base: Base::Dec, word: Word::default(), other: Vec::new() }
    }
}

pub fn settings_path() -> Option<PathBuf> {
    super::config_dir().map(|d| d.join("settings"))
}

pub fn state_path() -> Option<PathBuf> {
    super::state_dir().map(|d| d.join("state"))
}

/// `key = value` pairs, and the lines that are not known keys.
fn pairs(text: &str) -> impl Iterator<Item = (Option<(&str, &str)>, &str)> {
    text.lines().map(|line| {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            return (None, line);
        }
        (t.split_once('=').map(|(k, v)| (k.trim(), v.trim())), line)
    })
}

fn bool_from(v: &str) -> Option<bool> {
    match v {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn angle_key(a: Angle) -> &'static str {
    match a {
        Angle::Deg => "deg",
        Angle::Rad => "rad",
    }
}

fn base_key(b: Base) -> &'static str {
    match b {
        Base::Bin => "bin",
        Base::Oct => "oct",
        Base::Dec => "dec",
        Base::Hex => "hex",
    }
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for (kv, line) in pairs(text) {
            // A known key with a bad value is dropped, so the default is written back.
            let known = match kv {
                Some(("reduce-motion", v)) => {
                    if let Some(b) = bool_from(v) {
                        s.reduce_motion = b;
                    }
                    true
                }
                Some(("angle", v)) => {
                    match v {
                        "deg" => s.angle = Angle::Deg,
                        "rad" => s.angle = Angle::Rad,
                        _ => {}
                    }
                    true
                }
                Some(("history-limit", v)) => {
                    if let Some(n) = v.parse::<usize>().ok().filter(|n| *n <= LIMIT_MAX) {
                        s.history_limit = n;
                    }
                    true
                }
                _ => false,
            };
            if !known && !line.trim().is_empty() && !line.trim_start().starts_with('#') {
                s.other.push(line.to_string());
            }
        }
        s
    }

    pub fn serialize(&self) -> String {
        let mut out = format!(
            "# calculator settings\nreduce-motion = {}\nangle = {}\nhistory-limit = {}\n",
            self.reduce_motion,
            angle_key(self.angle),
            self.history_limit
        );
        for line in &self.other {
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    pub fn load(path: &Path) -> io::Result<Settings> {
        read(path).map(|t| Settings::parse(&t))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_atomic(path, &self.serialize())
    }
}

impl State {
    pub fn parse(text: &str) -> State {
        let mut s = State::default();
        for (kv, line) in pairs(text) {
            let known = match kv {
                Some(("mode", v)) => {
                    if let Some(m) = Mode::from_key(v) {
                        s.mode = m;
                    }
                    true
                }
                Some(("base", v)) => {
                    let b = match v {
                        "bin" => Some(Base::Bin),
                        "oct" => Some(Base::Oct),
                        "dec" => Some(Base::Dec),
                        "hex" => Some(Base::Hex),
                        _ => None,
                    };
                    if let Some(b) = b {
                        s.base = b;
                    }
                    true
                }
                Some(("word-bits", v)) => {
                    if let Some(bits) = v.parse::<u32>().ok().filter(|b| matches!(b, 8 | 16 | 32 | 64)) {
                        s.word.bits = bits;
                    }
                    true
                }
                Some(("signed", v)) => {
                    if let Some(b) = bool_from(v) {
                        s.word.signed = b;
                    }
                    true
                }
                _ => false,
            };
            if !known && !line.trim().is_empty() && !line.trim_start().starts_with('#') {
                s.other.push(line.to_string());
            }
        }
        s
    }

    pub fn serialize(&self) -> String {
        let mut out = format!(
            "# calculator state, rewritten on exit\nmode = {}\nbase = {}\nword-bits = {}\nsigned = {}\n",
            self.mode.key(),
            base_key(self.base),
            self.word.bits,
            self.word.signed
        );
        for line in &self.other {
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    pub fn load(path: &Path) -> io::Result<State> {
        read(path).map(|t| State::parse(&t))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_atomic(path, &self.serialize())
    }
}

/// A missing file reads as empty, which gives the defaults.
fn read(path: &Path) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e),
    }
}

/// Whether GTK should animate: the desktop's choice, unless reduce motion is on.
pub fn animations_enabled(desktop: bool, reduce_motion: bool) -> bool {
    desktop && !reduce_motion
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_from_nothing() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(State::parse(""), State::default());
        let s = Settings::default();
        assert!(!s.reduce_motion);
        assert_eq!(s.angle, Angle::Deg);
        assert_eq!(s.history_limit, 200);
    }

    #[test]
    fn settings_round_trip() {
        let s = Settings { reduce_motion: true, angle: Angle::Rad, history_limit: 50, other: Vec::new() };
        assert_eq!(Settings::parse(&s.serialize()), s);
    }

    #[test]
    fn state_round_trip() {
        let s = State { mode: Mode::Programmer, base: Base::Hex, word: Word { bits: 16, signed: false }, other: Vec::new() };
        assert_eq!(State::parse(&s.serialize()), s);
    }

    #[test]
    fn unknown_keys_survive() {
        let s = Settings::parse("history-limit = 10\nfuture-thing = 3\n  # comment\n");
        assert_eq!(s.history_limit, 10);
        let out = s.serialize();
        assert!(out.contains("future-thing = 3\n"), "{out}");
        assert!(!out.contains("# comment"));
        assert_eq!(Settings::parse(&out), s);
    }

    #[test]
    fn bad_values_fall_back() {
        let s = Settings::parse("history-limit = 5000\nangle = gradians\nreduce-motion = maybe\n");
        assert_eq!(s, Settings::default());
        assert!(!s.serialize().contains("5000"));
        let s = Settings::parse("history-limit = -3\n");
        assert_eq!(s.history_limit, 200);
        assert_eq!(Settings::parse("history-limit = 0\n").history_limit, 0);
        assert_eq!(Settings::parse("history-limit = 1000\n").history_limit, 1000);
        let st = State::parse("word-bits = 12\nbase = sexagesimal\nmode = abacus\nsigned = perhaps\n");
        assert_eq!(st, State::default());
    }

    #[test]
    fn tolerant_syntax() {
        let s = Settings::parse("reduce-motion=yes\n  angle   =   rad  \nhistory-limit =7");
        assert!(s.reduce_motion);
        assert_eq!(s.angle, Angle::Rad);
        assert_eq!(s.history_limit, 7);
    }

    #[test]
    fn reduce_motion_maps_to_gtk() {
        assert!(animations_enabled(true, false));
        assert!(!animations_enabled(true, true));
        assert!(!animations_enabled(false, false));
        assert!(!animations_enabled(false, true));
    }

    #[test]
    fn files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/settings");
        assert_eq!(Settings::load(&p).unwrap(), Settings::default());
        let s = Settings { history_limit: 3, ..Settings::default() };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), s);
    }
}
