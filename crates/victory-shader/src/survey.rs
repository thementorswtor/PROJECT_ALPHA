//! What a container's program does, in a few numbers, for sorting the
//! title's pipelines by effect (`victory pipelines`): the entry point's name
//! as `PSV0` gives it, and from the console code the kinds of memory access,
//! the dimensions of the images it reads, loops and render-target exports.
//!
//! Nothing here translates: it reads what [`crate::native_programs`] and
//! [`crate::gfx10::decode`] give, and never fails (a part it cannot read
//! leaves its numbers at zero).

use crate::gfx10::{self, Encoding, Fields};
use crate::native::StageIo;
use crate::{Container, FourCC, native_programs};

/// What a container's programs do (summed over its native programs).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traits {
    /// The entry point's name (`PSV0` runtime info 3 and up).
    pub entry: Option<String>,
    /// Native programs in the container.
    pub programs: usize,
    /// Instructions decoded.
    pub instructions: usize,
    /// Any program runs 64 lanes a wave.
    pub wave64: bool,
    /// The most VGPRs a program uses.
    pub vgprs: u16,
    /// A compute program's thread group (`numthreads`).
    pub threads: Option<[u32; 3]>,
    /// Image reads with a sampler (`image_sample*`, `image_gather4*`).
    pub samples: usize,
    /// Image reads without one (`image_load*`).
    pub image_loads: usize,
    /// Image writes and atomics (`image_store*`, `image_atomic*`).
    pub image_writes: usize,
    /// Buffer and global-memory writes and atomics.
    pub buffer_writes: usize,
    /// Image instructions by dimension: 1D 2D 3D CUBE 1D_ARRAY 2D_ARRAY
    /// 2D_MSAA 2D_MSAA_ARRAY.
    pub dims: [usize; 8],
    /// Branches back to an earlier instruction (loops, ray marches).
    pub loops: usize,
    /// Instructions on the group's shared memory (`ds_*`).
    pub lds: usize,
    /// Render targets a pixel program exports to (bit n: `mrt<n>`).
    pub mrt: u8,
    /// A pixel program exports depth (`mrtz`), or says it does.
    pub depth_export: bool,
    /// A pixel program can discard pixels (`DB_SHADER_CONTROL.KILL_ENABLE`).
    pub kills: bool,
}

impl Traits {
    /// Image instructions on 3D images.
    pub fn volume(&self) -> usize {
        self.dims[2]
    }

    /// Short words for what stands out, e.g. `3d loop lds rw`.
    pub fn tags(&self) -> Vec<&'static str> {
        let mut tags = Vec::new();
        if self.volume() > 0 {
            tags.push("3d");
        }
        if self.dims[3] > 0 {
            tags.push("cube");
        }
        if self.dims[5] > 0 {
            tags.push("array");
        }
        if self.dims[6] + self.dims[7] > 0 {
            tags.push("msaa");
        }
        if self.loops > 0 {
            tags.push("loop");
        }
        if self.lds > 0 {
            tags.push("lds");
        }
        if self.image_writes + self.buffer_writes > 0 {
            tags.push("writes");
        }
        if self.depth_export {
            tags.push("depth-out");
        }
        if self.kills {
            tags.push("discard");
        }
        tags
    }
}

/// `DB_SHADER_CONTROL` bits: Z_EXPORT_ENABLE and KILL_ENABLE.
const Z_EXPORT: u32 = 1;
const KILL: u32 = 1 << 6;

/// What the container's programs do. Unreadable parts count as nothing.
pub fn traits(container: &[u8]) -> Traits {
    let mut t = Traits::default();
    let Ok(c) = Container::parse(container) else {
        return t;
    };
    t.entry = c.part(FourCC::PSV0).and_then(|p| entry_name(p.data));
    let Some(part) = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC)) else {
        return t;
    };
    let Ok(programs) = native_programs(part.data) else {
        return t;
    };
    for n in &programs {
        t.programs += 1;
        t.wave64 |= n.wave64;
        t.vgprs = t.vgprs.max(n.vgprs);
        match &n.io {
            StageIo::Cs(io) => t.threads = Some(io.threads),
            StageIo::Ps {
                db_shader_control, ..
            } => {
                t.depth_export |= db_shader_control & Z_EXPORT != 0;
                t.kills |= db_shader_control & KILL != 0;
            }
            _ => {}
        }
        code_traits(&n.code, n.wave64, &mut t);
    }
    t
}

