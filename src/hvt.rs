//! Final Exam `.hvt` texture dictionaries.
//!
//! A `.hvt` is a small chunked container:
//!
//! ```text
//! "HVI "  u32 format_code  u32 36
//! "HEAD"  u32 0
//!   char format[4]         "BGRA", "BGRX", "1TXD" (DXT1) or "5TXD" (DXT5)
//!   u32 width
//!   u32 height
//!   u32 bits_per_pixel     32 (raw), 4 (DXT1) or 8 (DXT5)
//!   u32 platform           "X86\0"
//!   u32 mip_count
//! repeat mip_count:
//!   u32 chunk_size         (20 + data_size)
//!   u32 "DATA"
//!   u32 mip_index
//!   u32 0
//!   u32 data_size
//!   u8  data[data_size]
//! u32 8
//! u32 "END\0"
//! ```
//!
//! The loader only replaces mip 0 (same behaviour as the `.dic`/`.dip` path),
//! keeping the header and every other mip untouched. Because the replacement
//! has the original dimensions and format, the encoded size always matches the
//! space the file already reserves.

use crate::texture::{self, Image};

const MAGIC: &[u8; 4] = b"HVI ";
const HEADER_LEN: usize = 0x40;
const DATA_ID: u32 = 0x4441_5441; // "DATA" as stored in the file

pub struct Info {
    pub width: u32,
    pub height: u32,
    /// `BGRA`, `BGRX`, `1TXD` (DXT1) or `5TXD` (DXT5).
    pub format: [u8; 4],
    pub mip0_offset: usize,
    pub mip0_size: usize,
}

fn u32_at(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Parse the header and locate mip 0.
pub fn parse(data: &[u8]) -> Option<Info> {
    if data.len() < HEADER_LEN || &data[0..4] != MAGIC {
        return None;
    }
    let format = [data[0x14], data[0x15], data[0x16], data[0x17]];
    let width = u32_at(data, 0x18)?;
    let height = u32_at(data, 0x1c)?;
    let mips = u32_at(data, 0x28)?;
    if width == 0 || height == 0 || mips == 0 || mips > 64 {
        return None;
    }

    let mut off = 0x2c;
    let mut mip0 = None;
    for index in 0..mips {
        let chunk_size = u32_at(data, off)? as usize;
        let id = u32_at(data, off + 4)?;
        let data_size = u32_at(data, off + 16)? as usize;
        if id != DATA_ID || chunk_size < 20 {
            return None;
        }
        let end = off.checked_add(chunk_size)?;
        if end > data.len() {
            return None;
        }
        if index == 0 {
            mip0 = Some((off + 20, data_size));
        }
        off = end;
    }

    let (mip0_offset, mip0_size) = mip0?;
    Some(Info {
        width,
        height,
        format,
        mip0_offset,
        mip0_size,
    })
}

/// Encode `img` as mip 0 in the texture's original format.
pub fn encode(img: &Image, info: &Info) -> Option<Vec<u8>> {
    match &info.format {
        b"BGRA" => texture::encode(img, info.width, info.height, 21),
        b"BGRX" => {
            // X8R8G8B8 ignores alpha; the game stores 0xFF in that byte.
            let mut out = texture::encode(img, info.width, info.height, 21)?;
            for alpha in out.iter_mut().skip(3).step_by(4) {
                *alpha = 0xff;
            }
            Some(out)
        }
        b"1TXD" => encode_dxt(img, info.width, info.height, false),
        b"5TXD" => encode_dxt(img, info.width, info.height, true),
        _ => None,
    }
}

fn resize(img: &Image, w: usize, h: usize) -> Image {
    // The `.dic`/`.dip` path already knows how to scale; encode into a
    // temporary BGRA container and read the RGBA back out of it would be
    // wasteful, so do the same nearest-neighbour scale here.
    let mut rgba = vec![0u8; w * h * 4];
    if img.width == 0 || img.height == 0 {
        return Image {
            width: w,
            height: h,
            rgba,
        };
    }
    for y in 0..h {
        let sy = y * img.height / h;
        for x in 0..w {
            let sx = x * img.width / w;
            let src = (sy * img.width + sx) * 4;
            let dst = (y * w + x) * 4;
            rgba[dst..dst + 4].copy_from_slice(&img.rgba[src..src + 4]);
        }
    }
    Image {
        width: w,
        height: h,
        rgba,
    }
}

fn pixel(img: &Image, x: usize, y: usize) -> [u8; 4] {
    let x = x.min(img.width.saturating_sub(1));
    let y = y.min(img.height.saturating_sub(1));
    let i = (y * img.width + x) * 4;
    [
        img.rgba[i],
        img.rgba[i + 1],
        img.rgba[i + 2],
        img.rgba[i + 3],
    ]
}

fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    let r = (r as u16 * 31 + 127) / 255;
    let g = (g as u16 * 63 + 127) / 255;
    let b = (b as u16 * 31 + 127) / 255;
    (r << 11) | (g << 5) | b
}

