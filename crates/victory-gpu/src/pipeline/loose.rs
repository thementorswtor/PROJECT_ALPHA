//! Compute programs handed over as loose parts (device method 0x218,
//! `DeserializeComputePipelineStateX`), put into a shader container the
//! translator reads as it reads the FidelityFX upscaler's `ACCC` parts
//! (`victory_shader::native::fspx_program`).
//!
//! Upstream keeps this in the shader crate (`victory_shader::loose_compute`,
//! `loose_metadata`, 101Leafy, commit 9a02d21de); here it is in the GPU crate
//! so the translator's source, and with it the shader cache key, stays as it
//! is. The container it builds is checked by the translator's own reader.

/// The FSPX layout `victory_shader::native` reads (its private constants).
const FSPX_VERSION: u32 = 1;
const FSPX_HEADER: usize = 0x10;
const FSPX_PACKET: u32 = 0;
const FSPX_CODE: u32 = 6;
const FSPX_METADATA: u32 = 7;
const FSPX_RECORDS: usize = 0x18;
const FSPX_RECORD: usize = 32;
const PACKET_THREADS: usize = 0x0c;
const PACKET_RSRC2: usize = 0x18;

fn u16_at(data: &[u8], at: usize) -> Result<u16, &'static str> {
    data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or("truncated")
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, &'static str> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or("truncated")
}

/// Program metadata handed over on its own, outside a container (device
/// methods 0x1c8 and 0x218). The records are FSPX kind 7's; the header is
/// shorter, as observed in one title:
///
/// ```text
/// version 2  u32 2, u32 size - 0xc, u32 code dwords, u8 0x40, u8 first
///            user-data dword, u8 count of 0x41 records, u8 0; records
///            from +0x10 (graphics stages)
/// version 3  u32 3, u32 size - 0x14, u32 code dwords (0 seen), u32 0,
///            16 bytes not decoded, u32 x6 not decoded; records from +0x38
///            (the compute stage)
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LooseMetadata {
    pub(crate) version: u32,
    /// 0 when the metadata does not say.
    pub(crate) code_dwords: u32,
    /// Records of resources the code reads (tag 0x41), before the last.
    pub(crate) resources: usize,
    /// Where the records start.
    records: usize,
}

pub(crate) fn loose_metadata(meta: &[u8]) -> Result<LooseMetadata, &'static str> {
    let version = u32_at(meta, 0)?;
    let (head, from) = match version {
        2 => (0xc, 0x10),
        3 => (0x14, 0x38),
        _ => return Err("unknown loose metadata version"),
    };
    if u32_at(meta, 4)? as usize + head != meta.len() {
        return Err("loose metadata size disagrees");
    }
    let mut resources = 0;
    for e in meta.get(from..).unwrap_or(&[]).as_chunks::<FSPX_RECORD>().0 {
        match e[0] {
            0x41 => resources += 1,
            0x42 => {}
            0x43 => break,
            _ => return Err("unknown loose metadata record"),
        }
    }
    Ok(LooseMetadata { version, code_dwords: u32_at(meta, 8)?, resources, records: from })
}

