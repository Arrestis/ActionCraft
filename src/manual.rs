//! The built-in User Manual: USER_MANUAL.md compiled into the app, shown in a searchable window with
//! a section list, coloured tip/note callouts and small painted diagrams (the `<!-- diagram: … -->`
//! markers in the Markdown; GitHub shows the plain-text sketch that follows each marker instead).

use crate::app::{App, ACCENT};
use eframe::egui::{self, pos2, vec2, Color32, FontId, Pos2, Rect, RichText, Shape, Stroke, StrokeKind};
use egui::text::{LayoutJob, TextFormat};

pub const MANUAL_MD: &str = include_str!("../USER_MANUAL.md");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Callout {
    Tip,
    Note,
    Warning,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Block {
    Sub(String),
    Para(String),
    Bullet(usize, String),
    Numbered(usize, String, String),
    Callout(Callout, String),
    Code(String),
    Table(Vec<Vec<String>>),
    Diagram(String),
    Rule,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub title: String,
    pub blocks: Vec<Block>,
    /// Lower-case plain text of the whole section, for searching.
    pub text: String,
}

impl Section {
    pub fn subheadings(&self) -> impl Iterator<Item = &str> {
        self.blocks.iter().filter_map(|b| if let Block::Sub(t) = b { Some(t.as_str()) } else { None })
    }
    pub fn matches(&self, query: &str) -> usize {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return 0;
        }
        self.text.matches(q.as_str()).count()
    }
}

/// Inline Markdown to plain text (for searching): drops ** and ` and keeps link text.
fn plain(s: &str) -> String {
    inline_spans(s).into_iter().map(|(t, _)| t).collect()
}

