//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        let min_lod = finite_lod(self.min_lod, 0.0);
        // Without a mip filter the console clamps sampling to `min_lod`.
        let max_lod = if self.mip == 0 {
            min_lod
        } else {
            finite_lod(self.max_lod, min_lod).max(min_lod)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: address_mode(self.address[0]),
            AddressV: address_mode(self.address[1]),
            AddressW: address_mode(self.address[2]),
            MipLODBias: if self.bias.is_nan() {
                0.0
            } else {
                self.bias
                    .clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
            },
            MaxAnisotropy: if aniso {
                self.anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: if reduction == 1 {
                D3D12_COMPARISON_FUNC(self.compare as i32)
            } else {
                D3D12_COMPARISON_FUNC_NEVER
            },
            BorderColor: self.border,
            MinLOD: min_lod,
            MaxLOD: max_lod,
        }
    }
}

/// Maps a console address mode (`1..=5`) to host D3D12, falling back to `CLAMP`.
fn address_mode(mode: u32) -> D3D12_TEXTURE_ADDRESS_MODE {
    match mode {
        1..=5 => D3D12_TEXTURE_ADDRESS_MODE(mode as i32),
        _ => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
    }
}

/// Sanitizes an LOD bound for D3D12, substituting `fallback` for `NaN` and clamping infinities.
fn finite_lod(value: f32, fallback: f32) -> f32 {
    if value.is_nan() {
        fallback
    } else {
        value.clamp(-D3D12_FLOAT32_MAX, D3D12_FLOAT32_MAX)
    }
}

/// `VICTORY_ANISOTROPY=<1..16>` (unset: the title's own filtering): the
/// anisotropic filtering of the title's samplers, as a PC game's "anisotropic
/// filter" setting. Samplers that already filter anisotropically get that
/// many samples (`MaxAnisotropy`); trilinear ones (linear minification,
/// magnification and mips) become anisotropic with it. Point samplers,
/// bilinear ones without mips (screen-space passes) and comparison, minimum
/// and maximum samplers (shadows, depth reductions) are left as the title
/// made them. Applies to descriptor samplers and to the static samplers of
/// translated shaders. Other values are ignored (said once).
pub(crate) fn anisotropy() -> Option<u32> {
    static LEVEL: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *LEVEL.get_or_init(|| {
        let spec = std::env::var("VICTORY_ANISOTROPY").ok()?;
        let level = parse_anisotropy(&spec);
        match level {
            Some(n) => tracing::info!(n, "anisotropic filtering of the title's samplers (VICTORY_ANISOTROPY)"),
            None => tracing::warn!(spec, "VICTORY_ANISOTROPY: expected 1 to 16; the title's filtering kept"),
        }
        level
    })
}

/// `"8"` → 8; outside 1..=16 or not a number → `None`.
fn parse_anisotropy(spec: &str) -> Option<u32> {
    spec.trim().parse::<u32>().ok().filter(|n| (1..=16).contains(n))
}

/// A host filter (`D3D12_FILTER` bits) and its anisotropy with
/// `VICTORY_ANISOTROPY`'s level (`level`, None: unchanged).
pub(crate) fn with_anisotropy(filter: u32, max_anisotropy: u32, level: Option<u32>) -> (u32, u32) {
    // Bits: mip linear 0x1, magnification linear 0x4, minification linear
    // 0x10, anisotropic 0x40, reduction 0x180 (0 filtering, 1 comparison,
    // 2 minimum, 3 maximum).
    const TRILINEAR: u32 = 0x15;
    const ANISOTROPIC: u32 = 0x55;
    const ANISOTROPIC_MIP_POINT: u32 = 0x54;
    let Some(n) = level else { return (filter, max_anisotropy) };
    if filter & 0x180 != 0 {
        return (filter, max_anisotropy);
    }
    match filter & 0x7f {
        ANISOTROPIC | ANISOTROPIC_MIP_POINT => (filter, n),
        TRILINEAR => (filter & !0x7f | ANISOTROPIC, n),
        _ => (filter, max_anisotropy),
    }
}

