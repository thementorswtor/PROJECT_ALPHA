//! How far a shader/pipeline preparation is, and about how long it still takes, read from the
//! lines victory.exe prints (apps/victory/src/translate.rs and warm.rs):
//!
//!   1000 shaders in the cache, 12 s                    translating (no total known)
//!   25760 shaders in the cache, 225 do not translate, 91 s
//!   88616 pipelines known, 0 made before (…), 0 bad; 88616 to make, 13 processes
//!   12000 of 88616, 540 s                              pipelines, every 1000
//!   into the pipeline library: 3000 pipelines (…)
//!   500 of 3000 in the library, 20 s                   the library, every 500
//!
//! The estimate is the phase's pace so far applied to what is left, less the time since the
//! last line. It is only as good as that pace: the pipelines the earlier runs drew with are
//! made first.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Shaders,
    Pipelines,
    Library,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Shaders => t!("Shaders", "Shaders"),
            Phase::Pipelines => t!("Pipelines", "Pipelines"),
            Phase::Library => t!("Biblioteca de pipelines", "Pipeline library"),
        }
    }
}

/// What one line says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    /// Shaders translated so far (their total is not known beforehand).
    Shaders { done: u64 },
    /// A phase with a known size begins.
    Begins { phase: Phase, total: u64 },
    /// `done` of `total` after `secs` seconds of the phase.
    Step { phase: Phase, done: u64, total: u64, secs: f64 },
}

fn num(s: &str) -> Option<u64> {
    s.trim().parse().ok()
}

/// "540 s" -> 540.
fn secs(s: &str) -> Option<f64> {
    s.trim().strip_suffix(" s")?.trim().parse().ok()
}

pub fn parse(line: &str) -> Option<Line> {
    let l = line.trim();
    // "12000 of 88616, 540 s" / "500 of 3000 in the library, 20 s"
    if let Some((head, time)) = l.rsplit_once(", ") {
        if let Some((done, rest)) = head.split_once(" of ") {
            let (total, phase) = match rest.strip_suffix(" in the library") {
                Some(t) => (t, Phase::Library),
                None => (rest, Phase::Pipelines),
            };
            if let (Some(done), Some(total), Some(secs)) = (num(done), num(total), secs(time)) {
                return Some(Line::Step { phase, done, total, secs });
            }
        }
    }
    // "88616 pipelines known, 0 made before (…), 0 bad; 88616 to make, 13 processes"
    if l.contains(" pipelines known, ") {
        let to_make = l.rsplit_once("; ")?.1.split_once(" to make")?.0;
        return Some(Line::Begins { phase: Phase::Pipelines, total: num(to_make)? });
    }
    // "into the pipeline library: 3000 pipelines (loading and slow ones), 8 threads"
    if let Some(rest) = l.strip_prefix("into the pipeline library: ") {
        return Some(Line::Begins { phase: Phase::Library, total: num(rest.split_once(' ')?.0)? });
    }
    // "1000 shaders in the cache, 12 s" (and the summary with "do not translate")
    if let Some((n, _)) = l.split_once(" shaders in the cache") {
        return Some(Line::Shaders { done: num(n)? });
    }
    None
}

/// The preparation's state, fed every line of the job's output.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub phase: Option<Phase>,
    pub done: u64,
    /// 0: not known (translating shaders, or before the first count).
    pub total: u64,
    secs: f64,
    seen: Option<Instant>,
}

impl Progress {
    pub fn feed(&mut self, line: &str, now: Instant) {
        match parse(line) {
            Some(Line::Shaders { done }) => *self = Progress { phase: Some(Phase::Shaders), done, ..Default::default() },
            Some(Line::Begins { phase, total }) => *self = Progress { phase: Some(phase), total, seen: Some(now), ..Default::default() },
            Some(Line::Step { phase, done, total, secs }) => *self = Progress { phase: Some(phase), done, total, secs, seen: Some(now) },
            None => {}
        }
    }

    /// 0..1 of the current phase, when its size is known.
    pub fn fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.done as f32 / self.total as f32).clamp(0., 1.))
    }

    /// About how long the current phase still takes (None until there is a pace to go by).
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        if self.total == 0 || self.done == 0 || self.secs <= 0. {
            return None;
        }
        let left = self.total.saturating_sub(self.done) as f64 * self.secs / self.done as f64;
        let since = self.seen.map_or(0., |t| now.saturating_duration_since(t).as_secs_f64());
        Some(Duration::from_secs_f64((left - since).max(0.)))
    }

    /// "Pipelines: 12.000 de 88.616 (14%) · faltam cerca de 1 h 10 min", or None before anything
    /// was read.
    pub fn text(&self, now: Instant) -> Option<String> {
        let phase = self.phase?;
        if self.total == 0 {
            return Some(if self.done > 0 { tf!("{}: {} traduzidos", "{}: {} translated", phase.label(), thousands(self.done)) } else { phase.label().to_string() });
        }
        let pct = (self.fraction().unwrap_or(0.) * 100.).floor();
        let count = tf!("{}: {} de {} ({pct:.0}%)", "{}: {} of {} ({pct:.0}%)", phase.label(), thousands(self.done), thousands(self.total));
        Some(match self.remaining(now) {
            Some(d) => format!("{count} · {}", eta(d)),
            None => format!("{count} · {}", t!("calculando o tempo…", "working out the time…")),
        })
    }
}