/// Split one Markdown file into sections at each `## ` heading (the part before the first is "Welcome").
pub fn parse(md: &str) -> Vec<Section> {
    let mut sections = vec![Section { title: "Welcome".into(), blocks: Vec::new(), text: String::new() }];
    let mut code: Option<String> = None;
    let mut para = String::new();
    let mut quote = String::new();
    let mut table: Vec<Vec<String>> = Vec::new();
    // flush the paragraph / callout / table being collected
    fn flush(sec: &mut Section, para: &mut String, quote: &mut String, table: &mut Vec<Vec<String>>) {
        if !para.trim().is_empty() {
            sec.blocks.push(Block::Para(para.trim().to_string()));
        }
        para.clear();
        if !quote.trim().is_empty() {
            let q = quote.trim().to_string();
            let (kind, body) = [("**Tip:**", Callout::Tip), ("**Note:**", Callout::Note), ("**Warning:**", Callout::Warning)]
                .iter()
                .find_map(|(tag, k)| q.strip_prefix(tag).map(|b| (*k, b.trim().to_string())))
                .unwrap_or((Callout::Note, q));
            sec.blocks.push(Block::Callout(kind, body));
        }
        quote.clear();
        if !table.is_empty() {
            sec.blocks.push(Block::Table(std::mem::take(table)));
        }
    }
    for raw in md.lines() {
        let line = raw.trim_end();
        let sec = sections.last_mut().unwrap();
        if let Some(buf) = code.as_mut() {
            if line.trim_start().starts_with("```") {
                let text = std::mem::take(buf);
                code = None;
                // a sketch right after a diagram marker is only for GitHub readers
                if !matches!(sec.blocks.last(), Some(Block::Diagram(_))) {
                    sec.blocks.push(Block::Code(text));
                }
            } else {
                buf.push_str(line);
                buf.push('\n');
            }
            continue;
        }
        let t = line.trim_start();
        let indent = (line.len() - t.len()) / 2;
        if t.starts_with("```") {
            flush(sec, &mut para, &mut quote, &mut table);
            code = Some(String::new());
        } else if let Some(name) = t.strip_prefix("<!-- diagram:").and_then(|r| r.strip_suffix("-->")) {
            flush(sec, &mut para, &mut quote, &mut table);
            sec.blocks.push(Block::Diagram(name.trim().to_string()));
        } else if let Some(h) = t.strip_prefix("## ") {
            flush(sec, &mut para, &mut quote, &mut table);
            sections.push(Section { title: plain(h.trim()), blocks: Vec::new(), text: String::new() });
        } else if let Some(h) = t.strip_prefix("### ") {
            flush(sec, &mut para, &mut quote, &mut table);
            sec.blocks.push(Block::Sub(plain(h.trim())));
        } else if t.starts_with("# ") {
            flush(sec, &mut para, &mut quote, &mut table);
        } else if let Some(q) = t.strip_prefix('>') {
            if !para.is_empty() || !table.is_empty() {
                let mut q2 = std::mem::take(&mut quote);
                flush(sec, &mut para, &mut String::new(), &mut table);
                std::mem::swap(&mut quote, &mut q2);
            }
            quote.push_str(q.trim());
            quote.push(' ');
        } else if t.starts_with('|') {
            if !para.is_empty() || !quote.is_empty() {
                flush(sec, &mut para, &mut quote, &mut Vec::new());
            }
            let cells: Vec<String> = t.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
            if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':')) {
                table.push(cells);
            }
        } else if t == "---" {
            flush(sec, &mut para, &mut quote, &mut table);
            sec.blocks.push(Block::Rule);
        } else if let Some(b) = t.strip_prefix("- ") {
            flush(sec, &mut para, &mut quote, &mut table);
            sec.blocks.push(Block::Bullet(indent, b.to_string()));
        } else if let Some((num, rest)) = t.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            flush(sec, &mut para, &mut quote, &mut table);
            sec.blocks.push(Block::Numbered(indent, num.to_string(), rest.to_string()));
        } else if t.is_empty() {
            flush(sec, &mut para, &mut quote, &mut table);
        } else if para.is_empty() && quote.is_empty() && indent > 0 {
            // a continuation line of the previous list item
            match sec.blocks.last_mut() {
                Some(Block::Bullet(_, s)) | Some(Block::Numbered(_, _, s)) => {
                    s.push(' ');
                    s.push_str(t);
                }
                _ => para.push_str(t),
            }
        } else {
            para.push_str(t);
            para.push(' ');
        }
    }
    let last = sections.last_mut().unwrap();
    flush(last, &mut para, &mut quote, &mut table);
    for s in sections.iter_mut() {
        let mut text = s.title.to_lowercase();
        for b in &s.blocks {
            let piece = match b {
                Block::Sub(t) | Block::Para(t) | Block::Bullet(_, t) | Block::Numbered(_, _, t) | Block::Callout(_, t) | Block::Code(t) => plain(t),
                Block::Table(rows) => rows.iter().flatten().map(|c| plain(c)).collect::<Vec<_>>().join(" "),
                Block::Diagram(_) | Block::Rule => String::new(),
            };
            text.push('\n');
            text.push_str(&piece.to_lowercase());
        }
        s.text = text;
    }
    sections.retain(|s| !s.blocks.is_empty());
    sections
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Span {
    Text,
    Bold,
    Code,
}

/// **bold**, `code` and [links](url) (shown as their text).
fn inline_spans(s: &str) -> Vec<(String, Span)> {
    let mut out: Vec<(String, Span)> = Vec::new();
    let mut cur = String::new();
    let mut bold = false;
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let push = |out: &mut Vec<(String, Span)>, cur: &mut String, kind: Span| {
        if !cur.is_empty() {
            out.push((std::mem::take(cur), kind));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            push(&mut out, &mut cur, if bold { Span::Bold } else { Span::Text });
            bold = !bold;
            i += 2;
        } else if c == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|&x| x == '`') {
                push(&mut out, &mut cur, if bold { Span::Bold } else { Span::Text });
                out.push((chars[i + 1..i + 1 + end].iter().collect(), Span::Code));
                i += end + 2;
            } else {
                cur.push(c);
                i += 1;
            }
        } else if c == '[' {
            // [text](url) -> text
            let close = chars[i..].iter().position(|&x| x == ']').map(|p| p + i);
            match close {
                Some(cl) if chars.get(cl + 1) == Some(&'(') => {
                    let end = chars[cl..].iter().position(|&x| x == ')').map(|p| p + cl);
                    cur.extend(&chars[i + 1..cl]);
                    i = end.map(|e| e + 1).unwrap_or(cl + 1);
                }
                _ => {
                    cur.push(c);
                    i += 1;
                }
            }
        } else {
            cur.push(c);
            i += 1;
        }
    }
    push(&mut out, &mut cur, if bold { Span::Bold } else { Span::Text });
    out
}

