//! Loose texture support for `.dic` / `.dip` containers.
//!
//! Both formats are a flat list of named textures:
//!
//! ```text
//! u32 count
//! repeat count:
//!   u32  zero
//!   u32  name_len
//!   u8   name[name_len]
//!   u32  mipmaps
//!   u32  alpha_flag
//!   u32  onebit_alpha
//!   u32  width
//!   u32  height
//!   u32  format          (21 = BGRA8, 23 = RGB565, 25 = A1R5G5B5)
//!   repeat mipmaps:
//!     u32 mip_size
//!     u8  mip_data[mip_size]
//! ```
//!
//! `.dic` is big-endian (Obscure 2 PC), `.dip` is little-endian (Obscure 1 PC).
//! The Obscure Texture Tool extracts each texture as `<name>.png` into a folder
//! named after the container; rebuilding only overwrites mip 0, keeping the
//! same size and format. We do exactly that, in memory, so a loose PNG can
//! override one texture without repacking the whole container.

use std::path::Path;

pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Decode a loose image (PNG, TGA or BMP) into RGBA8.
pub fn load_image(path: &Path) -> Option<Image> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => decode_png(&bytes),
        "tga" => decode_tga(&bytes),
        "bmp" => decode_bmp(&bytes),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Container parsing
// ---------------------------------------------------------------------------

pub struct Texture {
    /// Lower-case name exactly as stored in the container.
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fmt: u32,
    pub mip0_offset: usize,
    pub mip0_size: usize,
}

pub struct Container {
    pub textures: Vec<Texture>,
}

/// Parse the header/mip table of a `.dic` (`big_endian = true`) or `.dip`.
pub fn parse(data: &[u8], big_endian: bool) -> Option<Container> {
    let read = |off: usize| -> Option<u32> {
        let b = data.get(off..off + 4)?;
        Some(if big_endian {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        })
    };

    // `.dip` starts with an unused word before the count.
    let mut off = if big_endian { 0 } else { 4 };
    let count = read(off)? as usize;
    off += 4;
    if count == 0 || count > 1_000_000 {
        return None;
    }

    let mut textures = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        off = off.checked_add(4)?; // zero
        let name_len = read(off)? as usize;
        off = off.checked_add(4)?;
        if name_len > 4096 {
            return None;
        }
        let name_bytes = data.get(off..off.checked_add(name_len)?)?;
        off += name_len;
        let name = String::from_utf8_lossy(name_bytes).to_lowercase();

        let mipmaps = read(off)? as usize;
        off += 4;
        let _alpha = read(off)?;
        off += 4;
        let _onebit = read(off)?;
        off += 4;
        let width = read(off)?;
        off += 4;
        let height = read(off)?;
        off += 4;
        let fmt = read(off)?;
        off += 4;
        if mipmaps == 0 || mipmaps > 64 {
            return None;
        }

        let mut mip0 = None;
        for m in 0..mipmaps {
            let size = read(off)? as usize;
            off = off.checked_add(4)?;
            if m == 0 {
                mip0 = Some((off, size));
            }
            off = off.checked_add(size)?;
            if off > data.len() {
                return None;
            }
        }
        let (mip0_offset, mip0_size) = mip0?;
        textures.push(Texture {
            name,
            width,
            height,
            fmt,
            mip0_offset,
            mip0_size,
        });
    }

    Some(Container { textures })
}

// ---------------------------------------------------------------------------
// Encoding mip 0
// ---------------------------------------------------------------------------

