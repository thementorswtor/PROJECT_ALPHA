// Writes a Windows .ico from RGBA pictures (32-bit BMP entries). build.rs pulls this file in
// with include! to turn assets\resource_150.png into the program's icon; plain functions only.

/// An .ico holding each `(size, rgba)` picture (`size` x `size`, rows top to bottom).
pub fn ico_from_rgba(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut blobs: Vec<Vec<u8>> = Vec::new();
    for (size, rgba) in images {
        let size = *size;
        let mask_row = size.div_ceil(32) * 4;
        let mut img = Vec::new();
        // BITMAPINFOHEADER: the height counts the colour rows and the mask rows.
        img.extend_from_slice(&40u32.to_le_bytes());
        img.extend_from_slice(&size.to_le_bytes());
        img.extend_from_slice(&(size * 2).to_le_bytes());
        img.extend_from_slice(&1u16.to_le_bytes());
        img.extend_from_slice(&32u16.to_le_bytes());
        img.extend_from_slice(&0u32.to_le_bytes());
        img.extend_from_slice(&(size * size * 4 + mask_row * size).to_le_bytes());
        img.extend_from_slice(&[0u8; 16]);
        for y in (0..size).rev() {
            for x in 0..size {
                let i = ((y * size + x) * 4) as usize;
                img.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        img.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
        blobs.push(img);
    }
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (k, (size, _)) in images.iter().enumerate() {
        let b = if *size >= 256 { 0 } else { *size as u8 };
        ico.extend_from_slice(&[b, b, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(blobs[k].len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += blobs[k].len() as u32;
    }
    for b in blobs {
        ico.extend(b);
    }
    ico
}