fn unpack565(v: u16) -> [i32; 3] {
    let r = ((v >> 11) & 31) as i32;
    let g = ((v >> 5) & 63) as i32;
    let b = (v & 31) as i32;
    [
        (r * 255 + 15) / 31,
        (g * 255 + 31) / 63,
        (b * 255 + 15) / 31,
    ]
}

fn color_block(img: &Image, bx: usize, by: usize) -> [u8; 8] {
    let mut min = [255i32; 3];
    let mut max = [0i32; 3];
    for y in 0..4 {
        for x in 0..4 {
            let p = pixel(img, bx * 4 + x, by * 4 + y);
            for c in 0..3 {
                min[c] = min[c].min(p[c] as i32);
                max[c] = max[c].max(p[c] as i32);
            }
        }
    }
    let mut c0 = rgb565(max[0] as u8, max[1] as u8, max[2] as u8);
    let mut c1 = rgb565(min[0] as u8, min[1] as u8, min[2] as u8);
    // Force the 4-colour mode (c0 > c1).
    if c0 <= c1 {
        if c1 > 0 {
            c1 -= 1;
        } else if c0 < 0xffff {
            c0 += 1;
        }
    }

    let p0 = unpack565(c0);
    let p1 = unpack565(c1);
    let mut palette = [[0i32; 3]; 4];
    palette[0] = p0;
    palette[1] = p1;
    for c in 0..3 {
        palette[2][c] = (2 * p0[c] + p1[c]) / 3;
        palette[3][c] = (p0[c] + 2 * p1[c]) / 3;
    }

    let mut indices = 0u32;
    for y in 0..4 {
        for x in 0..4 {
            let p = pixel(img, bx * 4 + x, by * 4 + y);
            let mut best = 0usize;
            let mut best_dist = i32::MAX;
            for (i, q) in palette.iter().enumerate() {
                let dr = p[0] as i32 - q[0];
                let dg = p[1] as i32 - q[1];
                let db = p[2] as i32 - q[2];
                let dist = dr * dr + dg * dg + db * db;
                if dist < best_dist {
                    best_dist = dist;
                    best = i;
                }
            }
            indices |= (best as u32) << (2 * (y * 4 + x));
        }
    }

    let mut out = [0u8; 8];
    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    out[4..8].copy_from_slice(&indices.to_le_bytes());
    out
}