/// 88616 -> "88.616" (pt-BR) / "88,616" (en).
pub fn thousands(n: u64) -> String {
    let sep = if crate::i18n::en() { ',' } else { '.' };
    let s = n.to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// A rough remaining time: whole minutes, hours past 60 min.
pub fn eta(d: Duration) -> String {
    let m = (d.as_secs() + 59) / 60;
    match m {
        0 | 1 => t!("falta menos de 1 min", "less than a minute left").to_string(),
        m if m < 60 => tf!("faltam cerca de {m} min", "about {m} min left"),
        m => tf!("faltam cerca de {} h {:02} min", "about {} h {:02} min left", m / 60, m % 60),
    }
}

/// The same, short, for a chip: "≈ 1 h 10 min", "≈ 12 min", "< 1 min".
pub fn eta_short(d: Duration) -> String {
    let m = (d.as_secs() + 59) / 60;
    match m {
        0 | 1 => "< 1 min".into(),
        m if m < 60 => format!("≈ {m} min"),
        m => format!("≈ {} h {:02} min", m / 60, m % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_victory_prints() {
        assert_eq!(parse("1000 shaders in the cache, 12 s"), Some(Line::Shaders { done: 1000 }));
        assert_eq!(parse("25760 shaders in the cache, 225 do not translate, 91 s"), Some(Line::Shaders { done: 25760 }));
        assert_eq!(
            parse("88616 pipelines known, 0 made before (840d1ad3084f76b8, on NVIDIA GeForce RTX 4060), 0 bad; 88616 to make, 13 processes"),
            Some(Line::Begins { phase: Phase::Pipelines, total: 88616 })
        );
        assert_eq!(parse("12000 of 88616, 540 s"), Some(Line::Step { phase: Phase::Pipelines, done: 12000, total: 88616, secs: 540. }));
        assert_eq!(parse("into the pipeline library: 3000 pipelines (loading and slow ones), 8 threads"), Some(Line::Begins { phase: Phase::Library, total: 3000 }));
        assert_eq!(parse("500 of 3000 in the library, 20 s"), Some(Line::Step { phase: Phase::Library, done: 500, total: 3000, secs: 20. }));
        // the rest of the output says nothing about progress
        for other in [
            "      1  converter shader.dxil v1: GFX10 code at 0x1d70: a descriptor read only as data is not supported  (e.g. 002e93a6cc2aa355)",
            "pipeline 42 abcdef: refused",
            "88616 made in 3600 s (0 have no host pipeline, 0 ended their process); ms each: median 30.0",
            "",
        ] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn the_estimate_follows_the_pace_and_the_clock() {
        let t0 = Instant::now();
        let mut p = Progress::default();
        p.feed("25760 shaders in the cache, 225 do not translate, 91 s", t0);
        assert_eq!((p.phase, p.fraction(), p.remaining(t0)), (Some(Phase::Shaders), None, None), "no total while translating");
        p.feed("88616 pipelines known, 0 made before (x, on y), 0 bad; 88616 to make, 13 processes", t0);
        assert_eq!((p.phase, p.fraction(), p.remaining(t0)), (Some(Phase::Pipelines), Some(0.), None), "a size but no pace yet");
        // 1000 in 100 s: 87616 left at 10 a second
        p.feed("1000 of 88616, 100 s", t0);
        assert_eq!(p.remaining(t0).map(|d| d.as_secs()), Some(8761));
        // 60 s after that line, a minute less
        assert_eq!(p.remaining(t0 + Duration::from_secs(60)).map(|d| d.as_secs()), Some(8701));
        // never below zero
        assert_eq!(p.remaining(t0 + Duration::from_secs(100_000)), Some(Duration::ZERO));
        p.feed("88616 of 88616, 8900 s", t0);
        assert_eq!(p.remaining(t0), Some(Duration::ZERO));
        assert_eq!(p.fraction(), Some(1.));
    }

    #[test]
    fn numbers_and_times_for_people() {
        assert_eq!(thousands(88616).len(), 6);
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_234_567).chars().filter(|c| !c.is_ascii_digit()).count(), 2);
        assert!(eta(Duration::from_secs(30)).contains('1'));
        assert!(eta(Duration::from_secs(12 * 60)).contains("12"));
        assert!(eta(Duration::from_secs(2 * 3600 + 5 * 60)).contains("2 h 05"));
    }
}
