//! Little line drawings that show what each joint looks like (drawn with egui's painter,
//! so they stay sharp at any size and need no image files).

use crate::settings::JointKind;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Response, Sense, Shape, Stroke};

/// Draw the icon for `kind` in a square of `size` points and return its response (for hover text).
pub fn joint_icon(ui: &mut egui::Ui, kind: JointKind, size: f32, tint: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_joint_icon(ui.painter(), rect, kind, tint);
    resp.on_hover_text(format!("{}\n{}", kind.label(), kind.hint()))
}

pub fn paint_joint_icon(p: &egui::Painter, rect: Rect, kind: JointKind, tint: Color32) {
    let bg = Color32::from_rgb(34, 37, 45);
    p.rect_filled(rect, 5.0, bg);
    p.rect_stroke(rect, 5.0, Stroke::new(1.0_f32, tint.gamma_multiply(0.6)), egui::StrokeKind::Inside);
    let s = rect.width() / 40.0; // design on a 40 x 40 grid
    let at = |x: f32, y: f32| -> Pos2 { rect.min + vec2(x * s, y * s) };
    let line = Stroke::new(1.4 * s.max(0.6), tint);
    let fill = tint.gamma_multiply(0.35);
    let socket = Color32::from_gray(120);
    let thin = Stroke::new(1.0 * s.max(0.6), socket);
    match kind {
        JointKind::Peg => {
            // mushroom swivel: socket block with undercut groove, shaft, flared head
            p.add(Shape::convex_polygon(vec![at(8.0, 4.0), at(32.0, 4.0), at(32.0, 16.0), at(8.0, 16.0)], Color32::TRANSPARENT, thin));
            p.add(Shape::convex_polygon(vec![at(14.0, 8.0), at(26.0, 8.0), at(26.0, 14.0), at(14.0, 14.0)], Color32::TRANSPARENT, thin));
            p.add(Shape::convex_polygon(vec![at(17.0, 14.0), at(23.0, 14.0), at(23.0, 34.0), at(17.0, 34.0)], fill, line));
            p.add(Shape::convex_polygon(vec![at(15.0, 9.0), at(25.0, 9.0), at(25.0, 12.0), at(23.0, 14.0), at(17.0, 14.0), at(15.0, 12.0)], fill, line));
            p.line_segment([at(8.0, 34.0), at(32.0, 34.0)], thin);
        }
        JointKind::Ball => {
            // ball peg in a slotted flex-petal cup
            p.circle(at(20.0, 15.0), 7.0 * s, fill, line);
            p.add(Shape::convex_polygon(vec![at(17.5, 21.0), at(22.5, 21.0), at(22.5, 35.0), at(17.5, 35.0)], fill, line));
            let cup = egui::epaint::PathShape::line(
                (0..=12).map(|i| {
                    let a = std::f32::consts::PI * (0.15 + 0.7 * i as f32 / 12.0) + std::f32::consts::PI;
                    at(20.0 + 10.0 * a.cos(), 15.0 + 10.0 * a.sin())
                }).collect(),
                thin,
            );
            p.add(cup);
            for x in [14.0, 20.0, 26.0] {
                p.line_segment([at(x, 4.0), at(x, 9.0)], Stroke::new(1.6 * s, bg));
            }
        }
        JointKind::SwivelHinge => {
            // disc with pin hole + swivel peg off its edge (the separate insert)
            p.circle(at(24.0, 16.0), 10.0 * s, fill, line);
            p.circle(at(24.0, 16.0), 2.2 * s, bg, line);
            p.add(Shape::convex_polygon(vec![at(5.0, 14.0), at(14.0, 14.0), at(14.0, 18.0), at(5.0, 18.0)], fill, line));
            p.add(Shape::convex_polygon(vec![at(4.0, 12.0), at(7.0, 12.0), at(7.0, 20.0), at(4.0, 20.0)], fill, line));
            // U-slot outline below
            p.add(egui::epaint::PathShape::line(vec![at(12.0, 36.0), at(12.0, 28.0), at(36.0, 28.0), at(36.0, 36.0)], thin));
        }
        JointKind::Hinge => {
            // clevis fork (two cheeks) + tongue disc + one pin
            p.add(Shape::convex_polygon(vec![at(8.0, 4.0), at(14.0, 4.0), at(14.0, 24.0), at(8.0, 24.0)], Color32::TRANSPARENT, thin));
            p.add(Shape::convex_polygon(vec![at(26.0, 4.0), at(32.0, 4.0), at(32.0, 24.0), at(26.0, 24.0)], Color32::TRANSPARENT, thin));
            p.circle(at(20.0, 16.0), 6.5 * s, fill, line);
            p.add(Shape::convex_polygon(vec![at(16.0, 18.0), at(24.0, 18.0), at(24.0, 36.0), at(16.0, 36.0)], fill, line));
            p.line_segment([at(5.0, 16.0), at(35.0, 16.0)], Stroke::new(2.0 * s, tint));
        }
        JointKind::DoublePin => {
            // double-disc centre knuckle with two pins
            p.add(Shape::convex_polygon(vec![at(14.0, 12.0), at(26.0, 12.0), at(26.0, 28.0), at(14.0, 28.0)], fill, Stroke::NONE));
            p.circle(at(20.0, 12.0), 6.5 * s, fill, line);
            p.circle(at(20.0, 28.0), 6.5 * s, fill, line);
            for y in [12.0, 28.0] {
                p.circle(at(20.0, y), 1.8 * s, bg, line);
                p.line_segment([at(6.0, y), at(34.0, y)], thin);
            }
        }
        JointKind::TBar => {
            // double-ball barbell inside the pelvis
            p.add(egui::epaint::PathShape::closed_line(vec![at(6.0, 6.0), at(34.0, 6.0), at(34.0, 22.0), at(20.0, 30.0), at(6.0, 22.0)], thin));
            p.add(Shape::convex_polygon(vec![at(10.0, 17.0), at(30.0, 17.0), at(30.0, 21.0), at(10.0, 21.0)], fill, line));
            p.circle(at(9.0, 19.0), 5.0 * s, fill, line);
            p.circle(at(31.0, 19.0), 5.0 * s, fill, line);
            p.line_segment([at(9.0, 24.0), at(9.0, 36.0)], thin);
            p.line_segment([at(31.0, 24.0), at(31.0, 36.0)], thin);
        }
    }
    let _ = pos2;
}