fn alpha_block(img: &Image, bx: usize, by: usize) -> [u8; 8] {
    let mut min = 255i32;
    let mut max = 0i32;
    for y in 0..4 {
        for x in 0..4 {
            let a = pixel(img, bx * 4 + x, by * 4 + y)[3] as i32;
            min = min.min(a);
            max = max.max(a);
        }
    }
    let a0 = max as u8;
    let mut a1 = min as u8;
    if a0 == a1 {
        // Keep the 8-value mode; identical endpoints are harmless.
        a1 = a1.saturating_sub(1);
    }

    let mut palette = [0i32; 8];
    palette[0] = a0 as i32;
    palette[1] = a1 as i32;
    if a0 > a1 {
        for i in 0..6 {
            palette[2 + i] = ((6 - i as i32) * a0 as i32 + (1 + i as i32) * a1 as i32) / 7;
        }
    } else {
        for i in 0..4 {
            palette[2 + i] = ((4 - i as i32) * a0 as i32 + (1 + i as i32) * a1 as i32) / 5;
        }
        palette[6] = 0;
        palette[7] = 255;
    }

    let mut bits = 0u64;
    for y in 0..4 {
        for x in 0..4 {
            let a = pixel(img, bx * 4 + x, by * 4 + y)[3] as i32;
            let mut best = 0usize;
            let mut best_dist = i32::MAX;
            for (i, &v) in palette.iter().enumerate() {
                let d = (a - v).abs();
                if d < best_dist {
                    best_dist = d;
                    best = i;
                }
            }
            bits |= (best as u64) << (3 * (y * 4 + x));
        }
    }

    let mut out = [0u8; 8];
    out[0] = a0;
    out[1] = a1;
    for i in 0..6 {
        out[2 + i] = (bits >> (8 * i)) as u8;
    }
    out
}

fn encode_dxt(img: &Image, width: u32, height: u32, alpha: bool) -> Option<Vec<u8>> {
    let w = width as usize;
    let h = height as usize;
    let resized;
    let src = if img.width == w && img.height == h {
        img
    } else {
        resized = resize(img, w, h);
        &resized
    };
    let bw = (w + 3) / 4;
    let bh = (h + 3) / 4;
    let stride = if alpha { 16 } else { 8 };
    let mut out = Vec::with_capacity(bw * bh * stride);
    for by in 0..bh {
        for bx in 0..bw {
            if alpha {
                out.extend_from_slice(&alpha_block(src, bx, by));
            }
            out.extend_from_slice(&color_block(src, bx, by));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(format: &[u8; 4], w: u32, h: u32, bpp: u32, size: usize) -> Vec<u8> {
        let mut d = vec![0u8; 0x40 + size + 8];
        d[0..4].copy_from_slice(b"HVI ");
        d[4..8].copy_from_slice(&40u32.to_le_bytes());
        d[8..12].copy_from_slice(&36u32.to_le_bytes());
        d[12..16].copy_from_slice(b"HEAD");
        d[0x14..0x18].copy_from_slice(format);
        d[0x18..0x1c].copy_from_slice(&w.to_le_bytes());
        d[0x1c..0x20].copy_from_slice(&h.to_le_bytes());
        d[0x20..0x24].copy_from_slice(&bpp.to_le_bytes());
        d[0x28..0x2c].copy_from_slice(&1u32.to_le_bytes());
        d[0x2c..0x30].copy_from_slice(&((size + 20) as u32).to_le_bytes());
        d[0x30..0x34].copy_from_slice(&DATA_ID.to_le_bytes());
        d[0x3c..0x40].copy_from_slice(&(size as u32).to_le_bytes());
        let end = 0x40 + size;
        d[end..end + 4].copy_from_slice(&8u32.to_le_bytes());
        d[end + 4..end + 8].copy_from_slice(b"\0DNE");
        d
    }

    #[test]
    fn parses_bgra_and_keeps_mip0_in_place() {
        let data = header(b"BGRA", 4, 4, 32, 64);
        let info = parse(&data).expect("parse");
        assert_eq!(info.width, 4);
        assert_eq!(info.height, 4);
        assert_eq!(info.format, *b"BGRA");
        assert_eq!(info.mip0_offset, 0x40);
        assert_eq!(info.mip0_size, 64);
    }

    #[test]
    fn dxt_sizes_match_the_reserved_space() {
        let img = Image {
            width: 8,
            height: 8,
            rgba: vec![128; 8 * 8 * 4],
        };
        let d1 = encode_dxt(&img, 8, 8, false).unwrap();
        let d5 = encode_dxt(&img, 8, 8, true).unwrap();
        assert_eq!(d1.len(), 8 * 8 / 2);
        assert_eq!(d5.len(), 8 * 8);
    }
}