/// A wrapped text layout with bold / code styling and search matches highlighted.
fn rich(text: &str, size: f32, color: Color32, query: &str, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let q = query.trim().to_lowercase();
    for (t, kind) in inline_spans(text) {
        let mut fmt = TextFormat { font_id: FontId::proportional(size), color, ..Default::default() };
        match kind {
            Span::Bold => fmt.color = Color32::WHITE,
            Span::Code => {
                fmt.font_id = FontId::monospace(size - 1.0);
                fmt.color = Color32::from_rgb(255, 205, 150);
                fmt.background = Color32::from_rgb(45, 48, 58);
            }
            Span::Text => {}
        }
        let lower = t.to_lowercase();
        if q.is_empty() || lower.len() != t.len() {
            job.append(&t, 0.0, fmt);
            continue;
        }
        let mut start = 0;
        for (at, m) in lower.match_indices(q.as_str()) {
            job.append(&t[start..at], 0.0, fmt.clone());
            let mut hi = fmt.clone();
            hi.background = Color32::from_rgb(150, 95, 20);
            hi.color = Color32::WHITE;
            job.append(&t[at..at + m.len()], 0.0, hi);
            start = at + m.len();
        }
        job.append(&t[start..], 0.0, fmt);
    }
    job
}

const BODY: f32 = 14.0;
const TEXT: Color32 = Color32::from_rgb(214, 217, 224);

