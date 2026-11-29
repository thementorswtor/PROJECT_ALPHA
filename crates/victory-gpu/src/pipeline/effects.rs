//! Effects that can be turned off while the title runs, from an effects map
//! made on the user's PC (`victory pipelines --map <file>`; nothing of it is
//! in this repository): `VICTORY_EFFECTS_MAP=<file>` names it and
//! `VICTORY_EFFECTS_OFF=<effect>[,..]` the effects off at the start.
//!
//! The map's lines are `effect<TAB>shader hash<TAB>...` (anything after the
//! hash is for people). Each effect gets a bit; a pipeline made with a shader
//! of the map carries the bits of its effects ([`bits`]), and a draw or
//! dispatch with it is left out while one of them is off ([`off_now`]), as
//! `VICTORY_LEAVE_OUT` leaves one out for the whole run. The pipelines are
//! made all the same, so an effect turned on again ([`set_off`]: the F1
//! menu's, later) draws at once. Up to 64 effects; more lines are ignored.
//!
//! What leaving an effect out does to the picture is in
//! docs/effects-candidates.md: a pass that adds its light onto the picture
//! goes away cleanly; one whose output another pass reads leaves that output
//! as it was (stale), which is why effects are tried with
//! scripts/effects-ab.ps1 before any is offered.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// The effects of a map, by name and bit, and its shaders' bits by hash.
#[derive(Debug, Default)]
pub(crate) struct Map {
    names: Vec<String>,
    shaders: HashMap<String, u64>,
}

impl Map {
    /// The map in `text` (see the module's description).
    pub(crate) fn parse(text: &str) -> Map {
        let mut map = Map::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut fields = line.split('\t');
            let (Some(effect), Some(hash)) = (fields.next(), fields.next()) else {
                continue;
            };
            let hash = hash.trim().to_ascii_lowercase();
            if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            let effect = effect.trim();
            let bit = match map.names.iter().position(|n| n == effect) {
                Some(bit) => bit,
                None if map.names.len() < 64 => {
                    map.names.push(effect.to_owned());
                    map.names.len() - 1
                }
                None => continue,
            };
            *map.shaders.entry(hash).or_default() |= 1 << bit;
        }
        map
    }

    /// The bits of the effects whose shaders are among `hashes`.
    pub(crate) fn bits<'a>(&self, hashes: impl IntoIterator<Item = &'a str>) -> u64 {
        hashes
            .into_iter()
            .filter_map(|h| self.shaders.get(h))
            .fold(0, |all, b| all | b)
    }

    /// The bit of `effect`, if the map has it.
    pub(crate) fn bit(&self, effect: &str) -> Option<u64> {
        self.names.iter().position(|n| n == effect).map(|b| 1 << b)
    }

    /// The effects' names, by bit.
    pub(crate) fn effects(&self) -> &[String] {
        &self.names
    }
}

/// The map `VICTORY_EFFECTS_MAP` names (empty without one, or unreadable).
pub(crate) fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let Some(file) = std::env::var_os("VICTORY_EFFECTS_MAP").filter(|f| !f.is_empty()) else {
            return Map::default();
        };
        match std::fs::read_to_string(&file) {
            Ok(text) => {
                let map = Map::parse(&text);
                let off = start_off(&map, &std::env::var("VICTORY_EFFECTS_OFF").unwrap_or_default());
                OFF.store(off, Ordering::Relaxed);
                tracing::info!(
                    effects = map.names.len(),
                    shaders = map.shaders.len(),
                    off = ?names_of(&map, off),
                    "effects map (VICTORY_EFFECTS_MAP, VICTORY_EFFECTS_OFF)"
                );
                map
            }
            Err(e) => {
                tracing::warn!(file = %std::path::Path::new(&file).display(), error = %e, "effects map not read");
                Map::default()
            }
        }
    })
}

/// The effects that are off, a bit each.
static OFF: AtomicU64 = AtomicU64::new(0);

