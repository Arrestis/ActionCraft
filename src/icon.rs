//! The ActionCraft app icon. The master picture is `assets/icon.png` (1024 x 1024); it is built
//! into the program for the window icon, and every platform's icon file is made from it:
//!
//! * `assets/icon.ico`  - Windows (.exe via build.rs, the .msi and the setup .exe): 16-256 px
//! * `assets/icon.icns` - macOS (`ActionCraft.app/Contents/Resources/icon.icns`): 16-1024 px
//! * `assets/icons/hicolor/<N>x<N>/apps/actioncraft.png` - Linux (.deb, .rpm, .AppImage, Arch)
//!
//! After changing the master picture run `cargo test write_icons -- --ignored` (set
//! `ICON_SOURCE=<any picture>` to make a new master from it first).

/// The window icon: the 256 px picture made from the master, built into the program.
const WINDOW_PNG: &[u8] = include_bytes!("../assets/icons/hicolor/256x256/apps/actioncraft.png");

pub fn icon_data() -> eframe::egui::IconData {
    match image::load_from_memory_with_format(WINDOW_PNG, image::ImageFormat::Png) {
        Ok(img) => {
            let img = img.to_rgba8();
            let (width, height) = img.dimensions();
            eframe::egui::IconData { rgba: img.into_raw(), width, height }
        }
        // never fails for the built-in file; a plain tile keeps the window opening if it ever did
        Err(_) => eframe::egui::IconData { rgba: [150u8, 80, 50, 255].repeat(256 * 256), width: 256, height: 256 },
    }
}

/// The master picture (1024 px), read from disk when the icon files are made.
#[cfg(test)]
fn master() -> image::DynamicImage {
    image::open(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("icon.png")).expect("assets/icon.png")
}

/// RGBA pixels of the icon at `size` x `size` (high-quality downscale of the master picture).
#[cfg(test)]
pub fn icon_rgba(size: u32) -> Vec<u8> {
    master().resize_exact(size, size, image::imageops::FilterType::Lanczos3).to_rgba8().into_raw()
}

