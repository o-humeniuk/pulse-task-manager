//! Embed the sidebar waveform as a multi-resolution Windows application icon.
use std::{env, fs, io, path::PathBuf};

// A 36-unit canvas leaves five units on either side of the original wordmark.
const WAVE: [(f32, f32); 7] = [
    (5., 18.),
    (10., 18.),
    (14., 9.),
    (19., 27.),
    (23., 15.),
    (26., 18.),
    (31., 18.),
];

fn ink(x: f32, y: f32, radius: f32) -> Option<[f32; 3]> {
    // Distance to a rounded rectangle, with a half-unit inset and a thin rim.
    let dx = ((x - 18.).abs() - 10.).max(0.);
    let dy = ((y - 18.).abs() - 10.).max(0.);
    let d = dx * dx + dy * dy;
    if d > 7.5 * 7.5 {
        return None;
    }
    if d > 6.9 * 6.9 {
        return Some([74., 80., 86.]);
    }
    for pair in WAVE.windows(2) {
        let (a, b) = pair[0];
        let (u, v) = (pair[1].0 - a, pair[1].1 - b);
        let t = (((x - a) * u + (y - b) * v) / (u * u + v * v)).clamp(0., 1.);
        let (ex, ey) = (x - a - t * u, y - b - t * v);
        if ex * ex + ey * ey <= radius * radius {
            let mint = ((x - 14.) / 16.).clamp(0., 1.);
            return Some([249. - 111. * mint, 251. - 14. * mint, 252. - 57. * mint]);
        }
    }
    let shade = 39. - y * 0.52;
    Some([shade, shade + 2., shade + 6.])
}

fn pixel(x: usize, y: usize, side: usize) -> [u8; 4] {
    let scale = 36. / side as f32;
    let radius = if side <= 24 { 1.57 } else { 1.31 };
    let mut rgb = [0.; 3];
    let mut hits = 0;
    // Four-by-four coverage sampling. Store straight alpha in the icon DIB.
    for j in 0..4 {
        for i in 0..4 {
            let px = (x as f32 + (i as f32 + 0.5) / 4.) * scale;
            let py = (y as f32 + (j as f32 + 0.5) / 4.) * scale;
            if let Some(color) = ink(px, py, radius) {
                for (sum, c) in rgb.iter_mut().zip(color) {
                    *sum += c;
                }
                hits += 1;
            }
        }
    }
    if hits == 0 {
        return [0; 4];
    }
    let [r, g, b] = rgb.map(|c| (c / hits as f32).round() as u8);
    [b, g, r, ((hits * 255 + 8) / 16) as u8]
}

fn bitmap(side: usize) -> Vec<u8> {
    // BITMAPINFOHEADER followed by bottom-up BGRA pixels and a 1-bit AND mask.
    let stride = side.div_ceil(32) * 4;
    let mut data = vec![0; 40];
    data[..4].copy_from_slice(&40_u32.to_le_bytes());
    data[4..8].copy_from_slice(&(side as u32).to_le_bytes());
    data[8..12].copy_from_slice(&(2 * side as u32).to_le_bytes());
    data[12..16].copy_from_slice(&[1, 0, 32, 0]);
    let mut mask = vec![0; stride * side];
    for row in 0..side {
        for x in 0..side {
            let color = pixel(x, side - 1 - row, side);
            data.extend(color);
            if color[3] == 0 {
                mask[row * stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    data.extend(mask);
    data
}

// A Win32 .res record with ordinal type and ID, neutral language and DWORD alignment.
fn record(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32_u32.to_le_bytes());
    for word in [0xffff, kind, 0xffff, id] {
        out.extend(word.to_le_bytes());
    }
    out.extend(0_u32.to_le_bytes());
    let flags: u16 = if kind == 0 { 0 } else { 0x1030 };
    out.extend(flags.to_le_bytes());
    out.extend([0; 10]);
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let mut res = Vec::new();
    record(&mut res, 0, 0, &[]);
    let sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let mut group = vec![0, 0, 1, 0];
    group.extend((sizes.len() as u16).to_le_bytes());
    for (i, side) in sizes.into_iter().enumerate() {
        let id = i as u16 + 1;
        let data = bitmap(side);
        record(&mut res, 3, id, &data); // RT_ICON
        // GRPICONDIRENTRY stores 256 as zero and references an ordinal, not an offset.
        group.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((data.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
    }
    record(&mut res, 14, 1, &group); // RT_GROUP_ICON
    let path =
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory")).join("pulse.res");
    fs::write(&path, res)?;
    println!("cargo:rustc-link-arg-bin=pulse={}", path.display());
    Ok(())
}