/// The bits of the effects `list` names (comma-separated); unknown names
/// are said and ignored.
fn start_off(map: &Map, list: &str) -> u64 {
    list.split(',').map(str::trim).filter(|e| !e.is_empty()).fold(0, |off, e| match map.bit(e) {
        Some(bit) => off | bit,
        None => {
            tracing::warn!(effect = e, known = ?map.effects(), "VICTORY_EFFECTS_OFF names an effect the map does not have");
            off
        }
    })
}

fn names_of(map: &Map, bits: u64) -> Vec<&str> {
    map.names
        .iter()
        .enumerate()
        .filter(|(b, _)| bits >> b & 1 != 0)
        .map(|(_, n)| n.as_str())
        .collect()
}

/// The effect bits of a pipeline made of shaders with these hashes.
pub(crate) fn bits<'a>(hashes: impl IntoIterator<Item = &'a str>) -> u64 {
    let map = map();
    if map.shaders.is_empty() {
        0
    } else {
        map.bits(hashes)
    }
}

/// Whether a pipeline with effect bits `bits` is left out now.
#[inline]
pub(crate) fn off_now(bits: u64) -> bool {
    bits != 0 && OFF.load(Ordering::Relaxed) & bits != 0
}

/// Turns `effect` off or on again; false if the map has no such effect.
/// (For a settings menu; nothing calls it yet.)
#[allow(dead_code)]
pub(crate) fn set_off(effect: &str, off: bool) -> bool {
    let Some(bit) = map().bit(effect) else {
        return false;
    };
    if off {
        OFF.fetch_or(bit, Ordering::Relaxed);
    } else {
        OFF.fetch_and(!bit, Ordering::Relaxed);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# comment\n\
        motion-blur\t51e19585b4753814\tcompute\t1\tCS_Example\t-\n\
        bloom\t93cbd0fbe56c13e3\tcompute\t1\tCS_Other\t-\n\
        motion-blur\tE2074561159AAA87\tpixel\t0\tPS_Example\t-\n\
        \n\
        broken line\n\
        bloom\tnot-a-hash\n\
        bloom\t51e19585b4753814\n";

    #[test]
    fn a_map_gives_each_effect_a_bit_and_each_shader_its_effects() {
        let map = Map::parse(TEXT);
        assert_eq!(map.effects(), ["motion-blur", "bloom"]);
        assert_eq!(map.bit("motion-blur"), Some(1));
        assert_eq!(map.bit("bloom"), Some(2));
        assert_eq!(map.bit("fog"), None);
        // One shader in two effects carries both bits.
        assert_eq!(map.bits(["51e19585b4753814"]), 3);
        assert_eq!(map.bits(["e2074561159aaa87", "0000000000000000"]), 1);
        assert_eq!(map.bits(["0000000000000000"]), 0);
        assert_eq!(start_off(&map, " bloom, fog ,"), 2);
        assert_eq!(names_of(&map, 3), ["motion-blur", "bloom"]);
    }

    #[test]
    fn more_than_64_effects_are_cut_off() {
        let text: String = (0..70).map(|n| format!("e{n}\t{n:016x}\n")).collect();
        let map = Map::parse(&text);
        assert_eq!(map.effects().len(), 64);
        assert_eq!(map.bits([format!("{:016x}", 63).as_str()]), 1 << 63);
        assert_eq!(map.bits([format!("{:016x}", 64).as_str()]), 0);
    }

    #[test]
    fn nothing_is_off_without_bits() {
        assert!(!off_now(0));
    }

    #[test]
    fn a_pipeline_is_left_out_while_one_of_its_effects_is_off() {
        // (The only test that sets OFF; others see it at 0 or ask with 0.)
        OFF.store(0b10, Ordering::Relaxed);
        assert!(off_now(0b10) && off_now(0b11));
        assert!(!off_now(0b01));
        OFF.store(0, Ordering::Relaxed);
        assert!(!off_now(0b10));
        // Without a map there is nothing to turn off.
        assert!(!set_off("bloom", true));
    }
}
