use crate::presentation::theme::{C, draw_vertical_gradient};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use eframe::epaint::{Mesh, Vertex};

/// Compact overflow formatter matching Python v1 `NixieDisplay._format_value`:
/// exact digits up to `10^digits - 1`, then compact `K` / `M` / `G` / `T` without losing leading digits.
fn format_nixie_text(value: u64, digits: usize) -> String {
    if digits == 0 {
        return String::new();
    }
    let max_exact = 10_u64.saturating_pow(digits as u32).saturating_sub(1);
    if value <= max_exact {
        return format!("{value:0digits$}");
    }
    let units = [
        (1_000_000_000_000_u64, 'T'),
        (1_000_000_000_u64, 'G'),
        (1_000_000_u64, 'M'),
        (1_000_u64, 'K'),
    ];
    for (divisor, suffix) in units {
        if value >= divisor {
            let scaled = value as f64 / divisor as f64;
            let one_dec = format!("{scaled:.1}{suffix}");
            if one_dec.len() <= digits {
                return format!("{one_dec:>digits$}");
            }
            let whole = format!("{:.0}{suffix}", scaled.round());
            if whole.len() <= digits {
                return format!("{whole:>digits$}");
            }
        }
    }
    let fallback = format!("{value}");
    if fallback.len() > digits {
        fallback.chars().take(digits).collect()
    } else {
        format!("{fallback:>digits$}")
    }
}