fn show_blocks(ui: &mut egui::Ui, sec: &Section, query: &str, scroll_to: &mut Option<String>) {
    for b in &sec.blocks {
        let w = ui.available_width();
        match b {
            Block::Sub(t) => {
                ui.add_space(10.0);
                let r = ui.label(RichText::new(t).size(17.0).strong().color(ACCENT));
                if scroll_to.as_deref() == Some(t.as_str()) {
                    r.scroll_to_me(Some(egui::Align::TOP));
                    *scroll_to = None;
                }
                ui.add_space(2.0);
            }
            Block::Para(t) => {
                ui.label(rich(t, BODY, TEXT, query, w));
                ui.add_space(4.0);
            }
            Block::Bullet(indent, t) | Block::Numbered(indent, _, t) => {
                let mark = match b {
                    Block::Numbered(_, n, _) => format!("{n}."),
                    _ if *indent > 0 => "–".into(),
                    _ => "•".into(),
                };
                ui.horizontal_top(|ui| {
                    ui.add_space(6.0 + 18.0 * *indent as f32);
                    ui.add_sized([18.0, 18.0], egui::Label::new(RichText::new(mark).color(ACCENT).strong()));
                    let w = ui.available_width();
                    ui.label(rich(t, BODY, TEXT, query, w));
                });
            }
            Block::Callout(kind, t) => {
                let (icon, name, col) = match kind {
                    Callout::Tip => ("💡", "Tip", Color32::from_rgb(90, 200, 120)),
                    Callout::Note => ("ℹ", "Note", Color32::from_rgb(90, 160, 240)),
                    Callout::Warning => ("⚠", "Warning", Color32::from_rgb(240, 170, 60)),
                };
                ui.add_space(4.0);
                let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 28);
                egui::Frame::new().fill(fill).stroke(Stroke::new(1.0_f32, col)).corner_radius(6.0).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    ui.set_width(w - 18.0);
                    ui.label(RichText::new(format!("{icon} {name}")).strong().color(col));
                    let w2 = ui.available_width();
                    ui.label(rich(t, BODY, TEXT, query, w2));
                });
                ui.add_space(4.0);
            }
            Block::Code(t) => {
                egui::Frame::new().fill(Color32::from_rgb(22, 24, 29)).corner_radius(4.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                    ui.label(RichText::new(t.trim_end()).monospace().color(Color32::from_rgb(200, 220, 200)));
                });
            }
            Block::Table(rows) => {
                ui.add_space(4.0);
                egui::Frame::new().stroke(Stroke::new(1.0_f32, Color32::from_gray(70))).corner_radius(4.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                    egui::Grid::new(ui.next_auto_id()).striped(true).spacing([18.0, 6.0]).show(ui, |ui| {
                        for (i, row) in rows.iter().enumerate() {
                            for cell in row {
                                if i == 0 {
                                    ui.label(RichText::new(plain(cell)).strong().color(ACCENT));
                                } else {
                                    ui.label(rich(cell, BODY - 0.5, TEXT, query, 260.0));
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(4.0);
            }
            Block::Diagram(name) => {
                ui.add_space(4.0);
                diagram(ui, name);
                ui.add_space(4.0);
            }
            Block::Rule => {
                ui.separator();
            }
        }
    }
}

// ---------------------------------------------------------------- diagrams

fn label(p: &egui::Painter, at: Pos2, align: egui::Align2, text: &str, col: Color32) {
    p.text(at, align, text, FontId::proportional(12.5), col);
}

fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, col: Color32, w: f32) {
    p.line_segment([a, b], Stroke::new(w, col));
    let d = (b - a).normalized();
    let n = vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(vec![b, b - d * 9.0 + n * 4.5, b - d * 9.0 - n * 4.5], col, Stroke::NONE));
}

/// Small explanatory pictures for the manual (steps, fit gap, standing, gizmo, range of motion,
/// hollowing, pins).
pub fn diagram(ui: &mut egui::Ui, name: &str) {
    let width = ui.available_width().min(560.0);
    let height = match name {
        "steps" => 64.0,
        _ => 160.0,
    };
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8.0, Color32::from_rgb(24, 26, 32));
    p.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, Color32::from_gray(60)), StrokeKind::Inside);
    let c = rect.center();
    let grey = Color32::from_gray(170);
    let orange = Color32::from_rgb(255, 150, 60);
    let cyan = Color32::from_rgb(70, 220, 235);
    match name {
        "steps" => {
            let names = ["1 Pics to 3D", "2 Sculpt & Scale", "3 Separate Parts", "4 Place Joints", "5 Relief, Pose & Export"];
            let gap = 16.0;
            let bw = (width - 24.0 - gap * 4.0) / 5.0;
            for (i, n) in names.iter().enumerate() {
                let x = rect.left() + 12.0 + i as f32 * (bw + gap);
                let r = Rect::from_min_size(pos2(x, c.y - 17.0), vec2(bw, 34.0));
                p.rect_filled(r, 7.0, if i == 0 { ACCENT } else { Color32::from_rgb(46, 50, 60) });
                p.text(r.center(), egui::Align2::CENTER_CENTER, n, FontId::proportional(12.5), if i == 0 { Color32::BLACK } else { Color32::from_gray(230) });
                if i < 4 {
                    arrow(&p, pos2(r.right() + 2.0, c.y), pos2(r.right() + gap - 2.0, c.y), grey, 1.5);
                }
            }
        }
        "joint-fit" => {
            let o = c + vec2(-110.0, 0.0);
            let limb = Rect::from_center_size(o, vec2(130.0, 120.0));
            p.rect_filled(limb, 10.0, Color32::from_rgb(110, 120, 140));
            let sock = Rect::from_center_size(o, vec2(70.0, 70.0));
            p.rect_filled(sock, 6.0, Color32::from_rgb(24, 26, 32));
            let peg = Rect::from_center_size(o, vec2(58.0, 58.0));
            p.rect_filled(peg, 5.0, ACCENT);
            label(&p, peg.center(), egui::Align2::CENTER_CENTER, "peg", Color32::BLACK);
            let tx = rect.left() + width * 0.5;
            arrow(&p, pos2(tx, c.y - 32.0), pos2(sock.right() - 2.0, c.y - 32.0), Color32::from_rgb(255, 230, 120), 1.2);
            label(&p, pos2(tx + 6.0, c.y - 32.0), egui::Align2::LEFT_CENTER, "gap: 0.15–0.30 mm resin · 0.25–0.45 mm filament", TEXT);
            arrow(&p, pos2(tx, c.y + 32.0), pos2(limb.right() - 6.0, c.y + 32.0), Color32::from_rgb(160, 200, 255), 1.2);
            label(&p, pos2(tx + 6.0, c.y + 32.0), egui::Align2::LEFT_CENTER, "wall: at least 1.5 mm resin · 2.0 mm filament", TEXT);
            label(&p, pos2(o.x, limb.bottom() + 9.0), egui::Align2::CENTER_CENTER, "limb (cut open)", grey);
        }
        "upright" => {
            let ground = rect.bottom() - 22.0;
            let top = rect.top() + 16.0;
            let x = c.x - 60.0;
            let s = Stroke::new(3.0_f32, Color32::from_rgb(200, 205, 215));
            let head_r = 11.0;
            p.circle_stroke(pos2(x, top + head_r), head_r, s);
            let neck = top + 2.0 * head_r;
            let hip = ground - 52.0;
            p.line_segment([pos2(x, neck), pos2(x, hip)], s);
            p.line_segment([pos2(x - 26.0, neck + 26.0), pos2(x, neck + 10.0)], s);
            p.line_segment([pos2(x + 26.0, neck + 26.0), pos2(x, neck + 10.0)], s);
            p.line_segment([pos2(x, hip), pos2(x - 16.0, ground)], s);
            p.line_segment([pos2(x, hip), pos2(x + 16.0, ground)], s);
            p.line_segment([pos2(rect.left() + 20.0, ground), pos2(rect.right() - 20.0, ground)], Stroke::new(2.0_f32, Color32::from_rgb(90, 200, 120)));
            label(&p, pos2(rect.right() - 24.0, ground - 9.0), egui::Align2::RIGHT_CENTER, "ground: feet flat", Color32::from_rgb(90, 200, 120));
            let hx = x + 60.0;
            arrow(&p, pos2(hx, ground - 2.0), pos2(hx, top), ACCENT, 1.5);
            arrow(&p, pos2(hx, top), pos2(hx, ground - 2.0), ACCENT, 1.5);
            label(&p, pos2(hx + 10.0, c.y - 10.0), egui::Align2::LEFT_CENTER, "140 mm = 5.5 in tall", TEXT);
        }
        "gizmo" => {
            let o = c + vec2(-90.0, 14.0);
            p.circle_stroke(o, 46.0, Stroke::new(2.0_f32, Color32::from_rgb(230, 200, 90)));
            arrow(&p, o, o + vec2(78.0, 0.0), Color32::from_rgb(235, 80, 80), 3.0);
            arrow(&p, o, o + vec2(0.0, -64.0), Color32::from_rgb(90, 210, 100), 3.0);
            arrow(&p, o, o + vec2(-44.0, 40.0), Color32::from_rgb(90, 140, 255), 3.0);
            p.rect_filled(Rect::from_center_size(o + vec2(56.0, -42.0), vec2(10.0, 10.0)), 2.0, Color32::from_gray(220));
            p.circle_filled(o, 6.0, Color32::WHITE);
            label(&p, o + vec2(84.0, 0.0), egui::Align2::LEFT_CENTER, "X", Color32::from_rgb(235, 80, 80));
            label(&p, o + vec2(0.0, -72.0), egui::Align2::CENTER_CENTER, "Y", Color32::from_rgb(90, 210, 100));
            label(&p, o + vec2(-52.0, 48.0), egui::Align2::CENTER_CENTER, "Z", Color32::from_rgb(90, 140, 255));
            let tx = c.x + 20.0;
            for (i, (k, t)) in [("W", "Move: drag an arrow (or the centre dot)"), ("E", "Rotate: drag the ring"), ("R", "Scale: drag the white box (size)"), ("L", "Switch World / Local directions"), ("Esc", "Deselect")].iter().enumerate() {
                let y = rect.top() + 26.0 + i as f32 * 24.0;
                let key = Rect::from_min_size(pos2(tx, y - 9.0), vec2(30.0, 18.0));
                p.rect_filled(key, 4.0, Color32::from_rgb(60, 64, 76));
                p.text(key.center(), egui::Align2::CENTER_CENTER, k, FontId::monospace(12.0), Color32::WHITE);
                label(&p, pos2(tx + 38.0, y), egui::Align2::LEFT_CENTER, t, TEXT);
            }
        }
        "rom" => {
            let o = c + vec2(-60.0, 30.0);
            let r = 90.0;
            let mut fan = vec![o];
            for k in 0..=24 {
                let a = (-160.0 + 120.0 * k as f32 / 24.0f32).to_radians();
                fan.push(o + vec2(a.cos(), a.sin()) * r);
            }
            for w in fan[1..].windows(2) {
                p.add(Shape::convex_polygon(vec![o, w[0], w[1]], Color32::from_rgba_unmultiplied(255, 150, 60, 45), Stroke::NONE));
            }
            p.add(Shape::line(fan[1..].to_vec(), Stroke::new(2.0_f32, orange)));
            p.line_segment([o, fan[1]], Stroke::new(1.5_f32, orange));
            p.line_segment([o, *fan.last().unwrap()], Stroke::new(1.5_f32, orange));
            label(&p, fan[1] + vec2(-4.0, -8.0), egui::Align2::RIGHT_BOTTOM, "min", orange);
            label(&p, *fan.last().unwrap() + vec2(4.0, -8.0), egui::Align2::LEFT_BOTTOM, "max", orange);
            let ring: Vec<Pos2> = (0..=40).map(|k| {
                let a = (200.0 + 140.0 * k as f32 / 40.0f32).to_radians();
                o + vec2(a.cos() * 34.0, a.sin() * 12.0 + 18.0)
            }).collect();
            p.add(Shape::line(ring, Stroke::new(2.0_f32, cyan)));
            p.circle_filled(o, 6.0, Color32::WHITE);
            label(&p, pos2(c.x + 70.0, c.y - 20.0), egui::Align2::LEFT_CENTER, "orange = bend (min to max)", orange);
            label(&p, pos2(c.x + 70.0, c.y + 4.0), egui::Align2::LEFT_CENTER, "cyan = twist / swing / spread", cyan);
            label(&p, pos2(c.x + 70.0, c.y + 28.0), egui::Align2::LEFT_CENTER, "white dot = the joint's pivot", TEXT);
        }
        "hollow" => {
            let o = c + vec2(-90.0, -4.0);
            let outer = Rect::from_center_size(o, vec2(150.0, 112.0));
            p.rect_filled(outer, 12.0, Color32::from_rgb(110, 120, 140));
            let inner = outer.shrink(16.0);
            p.rect_filled(inner, 6.0, Color32::from_rgb(24, 26, 32));
            let hole = Rect::from_center_size(pos2(o.x, outer.bottom() - 8.0), vec2(22.0, 17.0));
            p.rect_filled(hole, 0.0, Color32::from_rgb(24, 26, 32));
            arrow(&p, pos2(o.x, inner.bottom() - 18.0), pos2(o.x, outer.bottom() + 12.0), Color32::from_rgb(120, 200, 255), 1.5);
            label(&p, inner.center() - vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, "hollow", grey);
            let tx = c.x + 10.0;
            arrow(&p, pos2(tx, outer.top() + 8.0), pos2(outer.right() - 4.0, outer.top() + 8.0), Color32::from_rgb(160, 200, 255), 1.2);
            label(&p, pos2(tx + 6.0, outer.top() + 8.0), egui::Align2::LEFT_CENTER, "wall: 1.5–2.0 mm", TEXT);
            arrow(&p, pos2(tx, outer.bottom() - 8.0), pos2(hole.right() + 2.0, outer.bottom() - 8.0), Color32::from_rgb(120, 200, 255), 1.2);
            label(&p, pos2(tx + 6.0, outer.bottom() - 8.0), egui::Align2::LEFT_CENTER, "drain hole: 2–3 mm, resin runs out", TEXT);
        }
        "pin" => {
            let o = c + vec2(-80.0, 0.0);
            let col = [Color32::from_rgb(110, 120, 140), ACCENT, Color32::from_rgb(110, 120, 140)];
            let names = ["cheek", "tongue", "cheek"];
            for i in 0..3 {
                let r = Rect::from_center_size(o + vec2((i as f32 - 1.0) * 46.0, 0.0), vec2(38.0, 100.0));
                p.rect_filled(r, 6.0, col[i]);
                label(&p, pos2(r.center().x, r.bottom() + 10.0), egui::Align2::CENTER_CENTER, names[i], grey);
            }
            p.line_segment([o + vec2(-90.0, 0.0), o + vec2(90.0, 0.0)], Stroke::new(5.0_f32, Color32::from_rgb(230, 230, 235)));
            label(&p, pos2(c.x + 20.0, c.y - 12.0), egui::Align2::LEFT_CENTER, "1.5 mm pin through all three layers", TEXT);
            label(&p, pos2(c.x + 20.0, c.y + 10.0), egui::Align2::LEFT_CENTER, "printed pin, or 1.5 mm brass / steel rod", grey);
        }
        _ => {
            label(&p, c, egui::Align2::CENTER_CENTER, name, grey);
        }
    }
}

