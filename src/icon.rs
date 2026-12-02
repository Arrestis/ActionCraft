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

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes packaging/icons/*.png and actioncraft.ico (run `cargo test write_icons` after changing the icon).
    #[test]
    fn write_icons() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging").join("icons");
        std::fs::create_dir_all(&dir).unwrap();
        let mut frames = Vec::new();
        for size in [16u32, 32, 48, 64, 128, 256, 512, 1024] {
            let img = image::RgbaImage::from_raw(size, size, icon_rgba(size)).unwrap();
            img.save(dir.join(format!("actioncraft-{size}.png"))).unwrap();
            if size <= 256 {
                frames.push(image::codecs::ico::IcoFrame::as_png(img.as_raw(), size, size, image::ExtendedColorType::Rgba8).unwrap());
            }
        }
        std::fs::copy(dir.join("actioncraft-512.png"), dir.join("actioncraft.png")).unwrap();
        let f = std::fs::File::create(dir.join("actioncraft.ico")).unwrap();
        image::codecs::ico::IcoEncoder::new(f).encode_images(&frames).unwrap();
        // centre pixel is the orange ball, corners are transparent
        let px = icon_rgba(64);
        let c = ((32 * 64 + 32) * 4) as usize;
        assert!(px[c] > 200 && px[3] == 0);
    }
}