/// [`with_anisotropy`] on a descriptor sampler, at the level asked for.
pub(crate) fn anisotropic(mut desc: D3D12_SAMPLER_DESC) -> D3D12_SAMPLER_DESC {
    let (filter, max) = with_anisotropy(desc.Filter.0 as u32, desc.MaxAnisotropy, anisotropy());
    desc.Filter = D3D12_FILTER(filter as i32);
    desc.MaxAnisotropy = max;
    desc
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: f(11),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_descriptions_decode() {
        let mut w = [0u32; 27];
        w[1] = 1; // bilinear magnification
        w[2] = 0; // point minification
        w[3] = 2; // linear mips
        w[6..9].copy_from_slice(&[3, 3, 3]);
        w[10] = 1000.0f32.to_bits();
        let d = console(&w);
        assert_eq!(d.Filter.0, 0x5, "min point, mag and mip linear");
        assert_eq!(d.AddressW, D3D12_TEXTURE_ADDRESS_MODE_CLAMP);
        assert_eq!(d.MaxLOD, 1000.0);
        // A less-or-equal test makes a comparison sampler; never does not.
        w[16] = 4;
        assert_eq!(console(&w).Filter.0, 0x85);
        assert_eq!(console(&w).ComparisonFunc, D3D12_COMPARISON_FUNC_LESS_EQUAL);
        w[16] = 1;
        assert_eq!(console(&w).Filter.0, 0x5);
    }

    #[test]
    fn anisotropy_level_parses() {
        assert_eq!(parse_anisotropy("8"), Some(8));
        assert_eq!(parse_anisotropy(" 16 "), Some(16));
        assert_eq!(parse_anisotropy("1"), Some(1));
        for bad in ["0", "17", "-4", "x8", "", "4.5"] {
            assert_eq!(parse_anisotropy(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn anisotropy_reaches_filtering_samplers_only() {
        let at = |filter: u32, max: u32| with_anisotropy(filter, max, Some(16));
        // unset: nothing changes
        assert_eq!(with_anisotropy(0x15, 1, None), (0x15, 1));
        assert_eq!(with_anisotropy(0x55, 4, None), (0x55, 4));
        // anisotropic already: the level, filter kept (also the point-mip form)
        assert_eq!(at(0x55, 4), (0x55, 16));
        assert_eq!(at(0x54, 2), (0x54, 16));
        // trilinear becomes anisotropic
        assert_eq!(at(0x15, 1), (0x55, 16));
        assert_eq!(with_anisotropy(0x15, 1, Some(2)), (0x55, 2));
        // point, bilinear without linear mips, mixed point/linear: left alone
        for f in [0x00, 0x01, 0x04, 0x05, 0x10, 0x11, 0x14] {
            assert_eq!(at(f, 1), (f, 1), "filter {f:#x}");
        }
        // comparison (0x80), minimum (0x100), maximum (0x180): left alone
        for f in [0x95, 0xd5, 0x115, 0x155, 0x195, 0x1d5, 0x80] {
            assert_eq!(at(f, 3), (f, 3), "filter {f:#x}");
        }
    }

    #[test]
    fn console_descriptions_take_the_level() {
        let mut w = [0u32; 27];
        w[1] = 1;
        w[2] = 1;
        w[3] = 2; // trilinear
        w[10] = 1000.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.Filter.0, d.MaxAnisotropy), (0x15, 1));
        assert_eq!(with_anisotropy(d.Filter.0 as u32, d.MaxAnisotropy, Some(8)), (0x55, 8));
        w[16] = 4; // a comparison sampler
        let d = console(&w);
        assert_eq!(with_anisotropy(d.Filter.0 as u32, d.MaxAnisotropy, Some(8)), (0x95, 1));
    }

    #[test]
    fn mip_none_clamps_to_min_lod_and_inverted_lod_range_clamps() {
        let mut w = [0u32; 27];
        w[3] = 0; // mip none
        w[9] = 3.0f32.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (3.0, 3.0));

        w[9] = f32::NAN.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (0.0, 0.0));

        w[9] = f32::INFINITY.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (D3D12_FLOAT32_MAX, D3D12_FLOAT32_MAX));

        w[3] = 2; // linear mips
        w[9] = 4.0f32.to_bits();
        w[10] = 1.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (4.0, 4.0));

        w[9] = f32::NAN.to_bits();
        w[10] = f32::INFINITY.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (0.0, D3D12_FLOAT32_MAX));

        w[9] = 2.5f32.to_bits();
        w[10] = f32::NAN.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (2.5, 2.5));

        w[9] = f32::NEG_INFINITY.to_bits();
        w[10] = f32::NEG_INFINITY.to_bits();
        let d = console(&w);
        assert_eq!(
            (d.MinLOD, d.MaxLOD),
            (-D3D12_FLOAT32_MAX, -D3D12_FLOAT32_MAX)
        );
    }

    #[test]
    fn bias_address_and_comparison_stay_in_host_bounds() {
        let mut w = [0u32; 27];
        w[6..9].copy_from_slice(&[0, 6, 3]);
        w[11] = 24.0f32.to_bits();
        w[16] = 99;
        let d = console(&w);
        assert_eq!(d.MipLODBias, D3D12_MIP_LOD_BIAS_MAX);
        assert_eq!(
            [d.AddressU, d.AddressV, d.AddressW],
            [D3D12_TEXTURE_ADDRESS_MODE_CLAMP; 3]
        );
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_NEVER);

        w[11] = (-24.0f32).to_bits();
        w[5] = 1; // minimum reduction
        w[16] = 4; // less-or-equal, ignored when reduction != 1
        let d = console(&w);
        assert_eq!(d.MipLODBias, D3D12_MIP_LOD_BIAS_MIN);
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_NEVER);

        w[11] = f32::NAN.to_bits();
        w[5] = 0; // plain mode, reduction == 1 from compare == 4
        w[6..9].copy_from_slice(&[1, 4, 5]);
        w[16] = 4;
        let d = console(&w);
        assert_eq!(d.MipLODBias, 0.0);
        assert_eq!(
            [d.AddressU, d.AddressV, d.AddressW],
            [
                D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                D3D12_TEXTURE_ADDRESS_MODE_BORDER,
                D3D12_TEXTURE_ADDRESS_MODE_MIRROR_ONCE,
            ]
        );
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_LESS_EQUAL);
    }
}