#[cfg(test)]
fn png_bytes(size: u32) -> Vec<u8> {
    let mut png = Vec::new();
    image::RgbaImage::from_raw(size, size, icon_rgba(size))
        .unwrap()
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

/// A Windows .ico holding the icon at every size Windows asks for.
///
/// Sizes up to 128 px are stored as classic 32-bit bitmaps (BGRA + transparency mask) and only the
/// 256 px picture as PNG. An .ico whose small pictures are PNG shows up blank in Windows 7, in the
/// NSIS installer, and in parts of the Windows shell (small Explorer icons, taskbar, shortcuts).
#[cfg(test)]
pub fn ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let mut images: Vec<(u32, Vec<u8>)> = Vec::new();
    for &size in sizes {
        let data = if size >= 256 {
            png_bytes(size)
        } else {
            let rgba = icon_rgba(size);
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

/// A macOS .icns with PNG pictures for every Retina and non-Retina slot (macOS 10.7+ reads PNG in
/// all of them): 16, 32, 64, 128, 256, 512 and 1024 px.
#[cfg(test)]
pub fn icns_bytes() -> Vec<u8> {
    // (OSType, pixel size): 16@1x, 32@1x / 16@2x, 32@2x, 128@1x, 256@1x / 128@2x, 512@1x / 256@2x, 512@2x
    let slots: [(&[u8; 4], u32); 11] = [
        (b"icp4", 16),
        (b"icp5", 32),
        (b"icp6", 64),
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic13", 256),
        (b"ic14", 512),
    ];
    let mut body = Vec::new();
    for (kind, size) in slots {
        let png = png_bytes(size);
        body.extend_from_slice(kind);
        body.extend_from_slice(&((png.len() + 8) as u32).to_be_bytes());
        body.extend_from_slice(&png);
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

/// Linux hicolor theme sizes written under assets/icons/hicolor.
#[cfg(test)]
pub const HICOLOR_SIZES: [u32; 8] = [16, 24, 32, 48, 64, 128, 256, 512];

/// The icon's background colour: deep blue, to set off the silver figure. The app's highlight colour
/// (ACCENT in app.rs) is a brighter shade of the same blue.
#[cfg(test)]
pub const ICON_BG: [f32; 3] = [28.0, 74.0, 168.0];

/// Recolour the warm, coloured background (paper, ground) to ICON_BG, keeping its texture and
/// shading; the grey figure and its ink lines (no colour) are left as they are. Returns the picture.
#[cfg(test)]
pub fn silver_background(img: &mut image::RgbaImage) -> image::RgbaImage {
    let silver = ICON_BG;
    let luma = |p: &image::Rgba<u8>| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
    let sat = |p: &image::Rgba<u8>| {
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        if mx < 1.0 { 0.0 } else { (mx - mn) / mx }
    };
    // the background's typical brightness: the median over clearly coloured pixels
    let mut bg: Vec<f32> = img.pixels().filter(|p| sat(p) > 0.35).map(luma).collect();
    bg.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let bg_luma = bg.get(bg.len() / 2).copied().unwrap_or(100.0);
    for p in img.pixels_mut() {
        // how much of this pixel is coloured background: none below 12% saturation, all above 30%
        let w = ((sat(p) - 0.12) / 0.18).clamp(0.0, 1.0);
        if w <= 0.0 {
            continue;
        }
        let l = luma(p);
        // keep the paper grain: brightness differences from the typical background, a little stronger
        let shade = (l - bg_luma) * 1.15;
        for k in 0..3 {
            let grey = (silver[k] + shade).clamp(0.0, 255.0);
            p[k] = (p[k] as f32 * (1.0 - w) + grey * w).round() as u8;
        }
    }
    img.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes assets/icon.ico, assets/icon.icns and assets/icons/hicolor/*/apps/actioncraft.png from
    /// assets/icon.png. Run by hand: `cargo test write_icons -- --ignored`.
    #[test]
    #[ignore]
    fn write_icons() {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        if std::env::var("ICON_SILVER").is_ok() {
            silver_background(&mut image::open(assets.join("icon.png")).unwrap().to_rgba8()).save(assets.join("icon.png")).unwrap();
            panic!("assets/icon.png now has a silver-grey background: run the test again (without ICON_SILVER)");
        }
        if let Ok(src) = std::env::var("ICON_SOURCE") {
            // a new master: any picture, centre-cropped square, 1024 px PNG
            let img = image::open(&src).expect("ICON_SOURCE picture");
            let side = img.width().min(img.height());
            let sq = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
            sq.resize_exact(1024, 1024, image::imageops::FilterType::Lanczos3).to_rgba8().save(assets.join("icon.png")).unwrap();
            panic!("assets/icon.png was replaced: run the test again (without ICON_SOURCE) so the new picture is built in");
        }
        std::fs::write(assets.join("icon.ico"), ico_bytes(&[16, 20, 24, 32, 40, 48, 64, 96, 128, 256])).unwrap();
        std::fs::write(assets.join("icon.icns"), icns_bytes()).unwrap();
        for s in HICOLOR_SIZES {
            let dir = assets.join("icons").join("hicolor").join(format!("{s}x{s}")).join("apps");
            std::fs::create_dir_all(&dir).unwrap();
            image::RgbaImage::from_raw(s, s, icon_rgba(s)).unwrap().save(dir.join("actioncraft.png")).unwrap();
        }
    }

    /// The master decodes, is big enough for every platform, and the built-in window icon is 256 px.
    #[test]
    fn master_icon_is_built_in() {
        let img = master();
        assert!(img.width() >= 512 && img.width() == img.height(), "{}x{}", img.width(), img.height());
        let d = icon_data();
        assert_eq!((d.width, d.height, d.rgba.len()), (256, 256, 256 * 256 * 4));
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
        let img = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (256, 256));
        let small = image::load_from_memory_with_format(&ico_bytes(&[32]), image::ImageFormat::Ico).unwrap().to_rgba8();
        let want = icon_rgba(32);
        let c = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(&small.into_raw()[c..c + 4], &want[c..c + 4]);
    }

    /// The .icns is well formed: header length matches and every entry is a PNG.
    #[test]
    fn icns_is_well_formed() {
        let b = icns_bytes();
        assert_eq!(&b[0..4], b"icns");
        assert_eq!(u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize, b.len());
        let mut at = 8;
        let mut n = 0;
        while at < b.len() {
            let len = u32::from_be_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
            assert_eq!(&b[at + 8..at + 12], b"\x89PNG");
            at += len;
            n += 1;
        }
        assert_eq!((at, n), (b.len(), 11));
    }
}