/// Adds what the GFX10 `code` does to `t`.
pub fn code_traits(code: &[u8], wave64: bool, t: &mut Traits) {
    let Ok(list) = gfx10::decode(code) else {
        return;
    };
    t.instructions += list.len();
    for i in &list {
        let Some(name) = i.name() else { continue };
        match i.encoding {
            Encoding::Sopp if name == "s_branch" || name.starts_with("s_cbranch_") => {
                // A signed offset in dwords from the next instruction.
                let offset = (i.words[0] & 0xFFFF) as u16 as i16;
                if offset < 0 {
                    t.loops += 1;
                }
            }
            Encoding::Mimg => {
                if let Fields::Image { dim, .. } = i.fields(wave64) {
                    t.dims[usize::from(dim & 7)] += 1;
                }
                if name.starts_with("image_sample") || name.starts_with("image_gather4") {
                    t.samples += 1;
                } else if name.starts_with("image_load") {
                    t.image_loads += 1;
                } else if name.starts_with("image_store") || name.starts_with("image_atomic") {
                    t.image_writes += 1;
                }
            }
            Encoding::Mubuf | Encoding::Mtbuf | Encoding::Global | Encoding::Flat
                if name.contains("_store") || name.contains("_atomic") =>
            {
                t.buffer_writes += 1;
            }
            Encoding::Ds => t.lds += 1,
            Encoding::Exp => {
                if let Fields::Exp { target, .. } = i.fields(wave64) {
                    match target {
                        0..=7 => t.mrt |= 1 << target,
                        8 => t.depth_export = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// The entry point's name in a `PSV0` part: runtime info of 52 bytes or
/// more (version 3) holds its offset in the string table at byte 48.
pub fn entry_name(psv: &[u8]) -> Option<String> {
    let u32_at =
        |at: usize| Some(u32::from_le_bytes(psv.get(at..at + 4)?.try_into().ok()?) as usize);
    let info = u32_at(0)?;
    if info < 52 {
        return None;
    }
    let name_at = u32_at(4 + 48)?;
    let mut at = 4 + info;
    let resources = u32_at(at)?;
    at += 4;
    if resources > 0 {
        let size = u32_at(at)?;
        at += 4 + resources.checked_mul(size)?;
    }
    let strings = u32_at(at)?;
    let table = psv.get(at + 4..at + 4 + strings)?;
    let name = table.get(name_at..)?;
    let end = name.iter().position(|&b| b == 0)?;
    let name = std::str::from_utf8(&name[..end]).ok()?;
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `PSV0` part with runtime info of `info` bytes, `resources` bindings
    /// of 24 bytes, and `name` at offset 1 of its string table.
    fn psv(info: usize, resources: u32, name: &str) -> Vec<u8> {
        let mut p = (info as u32).to_le_bytes().to_vec();
        let mut runtime = vec![0u8; info];
        if info >= 52 {
            runtime[48..52].copy_from_slice(&1u32.to_le_bytes());
        }
        p.extend(runtime);
        p.extend(resources.to_le_bytes());
        if resources > 0 {
            p.extend(24u32.to_le_bytes());
            p.extend(vec![7u8; 24 * resources as usize]);
        }
        let mut strings = vec![0u8];
        strings.extend(name.as_bytes());
        strings.push(0);
        while strings.len() % 4 != 0 {
            strings.push(0);
        }
        p.extend((strings.len() as u32).to_le_bytes());
        p.extend(strings);
        p
    }

    #[test]
    fn the_entry_point_is_read_from_the_string_table() {
        assert_eq!(
            entry_name(&psv(52, 0, "CS_Example_Wrapped")).as_deref(),
            Some("CS_Example_Wrapped")
        );
        assert_eq!(
            entry_name(&psv(52, 2, "PS_Other")).as_deref(),
            Some("PS_Other")
        );
        // Runtime info 2 has no entry point; a torn part has nothing.
        assert_eq!(entry_name(&psv(48, 0, "PS_Other")), None);
        let whole = psv(52, 1, "VS_Third");
        assert_eq!(entry_name(&whole[..whole.len() - 12]), None);
        assert_eq!(entry_name(&[]), None);
    }

    #[test]
    fn a_container_without_native_code_has_its_name_and_nothing_else() {
        let bytes = crate::dxbc::build(&[(FourCC::PSV0, &psv(52, 0, "PS_Fullscreen"))]);
        let t = traits(&bytes);
        assert_eq!(t.entry.as_deref(), Some("PS_Fullscreen"));
        assert_eq!(t.programs, 0);
        assert!(t.tags().is_empty());
        assert_eq!(traits(b"not a container"), Traits::default());
    }

    /// SOPP words: `s_nop 0`, `s_cbranch_scc0` back to the start, a forward
    /// `s_branch` over one instruction, `s_endpgm`.
    #[test]
    fn backward_branches_count_as_loops() {
        let words: [u32; 5] = [
            0xBF80_0000,
            0xBF84_FFFE,
            0xBF82_0001,
            0xBF80_0000,
            0xBF81_0000,
        ];
        let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut t = Traits::default();
        code_traits(&code, false, &mut t);
        assert_eq!(t.loops, 1);
        assert!(t.instructions >= 4);
        assert_eq!(t.tags(), ["loop"]);
    }
}
