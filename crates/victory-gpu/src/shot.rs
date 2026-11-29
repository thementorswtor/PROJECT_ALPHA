//! Screenshots for players' reports: F8 (the settings menu's key thread, `host::menu`) saves the
//! next presented frame whole as `report\shot-<date>-<time>.png` beside victory.exe, in every
//! build. Also the PNG encoder and the read-back of a texture that the diagnostics' frame
//! capture (`crate::capture`) shares.

use std::path::PathBuf;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// F8, from the settings menu's key thread (`host::menu`): the next presented frame is saved whole
/// as a PNG in `report\` beside victory.exe ([`save_shot`]), for a player's report.
static SHOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Asks for a screenshot of the next presented frame.
pub(crate) fn ask_shot() {
    SHOT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether this frame is the screenshot asked for (the ask is taken).
pub(crate) fn shot_wanted() -> bool {
    SHOT.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// `report\` beside victory.exe, where F8's screenshots go.
fn report_folder() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("report"))
}

/// The pixels of a read-back row as 8-bit RGB: 8-bit RGBA or BGRA, or 10-bit RGB (`R10G10B10A2`).
fn rgb_row(format: DXGI_FORMAT, row: &[u8], width: usize, out: &mut Vec<u8>) {
    for p in row[..width * 4].chunks_exact(4) {
        match format {
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => out.extend([p[2], p[1], p[0]]),
            DXGI_FORMAT_R10G10B10A2_UNORM => {
                let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                out.extend([(v >> 2) as u8, (v >> 12) as u8, (v >> 22) as u8]);
            }
            _ => out.extend_from_slice(&p[..3]),
        }
    }
}

/// Saves a frame read back by [`read_back`] (the copy finished) whole as
/// `report\shot-<date>-<time>.png`: the pixels are taken here, the PNG is made and written on a
/// thread of its own. The file's name, or why not.
pub(crate) fn save_shot(buffer: &ID3D12Resource, footprint: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT) -> Result<String, String> {
    let f = footprint.Footprint;
    if !matches!(
        f.Format,
        DXGI_FORMAT_R8G8B8A8_UNORM
            | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
            | DXGI_FORMAT_B8G8R8A8_UNORM
            | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
            | DXGI_FORMAT_R10G10B10A2_UNORM
    ) {
        return Err(format!("format {} is not 8- or 10-bit color", f.Format.0));
    }
    let dir = report_folder().ok_or("no folder beside victory.exe")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (width, height) = (f.Width as usize, f.Height as usize);
    let mut rgb = Vec::with_capacity(width * height * 3);
    let mut data = std::ptr::null_mut();
    // SAFETY: the copy finished (the caller waited for it); the mapping spans the footprint's rows.
    unsafe {
        buffer.Map(0, None, Some(&mut data)).map_err(|e| e.to_string())?;
        let pitch = f.RowPitch as usize;
        let all = std::slice::from_raw_parts(data.cast::<u8>(), pitch * height);
        for y in 0..height {
            rgb_row(f.Format, &all[y * pitch..], width, &mut rgb);
        }
        buffer.Unmap(0, None);
    }
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: room for the answer.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    let name = format!("shot-{:04}{:02}{:02}-{:02}{:02}{:02}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let path = dir.join(&name);
    let _ = std::thread::Builder::new().name("F8 screenshot".into()).spawn(move || {
        match std::fs::write(&path, png(width as u32, height as u32, &rgb)) {
            Ok(()) => tracing::info!(path = %path.display(), "F8: screenshot saved"),
            Err(e) => tracing::warn!(error = %e, path = %path.display(), "F8: screenshot not saved"),
        }
    });
    Ok(name)
}

/// A PNG of `width * height` pixels of 8-bit RGB.
pub(crate) fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let row = width as usize * 3;
    let mut raw = Vec::with_capacity((row + 1) * height as usize);
    for line in rgb.chunks_exact(row.max(1)) {
        raw.push(0);
        raw.extend_from_slice(line);
    }
    encode(width, height, &raw)
}

/// A PNG of rows of RGB, each behind its filter byte.
pub(crate) fn encode(w: u32, h: u32, raw: &[u8]) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend(w.to_be_bytes());
    header.extend(h.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut png, b"IHDR", &header);
    let mut compressed = vec![0u8; zlib_rs::compress_bound(raw.len())];
    let (idat, rc) = zlib_rs::compress_slice(&mut compressed, raw, zlib_rs::DeflateConfig::new(3));
    debug_assert_eq!(rc, zlib_rs::ReturnCode::Ok);
    chunk(&mut png, b"IDAT", idat);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend(kind);
    png.extend(data);
    let crc = crc32(&png[start..]);
    png.extend(crc.to_be_bytes());
}

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// Records a copy of `texture` (in the copy-source state) into a
/// readback buffer.
pub(crate) fn read_back(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
) -> Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> {
    read_back_of(device, list, texture, 0)
}

/// As [`read_back`], of subresource `sub` (the stencil plane of a
/// one-level, one-slice depth-stencil texture is subresource 1).
pub(crate) fn read_back_of(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
    sub: u32,
) -> Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> {
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut total = 0;
    // SAFETY: a live texture; outputs for one subresource.
    unsafe {
        let desc = texture.GetDesc();
        device.GetCopyableFootprints(
            &desc,
            sub,
            1,
            0,
            Some(&mut footprint),
            None,
            None,
            Some(&mut total),
        );
    }
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_READBACK,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: total,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation; an open list; locations naming live resources.
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut buffer,
            )
            .ok()?;
        let buffer = buffer?;
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: footprint,
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: sub,
            },
        };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        Some((buffer, footprint))
    }
}

#[cfg(test)]
mod tests {
    /// F8's rows: BGRA swapped to RGB, RGBA kept, 10-bit RGB taken to its top 8 bits.
    #[test]
    fn screenshot_rows_become_rgb() {
        use windows::Win32::Graphics::Dxgi::Common::*;
        let mut out = Vec::new();
        super::rgb_row(DXGI_FORMAT_B8G8R8A8_UNORM, &[1, 2, 3, 255, 9, 9, 9, 9], 1, &mut out);
        assert_eq!(out, [3, 2, 1]);
        out.clear();
        super::rgb_row(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, &[1, 2, 3, 255], 1, &mut out);
        assert_eq!(out, [1, 2, 3]);
        out.clear();
        let v: u32 = 1023 | (512 << 10) | (4 << 20) | (3 << 30);
        super::rgb_row(DXGI_FORMAT_R10G10B10A2_UNORM, &v.to_le_bytes(), 1, &mut out);
        assert_eq!(out, [255, 128, 1]);
    }
}