/// A container holding a compute program handed over as loose parts: the
/// pipeline registers (FSPX kind 0's 0x1c bytes), the code, and the program
/// metadata ([`loose_metadata`]). The parts go into an `ACCC` part as the
/// FSPX layout `victory_shader::native::fspx_program` reads, so the program
/// takes the path a container's does. Refused unless the registers name a
/// thread group of at most 1024 threads and the SGPRs it starts with, since
/// a guessed one would run the code wrong.
pub(crate) fn loose_compute(packet: &[u8], code: &[u8], meta: &[u8]) -> Result<Vec<u8>, String> {
    if packet.len() != 0x1c {
        return Err("loose pipeline registers of an unknown size".into());
    }
    let threads: u32 = (0..3).map(|i| u16_at(packet, PACKET_THREADS + 2 * i).map(u32::from)).product::<Result<u32, _>>()?;
    if threads == 0 || threads > 1024 || u32_at(packet, PACKET_RSRC2)? == 0 {
        return Err("loose pipeline registers without a thread group".into());
    }
    let m = loose_metadata(meta)?;
    // Code blobs are padded with s_code_end to 0x40 bytes.
    let dwords = match m.code_dwords {
        0 => code.len() / 4,
        n => n as usize,
    };
    let code = code.get(..dwords * 4).ok_or("loose code shorter than its metadata")?;
    let records = &meta[m.records..];
    let mut kind7 = Vec::with_capacity(FSPX_RECORDS + records.len());
    kind7.extend(0x403u32.to_le_bytes());
    kind7.extend(((FSPX_RECORDS + records.len() - 0x14) as u32).to_le_bytes());
    kind7.extend((dwords as u32).to_le_bytes());
    kind7.extend([0; 8]);
    kind7.extend([0x40, 0, 0, 0]);
    kind7.extend(records);
    let parts: [(u32, &[u8]); 3] = [(FSPX_PACKET, packet), (FSPX_CODE, code), (FSPX_METADATA, &kind7)];
    let mut fspx = Vec::new();
    fspx.extend(b"FSPX");
    fspx.extend(FSPX_VERSION.to_le_bytes());
    fspx.extend((parts.len() as u32).to_le_bytes());
    fspx.extend([0; 4]);
    let mut offset = FSPX_HEADER + 16 * parts.len();
    for (kind, data) in parts {
        for v in [kind, offset as u32, data.len() as u32, 0] {
            fspx.extend(v.to_le_bytes());
        }
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in parts {
        fspx.extend(data);
        fspx.resize(fspx.len().next_multiple_of(4), 0);
    }
    let size = fspx.len() as u32;
    fspx[12..16].copy_from_slice(&size.to_le_bytes());
    victory_shader::native::fspx_program(&fspx).map_err(|e| e.to_string())?;
    Ok(super::accc_container(&fspx))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 32-byte metadata record.
    #[allow(clippy::too_many_arguments)]
    fn record(tag: u8, kind: u8, root: u8, offset: u32, register: u32, dwords: u8, user: u8, slot: u8) -> [u8; 32] {
        let mut r = [0u8; 32];
        r[0] = tag;
        r[4] = kind;
        r[5] = root;
        r[8..12].copy_from_slice(&offset.to_le_bytes());
        r[12..16].copy_from_slice(&register.to_le_bytes());
        r[16..20].copy_from_slice(&4u32.to_le_bytes());
        r[20] = dwords;
        r[21] = user;
        r[22] = slot;
        r[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        r
    }

    /// Version 3 metadata shaped as the title's: an SRV table, a UAV table,
    /// a declaration, the hash.
    fn loose_v3() -> Vec<u8> {
        let mut m = vec![0u8; 0x38];
        m[0] = 3;
        m.extend(record(0x41, 0, 3, 0, 266, 8, 4, 0));
        m.extend(record(0x41, 3, 3, 8, 25, 8, 4, 0));
        m.extend(record(0x42, 0, 0, 0, 266, 0, 0, 0));
        m.extend(record(0x43, 0, 0, 0, 0, 0, 0, 0));
        let size = (m.len() - 0x14) as u32;
        m[4..8].copy_from_slice(&size.to_le_bytes());
        m
    }

    fn packet(threads: [u16; 3], rsrc2: u32) -> Vec<u8> {
        let mut p = vec![0u8; 0x1c];
        for (i, t) in threads.iter().enumerate() {
            p[PACKET_THREADS + 2 * i..][..2].copy_from_slice(&t.to_le_bytes());
        }
        p[0x14..][..4].copy_from_slice(&0x402c_0345u32.to_le_bytes());
        p[PACKET_RSRC2..][..4].copy_from_slice(&rsrc2.to_le_bytes());
        p
    }

    #[test]
    fn loose_metadata_reads_both_versions() {
        let m = loose_metadata(&loose_v3()).unwrap();
        assert_eq!((m.version, m.code_dwords, m.resources), (3, 0, 2));
        let mut v2 = vec![2, 0, 0, 0, 0, 0, 0, 0, 0x66, 0, 0, 0, 0x40, 8, 1, 0];
        v2.extend(record(0x41, 2, 3, 0x10, 2, 4, 8, 2));
        v2.extend(record(0x43, 0, 0, 0, 0, 0, 0, 0));
        let size = (v2.len() - 0xc) as u32;
        v2[4..8].copy_from_slice(&size.to_le_bytes());
        let m = loose_metadata(&v2).unwrap();
        assert_eq!((m.version, m.code_dwords, m.resources), (2, 0x66, 1));
        v2.push(0);
        assert!(loose_metadata(&v2).is_err());
    }

    #[test]
    fn loose_compute_parts_make_a_container() {
        let mut code = vec![0u8; 0x40];
        code[0x3c..].copy_from_slice(&0xbf81_0000u32.to_le_bytes());
        let c = loose_compute(&packet([8, 8, 1], 0x8c), &code, &loose_v3()).unwrap();
        let c = victory_shader::Container::parse(&c).unwrap();
        let p = victory_shader::native_programs(c.part(victory_shader::FourCC::ACCC).unwrap().data).unwrap().remove(0);
        assert_eq!(p.stage, victory_shader::HwStage::Cs);
        assert_eq!(p.code, code);
        match &p.io {
            victory_shader::native::StageIo::Cs(cs) => {
                assert_eq!(cs.threads, [8, 8, 1]);
                assert_eq!(cs.rsrc2, 0x8c);
            }
            other => panic!("not a compute program: {other:?}"),
        }
        assert_eq!(p.used.len(), 2);
        // The registers as read back after the title reused them: no thread
        // group, no RSRC2.
        assert!(loose_compute(&packet([0x49ef, 0, 1], 0), &code, &loose_v3()).is_err());
        assert!(loose_compute(&packet([64, 32, 1], 0x8c), &code, &loose_v3()).is_err());
    }
}
