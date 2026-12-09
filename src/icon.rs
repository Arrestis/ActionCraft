//! The ActionCraft app icon, drawn in code (no image files needed): an orange articulated
//! figure joint — a ball-and-socket with a peg — on a dark rounded tile.
//! Used for the window icon and written out as PNG/ICO for the installers (see packaging/).

/// RGBA pixels of the icon at `size` x `size`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let orange = [255.0, 152.0, 56.0];
    let light = [255.0, 214.0, 160.0];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = ((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
            // rounded tile with a soft vertical gradient
            let r = 0.18;
            let dx = (fx - 0.5).abs() - (0.5 - r);
            let dy = (fy - 0.5).abs() - (0.5 - r);
            let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() - r;
            let tile_a = (0.5 - outside * s).clamp(0.0, 1.0);
            let g = 1.0 - fy * 0.35;
            let bg = [44.0 * g, 50.0 * g, 64.0 * g];
            let mut c = bg;
            // shapes: socket ring, ball, peg shaft, flared peg head
            let ball = ((fx - 0.5).powi(2) + (fy - 0.40).powi(2)).sqrt();
            let shape = |d: f32| (0.5 - d * s).clamp(0.0, 1.0);
            // the cup: a thick ring open at the bottom where the neck comes out
            let ring = shape((ball - 0.27).abs() - 0.04);
            let ball_in = shape(ball - 0.18);
            let shaft = shape(((fx - 0.5).abs() - 0.07).max(fy - 0.80).max(0.40 - fy));
            // mushroom swivel head at the end of the peg (half-ellipse dome)
            let dome = (((fx - 0.5) / 0.19).powi(2) + ((fy - 0.80) / 0.09).powi(2)).sqrt() - 1.0;
            let head = shape((dome * 0.09).max(0.80 - fy));
            let socket_cut = shape(((fx - 0.5).abs() - 0.20).max(0.52 - fy));
            for k in 0..3 {
                c[k] = c[k] * (1.0 - ring) + orange[k] * ring;
                c[k] = c[k] * (1.0 - socket_cut * ring) + bg[k] * socket_cut * ring;
                c[k] = c[k] * (1.0 - shaft) + orange[k] * shaft;
                c[k] = c[k] * (1.0 - head) + orange[k] * head;
                // ball with a highlight
                let hl = 1.0 - (((fx - 0.45).powi(2) + (fy - 0.34).powi(2)).sqrt() / 0.17).clamp(0.0, 1.0);
                let ball_col = orange[k] * (1.0 - hl * 0.6) + light[k] * hl * 0.6;
                c[k] = c[k] * (1.0 - ball_in) + ball_col * ball_in;
            }
            let i = ((y * size + x) * 4) as usize;
            px[i] = c[0].min(255.0) as u8;
            px[i + 1] = c[1].min(255.0) as u8;
            px[i + 2] = c[2].min(255.0) as u8;
            px[i + 3] = (tile_a * 255.0) as u8;
        }
    }
    px
}

pub fn icon_data() -> eframe::egui::IconData {
    eframe::egui::IconData { rgba: icon_rgba(256), width: 256, height: 256 }
}

/// A Windows .ico holding the icon at every size Windows asks for.
///
/// Sizes up to 128 px are stored as classic 32-bit bitmaps (BGRA + transparency mask) and only the
/// 256 px picture as PNG. An .ico whose small pictures are PNG shows up blank in Windows 7, in the
/// NSIS installer, and in parts of the Windows shell (small Explorer icons, taskbar, shortcuts):
/// the icon "loses its image". This layout is the one every Windows version and tool reads.
#[cfg(test)]
pub fn ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let mut images: Vec<(u32, Vec<u8>)> = Vec::new();
    for &size in sizes {
        let rgba = icon_rgba(size);
        let data = if size >= 256 {
            let mut png = Vec::new();
            image::RgbaImage::from_raw(size, size, rgba)
                .unwrap()
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            png
        } else {
            let mask_row = (size as usize).div_ceil(32) * 4;
            let mut b = Vec::new();
            // BITMAPINFOHEADER: height is doubled (colour rows + mask rows)
            for v in [40u32, size, size * 2] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            b.extend_from_slice(&1u16.to_le_bytes()); // planes
            b.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
            let image_size = (size * size * 4) as usize + mask_row * size as usize;
            for v in [0u32, image_size as u32, 0, 0, 0, 0] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            // colour rows, bottom-up, BGRA
            for y in (0..size).rev() {
                for x in 0..size {
                    let i = ((y * size + x) * 4) as usize;
                    b.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
                }
            }
            // AND mask, bottom-up: 1 = transparent (used by shells that ignore the alpha channel)
            for y in (0..size).rev() {
                let mut row = vec![0u8; mask_row];
                for x in 0..size {
                    if rgba[((y * size + x) * 4 + 3) as usize] < 128 {
                        row[(x / 8) as usize] |= 0x80 >> (x % 8);
                    }
                }
                b.extend_from_slice(&row);
            }
            b
        };
        images.push((size, data));
    }
    let mut out = Vec::new();
    for v in [0u16, 1, images.len() as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in &images {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &images {
        out.extend_from_slice(data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes packaging/icons/*.png and actioncraft.ico (run `cargo test write_icons` after changing the icon).
    #[test]
    fn write_icons() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging").join("icons");
        std::fs::create_dir_all(&dir).unwrap();
        for size in [16u32, 32, 48, 64, 128, 256, 512, 1024] {
            let img = image::RgbaImage::from_raw(size, size, icon_rgba(size)).unwrap();
            img.save(dir.join(format!("actioncraft-{size}.png"))).unwrap();
        }
        std::fs::copy(dir.join("actioncraft-512.png"), dir.join("actioncraft.png")).unwrap();
        std::fs::write(dir.join("actioncraft.ico"), ico_bytes(&[16, 20, 24, 32, 40, 48, 64, 96, 128, 256])).unwrap();
        // centre pixel is the orange ball, corners are transparent
        let px = icon_rgba(64);
        let c = ((32 * 64 + 32) * 4) as usize;
        assert!(px[c] > 200 && px[3] == 0);
    }

    /// The .ico must keep small sizes as bitmaps (see `ico_bytes`) and decode back to the icon.
    #[test]
    fn ico_is_readable_everywhere() {
        let ico = ico_bytes(&[16, 32, 48, 256]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 4);
        for i in 0..4 {
            let e = &ico[6 + 16 * i..22 + 16 * i];
            let off = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
            let is_png = &ico[off..off + 4] == b"\x89PNG";
            assert_eq!(is_png, e[0] == 0, "only the 256 px picture may be PNG");
        }
        // the image crate picks the largest picture; it must decode to the drawn icon
        let img = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (256, 256));
        assert_eq!(img.into_raw(), icon_rgba(256));
        // and a small bitmap picture decodes too: write a 32 px-only icon and compare
        let small = image::load_from_memory_with_format(&ico_bytes(&[32]), image::ImageFormat::Ico).unwrap().to_rgba8();
        let want = icon_rgba(32);
        let got = small.into_raw();
        let c = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(&got[c..c + 4], &want[c..c + 4]);
        assert_eq!(got[3], 0, "corners stay transparent");
    }
}
