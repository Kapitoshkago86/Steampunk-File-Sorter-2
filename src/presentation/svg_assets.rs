use eframe::egui;
use resvg::tiny_skia;
use resvg::usvg;

/// Crisp steampunk brass gear emblem SVG rendered via `resvg`.
pub const STEAMPUNK_GEAR_EMBLEM_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs>
    <radialGradient id="brass" cx="35%" cy="30%" r="70%">
      <stop offset="0%" stop-color="#f8e040"/>
      <stop offset="55%" stop-color="#c89020"/>
      <stop offset="100%" stop-color="#6b4208"/>
    </radialGradient>
  </defs>
  <g fill="url(#brass)" stroke="#3a2004" stroke-width="1.5">
    <path d="M28 4h8l2 7a21 21 0 0 1 5 2l6-4 6 6-4 6a21 21 0 0 1 2 5l7 2v8l-7 2a21 21 0 0 1-2 5l4 6-6 6-6-4a21 21 0 0 1-5 2l-2 7h-8l-2-7a21 21 0 0 1-5-2l-6 4-6-6 4-6a21 21 0 0 1-2-5l-7-2v-8l7-2a21 21 0 0 1 2-5l-4-6 6-6 6 4a21 21 0 0 1 5-2z"/>
  </g>
  <circle cx="32" cy="32" r="14" fill="#150c04" stroke="#e8c030" stroke-width="2"/>
  <circle cx="32" cy="32" r="6" fill="url(#brass)" stroke="#3a2004" stroke-width="1.2"/>
</svg>"##;

/// Crisp brass ocular lens SVG for the Ocular preview dialog.
pub const OCULAR_LENS_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs>
    <radialGradient id="glass" cx="35%" cy="30%" r="70%">
      <stop offset="0%" stop-color="#78f0d8" stop-opacity="0.9"/>
      <stop offset="60%" stop-color="#188870" stop-opacity="0.85"/>
      <stop offset="100%" stop-color="#0b2820" stop-opacity="0.95"/>
    </radialGradient>
  </defs>
  <circle cx="32" cy="32" r="27" fill="#c89020" stroke="#4a3008" stroke-width="2.5"/>
  <circle cx="32" cy="32" r="22" fill="#2c1608" stroke="#f8e040" stroke-width="1.5"/>
  <circle cx="32" cy="32" r="18" fill="url(#glass)"/>
  <ellipse cx="25" cy="24" rx="6" ry="3.5" transform="rotate(-25 25 24)" fill="#ffffff" fill-opacity="0.45"/>
</svg>"##;

/// Rasterizes raw SVG bytes into `(width, height, premultiplied_rgba)` fitting within `max_w x max_h`.
#[must_use]
pub fn rasterize_svg_rgba(svg_bytes: &[u8], max_w: u32, max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(svg_bytes, &opt).ok()?;
    let src_size = tree.size();
    let sw = src_size.width().max(1.0);
    let sh = src_size.height().max(1.0);

    let scale = (max_w as f32 / sw).min(max_h as f32 / sh);
    let out_w = (sw * scale).round().max(1.0) as u32;
    let out_h = (sh * scale).round().max(1.0) as u32;

    let mut pixmap = tiny_skia::Pixmap::new(out_w, out_h)?;
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    Some((out_w, out_h, pixmap.take()))
}

/// Loads (or retrieves from egui memory) a HiDPI-crisp SVG texture.
pub fn load_svg_texture(
    ctx: &egui::Context,
    cache_key: &str,
    svg_bytes: &[u8],
    logical_size: u32,
) -> Option<egui::TextureHandle> {
    let ppp = ctx.pixels_per_point().clamp(1.0, 4.0);
    let px = ((logical_size as f32) * ppp).round() as u32;
    let (w, h, rgba) = rasterize_svg_rgba(svg_bytes, px, px)?;
    let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &rgba);
    Some(ctx.load_texture(cache_key, img, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_steampunk_svgs_rasterize_cleanly() {
        let (w1, h1, data1) = rasterize_svg_rgba(STEAMPUNK_GEAR_EMBLEM_SVG, 64, 64).unwrap();
        assert_eq!((w1, h1), (64, 64));
        assert_eq!(data1.len(), 64 * 64 * 4);

        let (w2, h2, data2) = rasterize_svg_rgba(OCULAR_LENS_SVG, 48, 48).unwrap();
        assert_eq!((w2, h2), (48, 48));
        assert_eq!(data2.len(), 48 * 48 * 4);
    }

    #[test]
    fn invalid_svg_returns_none_without_panicking() {
        assert!(rasterize_svg_rgba(b"<not-valid-svg", 64, 64).is_none());
    }
}