/// Encode `img` as mip 0 of a texture with the given dimensions and format.
/// The output size is exactly `width * height * 2` or `* 4`, matching what the
/// original container already reserves.
pub fn encode(img: &Image, width: u32, height: u32, fmt: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    let resized;
    let src = if img.width == w && img.height == h {
        img
    } else {
        resized = resize(img, w, h);
        &resized
    };
    let n = w.checked_mul(h)?;
    if src.rgba.len() < n * 4 {
        return None;
    }

    match fmt {
        // B8G8R8A8
        21 => {
            let mut out = Vec::with_capacity(n * 4);
            for i in 0..n {
                let p = &src.rgba[i * 4..i * 4 + 4];
                out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
            Some(out)
        }
        // B5G6R5
        23 => {
            let mut out = Vec::with_capacity(n * 2);
            for i in 0..n {
                let p = &src.rgba[i * 4..i * 4 + 4];
                let r = (p[0] as u32 * 31 / 255) as u16;
                let g = (p[1] as u32 * 63 / 255) as u16;
                let b = (p[2] as u32 * 31 / 255) as u16;
                let v = (r << 11) | (g << 5) | b;
                out.push((v & 0xFF) as u8);
                out.push((v >> 8) as u8);
            }
            Some(out)
        }
        // B5G5R5A1
        25 => {
            let mut out = Vec::with_capacity(n * 2);
            for i in 0..n {
                let p = &src.rgba[i * 4..i * 4 + 4];
                let r = (p[0] as u32 * 31 / 255) as u16;
                let g = (p[1] as u32 * 31 / 255) as u16;
                let b = (p[2] as u32 * 31 / 255) as u16;
                let a = if p[3] >= 128 { 1u16 } else { 0 };
                let v = (a << 15) | (r << 10) | (g << 5) | b;
                out.push((v & 0xFF) as u8);
                out.push((v >> 8) as u8);
            }
            Some(out)
        }
        _ => None,
    }
}

fn resize(img: &Image, w: usize, h: usize) -> Image {
    let mut out = vec![0u8; w * h * 4];
    if img.width == 0 || img.height == 0 {
        return Image {
            width: w,
            height: h,
            rgba: out,
        };
    }
    let sx = img.width as f32 / w as f32;
    let sy = img.height as f32 / h as f32;
    for y in 0..h {
        let fy = (y as f32 + 0.5) * sy - 0.5;
        let y0 = (fy.floor().max(0.0) as usize).min(img.height - 1);
        let y1 = (y0 + 1).min(img.height - 1);
        let wy = (fy - y0 as f32).clamp(0.0, 1.0);
        for x in 0..w {
            let fx = (x as f32 + 0.5) * sx - 0.5;
            let x0 = (fx.floor().max(0.0) as usize).min(img.width - 1);
            let x1 = (x0 + 1).min(img.width - 1);
            let wx = (fx - x0 as f32).clamp(0.0, 1.0);
            let i00 = (y0 * img.width + x0) * 4;
            let i10 = (y0 * img.width + x1) * 4;
            let i01 = (y1 * img.width + x0) * 4;
            let i11 = (y1 * img.width + x1) * 4;
            let o = (y * w + x) * 4;
            for c in 0..4 {
                let a = img.rgba[i00 + c] as f32;
                let b = img.rgba[i10 + c] as f32;
                let c0 = img.rgba[i01 + c] as f32;
                let d = img.rgba[i11 + c] as f32;
                let top = a + (b - a) * wx;
                let bottom = c0 + (d - c0) * wx;
                out[o + c] = (top + (bottom - top) * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Image {
        width: w,
        height: h,
        rgba: out,
    }
}

// ---------------------------------------------------------------------------
// PNG
// ---------------------------------------------------------------------------

fn decode_png(bytes: &[u8]) -> Option<Image> {
    if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    // Third-party decoder: never let a malformed file take the game down.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decode_png_inner(bytes)
    }));
    result.ok().flatten()
}

fn decode_png_inner(bytes: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (color, depth) = reader.output_color_type();
    let size = reader.output_buffer_size()?;
    if size == 0 || size > 256 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).ok()?;
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return None;
    }
    if depth != png::BitDepth::Eight {
        return None;
    }

    let n = w * h;
    let mut rgba = vec![0u8; n * 4];
    match color {
        png::ColorType::Rgba => {
            if buf.len() < n * 4 {
                return None;
            }
            rgba.copy_from_slice(&buf[..n * 4]);
        }
        png::ColorType::Rgb => {
            if buf.len() < n * 3 {
                return None;
            }
            for i in 0..n {
                rgba[i * 4] = buf[i * 3];
                rgba[i * 4 + 1] = buf[i * 3 + 1];
                rgba[i * 4 + 2] = buf[i * 3 + 2];
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::Grayscale => {
            if buf.len() < n {
                return None;
            }
            for i in 0..n {
                let v = buf[i];
                rgba[i * 4] = v;
                rgba[i * 4 + 1] = v;
                rgba[i * 4 + 2] = v;
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            if buf.len() < n * 2 {
                return None;
            }
            for i in 0..n {
                let v = buf[i * 2];
                rgba[i * 4] = v;
                rgba[i * 4 + 1] = v;
                rgba[i * 4 + 2] = v;
                rgba[i * 4 + 3] = buf[i * 2 + 1];
            }
        }
        _ => return None,
    }
    Some(Image {
        width: w,
        height: h,
        rgba,
    })
}

// ---------------------------------------------------------------------------
// TGA (uncompressed / RLE, 8/24/32 bpp)
// ---------------------------------------------------------------------------

fn decode_tga(b: &[u8]) -> Option<Image> {
    if b.len() < 18 {
        return None;
    }
    let id_len = b[0] as usize;
    let cmap_type = b[1];
    let image_type = b[2];
    if cmap_type != 0 || !matches!(image_type, 2 | 3 | 10 | 11) {
        return None;
    }
    let w = u16::from_le_bytes([b[12], b[13]]) as usize;
    let h = u16::from_le_bytes([b[14], b[15]]) as usize;
    let bpp = b[16] as usize;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return None;
    }
    let bytes_pp = match (image_type, bpp) {
        (2, 24) | (10, 24) => 3,
        (2, 32) | (10, 32) => 4,
        (3, 8) | (11, 8) => 1,
        _ => return None,
    };
    let top = b[17] & 0x20 != 0;
    let n = w * h;
    let mut off = 18 + id_len;
    let mut px = vec![[0u8; 4]; n];
    let mut i = 0usize;

    if image_type == 2 || image_type == 3 {
        for slot in px.iter_mut() {
            *slot = read_tga_pixel(b, &mut off, bytes_pp)?;
        }
    } else {
        while i < n {
            let hdr = *b.get(off)?;
            off += 1;
            let count = (hdr & 0x7F) as usize + 1;
            if hdr & 0x80 != 0 {
                let p = read_tga_pixel(b, &mut off, bytes_pp)?;
                for _ in 0..count {
                    if i >= n {
                        break;
                    }
                    px[i] = p;
                    i += 1;
                }
            } else {
                for _ in 0..count {
                    if i >= n {
                        break;
                    }
                    px[i] = read_tga_pixel(b, &mut off, bytes_pp)?;
                    i += 1;
                }
            }
        }
    }

    let mut rgba = vec![0u8; n * 4];
    for y in 0..h {
        let sy = if top { y } else { h - 1 - y };
        for x in 0..w {
            let s = px[sy * w + x];
            let o = (y * w + x) * 4;
            rgba[o..o + 4].copy_from_slice(&s);
        }
    }
    Some(Image {
        width: w,
        height: h,
        rgba,
    })
}

fn read_tga_pixel(b: &[u8], off: &mut usize, n: usize) -> Option<[u8; 4]> {
    let p = b.get(*off..off.checked_add(n)?)?;
    *off += n;
    Some(match n {
        1 => [p[0], p[0], p[0], 255],
        3 => [p[2], p[1], p[0], 255],
        4 => [p[2], p[1], p[0], p[3]],
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// BMP (uncompressed 24/32 bpp)
// ---------------------------------------------------------------------------

fn decode_bmp(b: &[u8]) -> Option<Image> {
    if b.len() < 54 || &b[..2] != b"BM" {
        return None;
    }
    let data_off = u32::from_le_bytes([b[10], b[11], b[12], b[13]]) as usize;
    let hdr_size = u32::from_le_bytes([b[14], b[15], b[16], b[17]]) as usize;
    if hdr_size < 40 {
        return None;
    }
    let w_raw = i32::from_le_bytes([b[18], b[19], b[20], b[21]]);
    let h_raw = i32::from_le_bytes([b[22], b[23], b[24], b[25]]);
    let bpp = u16::from_le_bytes([b[28], b[29]]) as usize;
    let compression = u32::from_le_bytes([b[30], b[31], b[32], b[33]]);
    if w_raw <= 0 || compression != 0 || (bpp != 24 && bpp != 32) {
        return None;
    }
    let w = w_raw as usize;
    let h = h_raw.unsigned_abs() as usize;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return None;
    }
    let top = h_raw < 0;
    let stride = (w * (bpp / 8) + 3) & !3;
    if data_off.checked_add(stride.checked_mul(h)?)? > b.len() {
        return None;
    }

    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        let sy = if top { y } else { h - 1 - y };
        let row = data_off + sy * stride;
        for x in 0..w {
            let p = row + x * (bpp / 8);
            let s = b.get(p..p + bpp / 8)?;
            let o = (y * w + x) * 4;
            rgba[o] = s[2];
            rgba[o + 1] = s[1];
            rgba[o + 2] = s[0];
            rgba[o + 3] = 255;
        }
    }
    Some(Image {
        width: w,
        height: h,
        rgba,
    })
}

// ---------------------------------------------------------------------------
// LZO1X decompression (HVP entries of kind 1)
// ---------------------------------------------------------------------------

/// Port of the reference `lzo1x_decompress_safe`. Used to pull the original
/// container out of `datapack.hvp` when the mod only ships loose images.
pub fn lzo1x_decompress(src: &[u8], out_len: usize) -> Option<Vec<u8>> {
    const M2_MAX_OFFSET: isize = 0x0800;

    fn copy(out: &mut Vec<u8>, mut pos: isize, count: usize) -> Option<()> {
        if pos < 0 {
            return None;
        }
        for _ in 0..count {
            let b = *out.get(pos as usize)?;
            out.push(b);
            pos += 1;
        }
        Some(())
    }

    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Init,
        Main,
        FirstLiteralRun,
        Match,
        MatchNext,
        MatchDone,
    }

    let mut out: Vec<u8> = Vec::with_capacity(out_len.min(64 * 1024 * 1024));
    let mut ip = 0usize;
    let mut state = State::Init;
    let mut t: u32 = 0;

    'outer: loop {
        match state {
            State::Init => {
                t = *src.get(ip)? as u32;
                if t > 17 {
                    ip += 1;
                    t -= 17;
                    if t < 4 {
                        state = State::MatchNext;
                    } else {
                        let end = ip.checked_add(t as usize)?;
                        out.extend_from_slice(src.get(ip..end)?);
                        ip = end;
                        state = State::FirstLiteralRun;
                    }
                } else {
                    state = State::Main;
                }
            }
            State::Main => {
                t = *src.get(ip)? as u32;
                ip += 1;
                if t >= 16 {
                    state = State::Match;
                    continue;
                }
                if t == 0 {
                    while *src.get(ip)? == 0 {
                        t += 255;
                        ip += 1;
                    }
                    t += 15 + *src.get(ip)? as u32;
                    ip += 1;
                }
                let end = ip.checked_add((t + 3) as usize)?;
                out.extend_from_slice(src.get(ip..end)?);
                ip = end;
                state = State::FirstLiteralRun;
            }
            State::FirstLiteralRun => {
                t = *src.get(ip)? as u32;
                ip += 1;
                if t >= 16 {
                    state = State::Match;
                    continue;
                }
                let m_pos = out.len() as isize
                    - (1 + M2_MAX_OFFSET)
                    - ((t >> 2) as isize)
                    - ((*src.get(ip)? as isize) << 2);
                ip += 1;
                copy(&mut out, m_pos, 3)?;
                state = State::MatchDone;
            }
            State::Match => {
                if t >= 64 {
                    let m_pos = out.len() as isize
                        - 1
                        - (((t >> 2) & 7) as isize)
                        - ((*src.get(ip)? as isize) << 3);
                    ip += 1;
                    copy(&mut out, m_pos, ((t >> 5) + 1) as usize)?;
                } else if t >= 32 {
                    let mut tt = t & 31;
                    if tt == 0 {
                        while *src.get(ip)? == 0 {
                            tt += 255;
                            ip += 1;
                        }
                        tt += 31 + *src.get(ip)? as u32;
                        ip += 1;
                    }
                    let m_pos = out.len() as isize
                        - 1
                        - (((*src.get(ip)? as isize) >> 2)
                            + ((*src.get(ip + 1)? as isize) << 6));
                    ip += 2;
                    copy(&mut out, m_pos, (tt + 2) as usize)?;
                } else if t >= 16 {
                    let mut m_pos = out.len() as isize - (((t & 8) << 11) as isize);
                    let mut tt = t & 7;
                    if tt == 0 {
                        while *src.get(ip)? == 0 {
                            tt += 255;
                            ip += 1;
                        }
                        tt += 7 + *src.get(ip)? as u32;
                        ip += 1;
                    }
                    m_pos -= ((*src.get(ip)? as isize) >> 2) + ((*src.get(ip + 1)? as isize) << 6);
                    ip += 2;
                    if m_pos == out.len() as isize {
                        break 'outer;
                    }
                    m_pos -= 0x4000;
                    copy(&mut out, m_pos, (tt + 2) as usize)?;
                } else {
                    let m_pos = out.len() as isize
                        - 1
                        - ((t >> 2) as isize)
                        - ((*src.get(ip)? as isize) << 2);
                    ip += 1;
                    copy(&mut out, m_pos, 2)?;
                }

                let count = (*src.get(ip - 2)? & 3) as usize;
                if count == 0 {
                    state = State::Main;
                } else {
                    let end = ip.checked_add(count)?;
                    out.extend_from_slice(src.get(ip..end)?);
                    ip = end;
                    t = *src.get(ip)? as u32;
                    ip += 1;
                    state = State::Match;
                }
            }
            State::MatchNext => {
                let end = ip.checked_add(t as usize)?;
                out.extend_from_slice(src.get(ip..end)?);
                ip = end;
                t = *src.get(ip)? as u32;
                ip += 1;
                state = State::Match;
            }
            State::MatchDone => {
                let count = (*src.get(ip - 2)? & 3) as usize;
                if count == 0 {
                    state = State::Main;
                } else {
                    let end = ip.checked_add(count)?;
                    out.extend_from_slice(src.get(ip..end)?);
                    ip = end;
                    t = *src.get(ip)? as u32;
                    ip += 1;
                    state = State::Match;
                }
            }
        }
    }

    if out.len() != out_len {
        return None;
    }
    Some(out)
}
