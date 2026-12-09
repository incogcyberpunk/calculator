//! The tape, saved as tab-separated lines, oldest first:
//!
//! ```text
//! # calculator history 1
//! 1765190400	sci	dec	12×(3+4)	84	84
//! ```
//!
//! Fields: Unix time, mode, base, expression, result as shown, result as
//! inserted. A line that does not parse is skipped, so one bad line never
//! costs the rest of the history.

use std::io;
use std::path::{Path, PathBuf};

use super::{escape, unescape, write_atomic};
use crate::engine::Base;
use crate::session::{Entry, Mode};

const HEADER: &str = "# calculator history 1";

pub fn path() -> Option<PathBuf> {
    super::state_dir().map(|d| d.join("history"))
}

fn base_key(b: Base) -> &'static str {
    match b {
        Base::Bin => "bin",
        Base::Oct => "oct",
        Base::Dec => "dec",
        Base::Hex => "hex",
    }
}

fn base_from(s: &str) -> Option<Base> {
    Some(match s {
        "bin" => Base::Bin,
        "oct" => Base::Oct,
        "dec" => Base::Dec,
        "hex" => Base::Hex,
        _ => return None,
    })
}

pub fn serialize(entries: &[Entry]) -> String {
    let mut out = String::with_capacity(64 * entries.len() + HEADER.len() + 1);
    out.push_str(HEADER);
    out.push('\n');
    for e in entries {
        let fields = [
            e.time.to_string(),
            e.mode.key().to_string(),
            base_key(e.base).to_string(),
            escape(&e.expr),
            escape(&e.display),
            escape(&e.raw),
        ];
        out.push_str(&fields.join("\t"));
        out.push('\n');
    }
    out
}

/// Entries from file text, skipping comments, blank and broken lines. Keeps
/// the newest `limit`.
pub fn parse(text: &str, limit: usize) -> Vec<Entry> {
    let mut entries: Vec<Entry> = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            let [time, mode, base, expr, display, raw] = f.as_slice() else { return None };
            let entry = Entry {
                time: time.parse().ok()?,
                mode: Mode::from_key(mode)?,
                base: base_from(base)?,
                expr: unescape(expr),
                display: unescape(display),
                raw: unescape(raw),
            };
            (!entry.expr.is_empty() && !entry.raw.is_empty()).then_some(entry)
        })
        .collect();
    if entries.len() > limit {
        entries.drain(..entries.len() - limit);
    }
    entries
}

/// A missing file is an empty history, not an error.
pub fn load(path: &Path, limit: usize) -> io::Result<Vec<Entry>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(parse(&text, limit)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

pub fn save(path: &Path, entries: &[Entry]) -> io::Result<()> {
    write_atomic(path, &serialize(entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(i: i64, expr: &str) -> Entry {
        Entry {
            time: 1_765_190_400 + i,
            mode: Mode::Scientific,
            base: Base::Dec,
            expr: expr.into(),
            display: format!("{i}"),
            raw: format!("{i}"),
        }
    }

    #[test]
    fn save_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/history");
        let entries: Vec<Entry> = (0..5).map(|i| entry(i, &format!("{i}+0"))).collect();
        save(&path, &entries).unwrap();
        assert_eq!(load(&path, 200).unwrap(), entries);
        // No temp files left behind.
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("history")]);
    }

    #[test]
    fn keeps_the_newest_within_the_limit() {
        let entries: Vec<Entry> = (0..300).map(|i| entry(i, "1+1")).collect();
        let back = parse(&serialize(&entries), 200);
        assert_eq!(back.len(), 200);
        assert_eq!(back[0].time, entries[100].time);
        assert_eq!(back.last().unwrap().time, entries[299].time);
        assert!(parse(&serialize(&entries), 0).is_empty());
    }

    #[test]
    fn skips_broken_lines() {
        let good = serialize(&[entry(1, "2×3")]);
        let text = format!(
            "{good}garbage\n\n1\tsci\tdec\tonly four\n2\tnope\tdec\t1\t1\t1\nx\tsci\tdec\t1\t1\t1\n3\tsci\tdec\t\t1\t1\n{}",
            serialize(&[entry(4, "5−1")]).lines().nth(1).unwrap()
        );
        let back = parse(&text, 200);
        assert_eq!(back.iter().map(|e| e.expr.as_str()).collect::<Vec<_>>(), ["2×3", "5−1"]);
    }

    #[test]
    fn unicode_and_escapes_round_trip() {
        let mut e = entry(1, "√2×π÷e−sin(30)²");
        e.display = "1,234.5×10⁻³".into();
        e.raw = "tab\there\\back\nline".into();
        let p = Entry { mode: Mode::Programmer, base: Base::Hex, ..entry(2, "FF AND 0F") };
        let back = parse(&serialize(&[e.clone(), p.clone()]), 200);
        assert_eq!(back, vec![e, p]);
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(&dir.path().join("none"), 200).unwrap().is_empty());
    }

    #[test]
    fn unwritable_directory_is_an_error_not_a_panic() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("ro");
        std::fs::create_dir(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o500)).unwrap();
        let r = save(&ro.join("history"), &[entry(1, "1")]);
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(r.is_err());
    }

    #[test]
    fn unreadable_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        // A directory where the file should be cannot be read as text.
        let p = dir.path().join("history");
        std::fs::create_dir(&p).unwrap();
        assert!(load(&p, 200).is_err());
    }
}
