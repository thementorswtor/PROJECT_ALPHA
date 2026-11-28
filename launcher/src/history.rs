//! A short history of runs (%LOCALAPPDATA%\victory\project-alpha-history.json): when, how long,
//! why it ended and the average frame rate.
use crate::exitreason::{ExitReason, FpsStats};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Runs kept (the newest).
pub const KEEP: usize = 30;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Run {
    /// Local start time as shown (`dd/MM/yyyy HH:mm`).
    pub started: String,
    pub started_unix: u64,
    pub seconds: u64,
    pub reason: ExitReason,
    #[serde(default)]
    pub fps: Option<FpsStats>,
    /// What it ran with: `series-s, DLSS performance, sem FG`.
    #[serde(default)]
    pub setup: String,
    /// The log files' common name (`play-20261128-173055`).
    #[serde(default)]
    pub log: String,
}

pub fn load(path: &Path) -> Vec<Run> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Adds a run at the front and keeps the newest `KEEP`.
pub fn push(list: &mut Vec<Run>, run: Run) {
    list.insert(0, run);
    list.truncate(KEEP);
}

pub fn save(path: &Path, list: &[Run]) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(json) = serde_json::to_vec_pretty(list) {
        let _ = std::fs::write(path, json);
    }
}

/// `1 h 05 min`, `12 min 04 s`, `40 s`.
pub fn duration(secs: u64) -> String {
    match secs {
        s if s >= 3600 => format!("{} h {:02} min", s / 3600, s % 3600 / 60),
        s if s >= 60 => format!("{} min {:02} s", s / 60, s % 60),
        s => format!("{s} s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exitreason::classify;

    #[test]
    fn keeps_the_newest() {
        let mut v = Vec::new();
        for i in 0..40 {
            push(&mut v, Run { started: String::new(), started_unix: i, seconds: 1, reason: classify("window closed", Some(0)), fps: None, setup: String::new(), log: String::new() });
        }
        assert_eq!(v.len(), KEEP);
        assert_eq!(v[0].started_unix, 39);
        let d = std::env::temp_dir().join(format!("pa-hist-{}", std::process::id()));
        let p = d.join("h.json");
        save(&p, &v);
        assert_eq!(load(&p), v);
        assert!(load(&d.join("none.json")).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn durations() {
        assert_eq!(duration(40), "40 s");
        assert_eq!(duration(724), "12 min 04 s");
        assert_eq!(duration(3900), "1 h 05 min");
    }
}