/// Vintage glowing Nixie vacuum-tube counter display matching Python v1 `main_window.png`.
pub fn draw_nixie_display(
    ui: &mut egui::Ui,
    caption: &str,
    value: u64,
    digits: usize,
    time_secs: f64,
    active: bool,
) {
    if digits == 0 {
        return;
    }
    let tube_w = 18.0_f32;
    let gap = 2.0_f32;
    let total_w = (digits as f32) * (tube_w + gap) + 12.0;
    let total_h = 62.0_f32;

    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), egui::Sense::hover());
    let painter = ui.painter();

    // Recessed mahogany-brass outer enclosure with subtle inner bevel
    draw_vertical_gradient(
        painter,
        rect,
        Color32::from_rgb(0x22, 0x12, 0x07),
        Color32::from_rgb(0x0f, 0x07, 0x03),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.3_f32, C::BR_MID),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect.shrink(1.6),
        CornerRadius::same(4),
        Stroke::new(0.7_f32, Color32::from_rgba_unmultiplied(0x10, 0x06, 0x02, 180)),
        egui::StrokeKind::Inside,
    );

    // 4 tiny corner brass rivets
    for rpos in [
        Pos2::new(rect.left() + 4.5, rect.top() + 4.5),
        Pos2::new(rect.right() - 4.5, rect.top() + 4.5),
        Pos2::new(rect.left() + 4.5, rect.bottom() - 4.5),
        Pos2::new(rect.right() - 4.5, rect.bottom() - 4.5),
    ] {
        painter.circle_filled(rpos, 1.3, C::BR_MID);
        painter.circle_filled(Pos2::new(rpos.x - 0.3, rpos.y - 0.3), 0.6, C::BR_SHINE);
    }

    // Top caption nameplate (`ФАЙЛОВ`, `ОБЪЁМ · МБ`, `ДУБЛИКАТЫ`, `СКОРОСТЬ · КБ/С`)
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 7.5),
        egui::Align2::CENTER_CENTER,
        caption,
        FontId::proportional(8.0),
        C::TXT_CREAM,
    );

    let formatted = format_nixie_text(value, digits);
    let chars: Vec<char> = formatted.chars().collect();
    let first_non_zero = chars.iter().position(|&c| c != '0' && c != ' ');

    let start_x = rect.left() + 7.0;
    let tube_top = rect.top() + 14.0;
    let tube_h = 37.0_f32;

    for (idx, ch) in chars.iter().enumerate() {
        let tx = start_x + (idx as f32) * (tube_w + gap);
        let tube_rect = Rect::from_min_size(Pos2::new(tx, tube_top), Vec2::new(tube_w, tube_h));
        let tube_painter = painter.with_clip_rect(tube_rect);

        // Deep vacuum glass capsule background
        draw_vertical_gradient(
            &tube_painter,
            tube_rect,
            Color32::from_rgb(0x16, 0x0b, 0x05),
            Color32::from_rgb(0x0c, 0x05, 0x02),
        );

        // Bottom ceramic & brass socket collar
        let collar = Rect::from_min_max(
            Pos2::new(tube_rect.left() + 1.5, tube_rect.bottom() - 4.5),
            Pos2::new(tube_rect.right() - 1.5, tube_rect.bottom() - 1.0),
        );
        tube_painter.rect_filled(collar, 1.0, Color32::from_rgb(0x32, 0x1c, 0x0c));
        tube_painter.line_segment(
            [
                Pos2::new(collar.left(), collar.top()),
                Pos2::new(collar.right(), collar.top()),
            ],
            Stroke::new(0.8_f32, C::CU_DARK),
        );

        // Subtle internal anode wire mesh
        let mesh_col = Color32::from_rgba_unmultiplied(150, 90, 40, 26);
        for gy in [0.26, 0.46, 0.66] {
            let y = tube_rect.top() + tube_h * gy;
            tube_painter.line_segment(
                [Pos2::new(tube_rect.left() + 2.5, y), Pos2::new(tube_rect.right() - 2.5, y)],
                Stroke::new(0.55_f32, mesh_col),
            );
        }

        let is_dim = matches!(ch, ' ')
            || (*ch == '0' && first_non_zero.is_none_or(|nz| idx < nz) && idx + 1 < chars.len());
        let phase = (idx as f64) * 1.7;
        let flicker = if active && !is_dim {
            ((time_secs * 7.0 + phase).sin() * 0.04 + 0.96) as f32
        } else {
            1.0
        };

        if !is_dim {
            // Smooth radial neon aura strictly inside the glass tube (zero hard circle edges)
            let center = Pos2::new(tube_rect.center().x, tube_rect.center().y - 1.5);
            let rx = tube_w * 0.44;
            let ry = tube_h * 0.34;
            let segs = 16usize;
            let mut mesh = Mesh::default();
            mesh.vertices.push(Vertex {
                pos: center,
                uv: Pos2::ZERO,
                color: Color32::from_rgba_unmultiplied(255, 130, 35, (38.0 * flicker) as u8),
            });
            for i in 0..=segs {
                let ang = (i as f32 / segs as f32) * std::f32::consts::TAU;
                mesh.vertices.push(Vertex {
                    pos: Pos2::new(center.x + ang.cos() * rx, center.y + ang.sin() * ry),
                    uv: Pos2::ZERO,
                    color: Color32::TRANSPARENT,
                });
            }
            for i in 1..=segs {
                mesh.indices.extend_from_slice(&[0, i as u32, (i + 1) as u32]);
            }
            tube_painter.add(Shape::mesh(mesh));
        }

        if *ch != ' ' {
            let digit_pos = Pos2::new(tube_rect.center().x, tube_rect.center().y - 1.5);
            let digit_col = if is_dim {
                Color32::from_rgb(0x4a, 0x28, 0x14)
            } else {
                Color32::from_rgb(255, (185.0 * flicker) as u8, 62)
            };
            if !is_dim {
                // Delicate filament bloom without muddying the digit
                tube_painter.text(
                    digit_pos,
                    egui::Align2::CENTER_CENTER,
                    ch.to_string(),
                    FontId::monospace(18.5),
                    Color32::from_rgba_unmultiplied(255, 95, 15, 36),
                );
            }
            tube_painter.text(
                digit_pos,
                egui::Align2::CENTER_CENTER,
                ch.to_string(),
                FontId::monospace(17.5),
                digit_col,
            );
        }

        // Left optical glass reflection streak & right warm catchlight
        tube_painter.line_segment(
            [
                Pos2::new(tube_rect.left() + 2.4, tube_rect.top() + 5.0),
                Pos2::new(tube_rect.left() + 2.4, tube_rect.bottom() - 6.5),
            ],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 245, 220, 34)),
        );
        tube_painter.line_segment(
            [
                Pos2::new(tube_rect.right() - 2.2, tube_rect.top() + 7.0),
                Pos2::new(tube_rect.right() - 2.2, tube_rect.bottom() - 8.0),
            ],
            Stroke::new(0.7_f32, Color32::from_rgba_unmultiplied(255, 205, 140, 14)),
        );

        painter.rect_stroke(
            tube_rect,
            CornerRadius::same(6),
            Stroke::new(
                0.9_f32,
                if is_dim {
                    Color32::from_rgb(0x4b, 0x2c, 0x14)
                } else {
                    Color32::from_rgb(0xb8, 0x7c, 0x2a)
                },
            ),
            egui::StrokeKind::Inside,
        );
    }

    // Bottom horizontal brass trim rail
    painter.line_segment(
        [
            Pos2::new(rect.left() + 8.0, rect.bottom() - 4.0),
            Pos2::new(rect.right() - 8.0, rect.bottom() - 4.0),
        ],
        Stroke::new(1.4_f32, C::BR_MID),
    );
}

#[cfg(test)]
mod tests {
    use super::format_nixie_text;

    #[test]
    fn formats_exact_and_compact_overflow_without_truncating_leading_digits() {
        assert_eq!(format_nixie_text(0, 6), "000000");
        assert_eq!(format_nixie_text(42, 5), "00042");
        assert_eq!(format_nixie_text(99_999, 5), "99999");
        assert_eq!(format_nixie_text(100_000, 5), " 100K");
        assert_eq!(format_nixie_text(1_234_567, 5), " 1.2M");
        assert_eq!(format_nixie_text(123_456_789, 5), " 123M");
        assert_eq!(format_nixie_text(1_234_567_890, 5), " 1.2G");
        assert_eq!(format_nixie_text(123_456_789_000, 5), " 123G");
        assert_eq!(format_nixie_text(0, 0), "");
    }
}