// ---------------------------------------------------------------- window

#[derive(Default)]
pub struct ManualState {
    pub open: bool,
    pub query: String,
    pub section: usize,
    pub scroll_to: Option<String>,
    pub sections: Vec<Section>,
}

impl App {
    /// The "?" User Manual window: section list + search on the left, the chosen section on the right.
    pub fn manual_window(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.manual.open = !self.manual.open;
        }
        if !self.manual.open {
            return;
        }
        if self.manual.sections.is_empty() {
            self.manual.sections = parse(MANUAL_MD);
        }
        let mut open = true;
        let st = &mut self.manual;
        // a fixed size (most of the screen) keeps long lines wrapping instead of widening the window
        let screen = ctx.screen_rect().size();
        let size = vec2((screen.x * 0.72).clamp(520.0, 1100.0), (screen.y * 0.74).clamp(340.0, 820.0));
        egui::Window::new(RichText::new("📖 ActionCraft User Manual").strong())
            .open(&mut open)
            .fixed_size(size)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .constrain(true)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                // two fixed-width columns: the section list with search, and the chosen section
                let toc_w = 230.0;
                let h = size.y - 8.0;
                let body_w = (size.x - toc_w - 24.0).max(200.0);
                ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(toc_w, h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_min_size(vec2(toc_w, h));
                    ui.set_max_width(toc_w);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("🔍");
                        ui.add(egui::TextEdit::singleline(&mut st.query).hint_text("Search the manual…").desired_width(f32::INFINITY));
                    });
                    let q = st.query.trim().to_string();
                    if !q.is_empty() {
                        let total: usize = st.sections.iter().map(|s| s.matches(&q)).sum();
                        ui.label(RichText::new(if total == 0 { "No matches".to_string() } else { format!("{total} match(es)") }).size(12.0).color(Color32::from_gray(150)));
                        // jump to the first section that matches
                        if st.sections.get(st.section).map(|s| s.matches(&q) == 0).unwrap_or(true) {
                            if let Some(i) = st.sections.iter().position(|s| s.matches(&q) > 0) {
                                st.section = i;
                            }
                        }
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt("manual_toc_scroll").show(ui, |ui| {
                        for i in 0..st.sections.len() {
                            let hits = st.sections[i].matches(&q);
                            if !q.is_empty() && hits == 0 {
                                continue;
                            }
                            let title = st.sections[i].title.clone();
                            let text = if hits > 0 { format!("{title}  ({hits})") } else { title };
                            if ui.selectable_label(st.section == i, RichText::new(text).strong()).clicked() {
                                st.section = i;
                                st.scroll_to = None;
                            }
                            if st.section == i {
                                let subs: Vec<String> = st.sections[i].subheadings().map(|s| s.to_string()).collect();
                                for sub in subs {
                                    ui.horizontal(|ui| {
                                        ui.add_space(14.0);
                                        if ui.link(RichText::new(&sub).size(12.5).color(Color32::from_gray(185))).clicked() {
                                            st.scroll_to = Some(sub.clone());
                                        }
                                    });
                                }
                            }
                        }
                    });
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2(body_w, h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_min_size(vec2(body_w, h));
                    ui.set_max_width(body_w);
                    let n = st.sections.len();
                    let Some(sec) = st.sections.get(st.section.min(n.saturating_sub(1))).cloned() else { return };
                    egui::ScrollArea::vertical().id_salt(("manual_body", st.section)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.add_space(4.0);
                        ui.label(RichText::new(&sec.title).size(22.0).strong().color(ACCENT));
                        ui.add_space(6.0);
                        let q = st.query.clone();
                        show_blocks(ui, &sec, &q, &mut st.scroll_to);
                        ui.add_space(12.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            if st.section > 0 && ui.button(format!("◀ {}", st.sections[st.section - 1].title)).clicked() {
                                st.section -= 1;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if st.section + 1 < n && ui.button(format!("{} ▶", st.sections[st.section + 1].title)).clicked() {
                                    st.section += 1;
                                }
                            });
                        });
                    });
                });
                });
            });
        if !open {
            self.manual.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_has_every_chapter_and_is_searchable() {
        let s = parse(MANUAL_MD);
        let titles: Vec<&str> = s.iter().map(|s| s.title.as_str()).collect();
        for want in [
            "Getting Started",
            "Step 1 — Turning Pictures into a 3D Figure",
            "Step 2 — Sculpting & Scaling",
            "Step 3 — Separating the Body Parts",
            "Step 4 — Placing & Customizing Joints",
            "Step 5 — Relief Cuts, Posing & Exporting",
            "Quick Troubleshooting & Printing Tips",
        ] {
            assert!(titles.contains(&want), "missing {want}: {titles:?}");
        }
        // diagrams replace their GitHub sketches in the app; callouts and tables are recognised
        let all: Vec<&Block> = s.iter().flat_map(|s| s.blocks.iter()).collect();
        let diagrams: Vec<&str> = all.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.as_str()) } else { None }).collect();
        for d in ["steps", "joint-fit", "upright", "gizmo", "rom", "hollow", "pin"] {
            assert!(diagrams.contains(&d), "diagram {d}");
        }
        assert!(!all.iter().any(|b| matches!(b, Block::Code(c) if c.contains("+------+"))), "a diagram sketch leaked into the app");
        assert!(all.iter().any(|b| matches!(b, Block::Callout(Callout::Tip, _))));
        assert!(all.iter().any(|b| matches!(b, Block::Table(rows) if rows.len() >= 4)));
        // search: words from the brief are found in the right chapters
        let find = |q: &str| s.iter().filter(|x| x.matches(q) > 0).map(|x| x.title.clone()).collect::<Vec<_>>();
        assert!(find("drain hole").iter().any(|t| t.starts_with("Step 5")));
        assert!(find("0.1 mm").iter().any(|t| t.starts_with("Step 4")));
        assert!(find("1/5").iter().any(|t| t.starts_with("Step 4")));
        assert!(find("body parts tree").iter().any(|t| t.starts_with("Step 3")));
        assert!(find("1.5 mm brass").iter().any(|t| t.starts_with("Quick")));
        assert!(find("find blender").iter().any(|t| t == "Getting Started"));
        // inline markup is stripped for searching
        assert_eq!(plain("Click **💧 Resin** or `x` [here](http://a)"), "Click 💧 Resin or x here");
    }
}
