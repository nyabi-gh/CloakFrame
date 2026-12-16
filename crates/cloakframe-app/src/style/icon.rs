use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

fn at(rect: Rect, x: f32, y: f32) -> Pos2 {
    rect.min + vec2(x * rect.width(), y * rect.height())
}

fn arrow(painter: &Painter, rect: Rect, color: Color32, mirror: bool) {
    let x = |x: f32| if mirror { 1.0 - x } else { x };
    let stroke = Stroke::new(1.5, color);
    let arc: Vec<Pos2> = (0..=12)
        .map(|i| {
            let t = std::f32::consts::PI * (i as f32 / 12.0);
            at(rect, x(0.55 + 0.3 * t.sin()), 0.55 - 0.25 * t.cos())
        })
        .collect();
    painter.add(Shape::line(arc, stroke));
    painter.line_segment([at(rect, x(0.55), 0.3), at(rect, x(0.2), 0.3)], stroke);
    painter.add(Shape::line(
        vec![
            at(rect, x(0.35), 0.15),
            at(rect, x(0.2), 0.3),
            at(rect, x(0.35), 0.45),
        ],
        stroke,
    ));
}

pub fn undo(painter: &Painter, rect: Rect, color: Color32) {
    arrow(painter, rect, color, false);
}

pub fn redo(painter: &Painter, rect: Rect, color: Color32) {
    arrow(painter, rect, color, true);
}

pub fn help(painter: &Painter, rect: Rect, color: Color32) {
    painter.circle_stroke(rect.center(), rect.width() * 0.48, Stroke::new(1.4, color));
    painter.text(
        rect.center(),
        eframe::egui::Align2::CENTER_CENTER,
        "?",
        super::medium(11.),
        color,
    );
}

fn chevron(painter: &Painter, rect: Rect, color: Color32, mirror: bool) {
    let x = |x: f32| if mirror { 1.0 - x } else { x };
    painter.add(Shape::line(
        vec![
            at(rect, x(0.62), 0.25),
            at(rect, x(0.38), 0.5),
            at(rect, x(0.62), 0.75),
        ],
        Stroke::new(1.5, color),
    ));
}

pub fn previous(painter: &Painter, rect: Rect, color: Color32) {
    chevron(painter, rect, color, false);
}

pub fn next(painter: &Painter, rect: Rect, color: Color32) {
    chevron(painter, rect, color, true);
}

pub fn chevron_down(painter: &Painter, rect: Rect, color: Color32) {
    painter.add(Shape::line(
        vec![
            at(rect, 0.25, 0.38),
            at(rect, 0.5, 0.64),
            at(rect, 0.75, 0.38),
        ],
        Stroke::new(1.5, color),
    ));
}

pub fn folder(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    painter.add(Shape::closed_line(
        vec![
            at(rect, 0.12, 0.24),
            at(rect, 0.42, 0.24),
            at(rect, 0.52, 0.34),
            at(rect, 0.88, 0.34),
            at(rect, 0.88, 0.78),
            at(rect, 0.12, 0.78),
        ],
        stroke,
    ));
}

/// Two overlapping picture frames for the empty drop area.
pub fn drop_media(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let frame = Rect::from_min_max(at(rect, 0.14, 0.2), at(rect, 0.86, 0.8));
    painter.rect_stroke(frame, 4.0, stroke, eframe::egui::StrokeKind::Middle);
    painter.circle_stroke(at(rect, 0.34, 0.4), rect.width() * 0.065, stroke);
    painter.add(Shape::line(
        vec![
            at(rect, 0.2, 0.74),
            at(rect, 0.44, 0.5),
            at(rect, 0.6, 0.64),
            at(rect, 0.7, 0.54),
            at(rect, 0.82, 0.74),
        ],
        stroke,
    ));
}

pub fn play(painter: &Painter, rect: Rect, color: Color32) {
    painter.add(Shape::convex_polygon(
        vec![at(rect, 0.3, 0.2), at(rect, 0.8, 0.5), at(rect, 0.3, 0.8)],
        color,
        Stroke::NONE,
    ));
}

pub fn stop(painter: &Painter, rect: Rect, color: Color32) {
    painter.rect_filled(
        Rect::from_min_max(at(rect, 0.25, 0.25), at(rect, 0.75, 0.75)),
        1.0,
        color,
    );
}

pub fn close(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([at(rect, 0.25, 0.25), at(rect, 0.75, 0.75)], stroke);
    painter.line_segment([at(rect, 0.75, 0.25), at(rect, 0.25, 0.75)], stroke);
}

/// A gear.
pub fn settings(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let center = rect.center();
    let radius = rect.width() / 2.0;
    painter.circle_stroke(center, radius * 0.28, stroke);
    painter.circle_stroke(center, radius * 0.62, stroke);
    for i in 0..8 {
        let angle = std::f32::consts::TAU * i as f32 / 8.0;
        let out = vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [center + out * radius * 0.62, center + out * radius],
            stroke,
        );
    }
}

/// A bin.
pub fn discard(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([at(rect, 0.2, 0.28), at(rect, 0.8, 0.28)], stroke);
    painter.add(Shape::line(
        vec![
            at(rect, 0.4, 0.28),
            at(rect, 0.4, 0.16),
            at(rect, 0.6, 0.16),
            at(rect, 0.6, 0.28),
        ],
        stroke,
    ));
    painter.add(Shape::closed_line(
        vec![
            at(rect, 0.28, 0.28),
            at(rect, 0.32, 0.85),
            at(rect, 0.68, 0.85),
            at(rect, 0.72, 0.28),
        ],
        stroke,
    ));
}

fn path(p: &Painter, r: Rect, c: Color32, points: &[(f32, f32)]) {
    let line = points
        .iter()
        .map(|&(x, y)| at(r, x / 24.0, y / 24.0))
        .collect();
    p.add(Shape::line(
        line,
        Stroke::new((r.width() / 12.0).max(1.4), c),
    ));
}

fn outline(p: &Painter, r: Rect, c: Color32, radius: f32) {
    p.rect_stroke(
        r,
        radius,
        Stroke::new(1.6, c),
        eframe::egui::StrokeKind::Middle,
    );
}

pub fn plus(p: &Painter, r: Rect, c: Color32) {
    path(p, r, c, &[(3., 12.), (21., 12.)]);
    path(p, r, c, &[(12., 3.), (12., 21.)]);
}

pub fn minus(p: &Painter, r: Rect, c: Color32) {
    path(p, r, c, &[(3., 12.), (21., 12.)]);
}

pub fn check(p: &Painter, r: Rect, c: Color32) {
    path(p, r, c, &[(3., 12.), (9., 18.), (21., 5.)]);
}

pub fn forward(p: &Painter, r: Rect, c: Color32) {
    path(p, r, c, &[(2., 12.), (21., 12.)]);
    path(p, r, c, &[(13., 4.), (21., 12.), (13., 20.)]);
}

pub fn grid(p: &Painter, r: Rect, c: Color32) {
    for x in [0.1, 0.57] {
        for y in [0.1, 0.57] {
            outline(p, Rect::from_min_size(at(r, x, y), r.size() * 0.33), c, 1.4);
        }
    }
}

pub fn list(p: &Painter, r: Rect, c: Color32) {
    for y in [5., 12., 19.] {
        p.circle_filled(at(r, 0.13, y / 24.), r.width() * 0.07, c);
        path(p, r, c, &[(8., y), (22., y)]);
    }
}

pub fn history(p: &Painter, r: Rect, c: Color32) {
    p.circle_stroke(r.center(), r.width() * 0.42, Stroke::new(1.6, c));
    path(p, r, c, &[(12., 5.), (12., 12.), (17., 15.)]);
}

pub fn shield(p: &Painter, r: Rect, c: Color32) {
    path(
        p,
        r,
        c,
        &[
            (12., 2.),
            (21., 5.),
            (21., 10.),
            (20., 15.),
            (17., 19.),
            (12., 22.),
            (7., 19.),
            (4., 15.),
            (3., 10.),
            (3., 5.),
            (12., 2.),
        ],
    );
    check(p, r.shrink(r.width() * 0.24), c);
}

pub fn layers(p: &Painter, r: Rect, c: Color32) {
    path(
        p,
        r,
        c,
        &[(1., 8.), (12., 2.), (23., 8.), (12., 14.), (1., 8.)],
    );
    for y in [12., 16.] {
        path(p, r, c, &[(1., y), (12., y + 6.), (23., y)]);
    }
}

pub fn face(p: &Painter, r: Rect, c: Color32) {
    for (x, y, dx, dy) in [
        (2., 2., 5., 5.),
        (22., 2., -5., 5.),
        (2., 22., 5., -5.),
        (22., 22., -5., -5.),
    ] {
        path(p, r, c, &[(x + dx, y), (x, y), (x, y + dy)]);
    }
    for x in [8., 16.] {
        path(p, r, c, &[(x, 7.), (x, 10.)]);
    }
    path(
        p,
        r,
        c,
        &[(7., 14.), (9., 16.), (12., 17.), (15., 16.), (17., 14.)],
    );
}

pub fn plate(p: &Painter, r: Rect, c: Color32) {
    outline(
        p,
        Rect::from_min_max(at(r, 0.04, 0.19), at(r, 0.96, 0.81)),
        c,
        2.,
    );
    for x in [6., 10., 14., 18.] {
        path(p, r, c, &[(x, 9.), (x, 15.)]);
    }
}

pub fn fill(p: &Painter, r: Rect, c: Color32) {
    p.rect_filled(r.shrink(2.0), 3, c);
}

pub fn mosaic(p: &Painter, r: Rect, c: Color32) {
    let step = (r.width() - 2.) / 3.;
    for (i, opacity) in [1.0, 0.35, 0.8, 0.5, 0.95, 0.35, 0.85, 0.55, 0.8]
        .into_iter()
        .enumerate()
    {
        let pos = r.min + vec2((i % 3) as f32 * step + 1.5, (i / 3) as f32 * step + 1.5);
        p.rect_filled(
            Rect::from_min_size(pos, vec2(step - 1., step - 1.)),
            1,
            c.gamma_multiply(opacity),
        );
    }
}

pub fn blur(p: &Painter, r: Rect, c: Color32) {
    for i in (1..=10).rev() {
        p.circle_filled(
            r.center(),
            r.width() * i as f32 / 20.,
            c.gamma_multiply((11 - i) as f32 * 0.06),
        );
    }
}

pub fn video(p: &Painter, r: Rect, c: Color32) {
    outline(
        p,
        Rect::from_min_max(at(r, 0.06, 0.16), at(r, 0.94, 0.84)),
        c,
        3.,
    );
    play(p, r.shrink(2.), c);
}

pub fn adjustments(p: &Painter, r: Rect, c: Color32) {
    for (x, y) in [(8., 5.), (16., 12.), (10., 19.)] {
        path(p, r, c, &[(1., y), (x - 2.5, y)]);
        path(p, r, c, &[(x + 2.5, y), (23., y)]);
        p.circle_stroke(
            at(r, x / 24., y / 24.),
            r.width() * 0.103,
            Stroke::new(1.5, c),
        );
    }
}

pub fn download(p: &Painter, r: Rect, c: Color32) {
    path(p, r, c, &[(12., 1.), (12., 16.)]);
    path(p, r, c, &[(6., 10.), (12., 16.), (18., 10.)]);
    path(p, r, c, &[(2., 15.), (2., 21.), (22., 21.), (22., 15.)]);
}

pub fn eye(p: &Painter, r: Rect, c: Color32) {
    path(
        p,
        r,
        c,
        &[
            (1., 12.),
            (4., 8.),
            (8., 5.),
            (12., 4.),
            (16., 5.),
            (20., 8.),
            (23., 12.),
            (20., 16.),
            (16., 19.),
            (12., 20.),
            (8., 19.),
            (4., 16.),
            (1., 12.),
        ],
    );
    p.circle_stroke(r.center(), r.width() * 0.15, Stroke::new(1.6, c));
}

pub fn add_media(p: &Painter, r: Rect, c: Color32, surface: Color32, accent: Color32) {
    let frame = Rect::from_min_max(at(r, 0.05, 0.15), at(r, 0.85, 0.82));
    p.rect_filled(frame, 9, c.gamma_multiply(0.07));
    p.rect_stroke(
        frame,
        9,
        Stroke::new(2.5, c),
        eframe::egui::StrokeKind::Middle,
    );
    p.circle_filled(at(r, 0.28, 0.37), r.width() * 0.073, c);
    p.add(Shape::line(
        vec![
            at(r, 0.06, 0.71),
            at(r, 0.32, 0.52),
            at(r, 0.43, 0.61),
            at(r, 0.64, 0.4),
            at(r, 0.85, 0.61),
        ],
        Stroke::new(2.5, c),
    ));
    let center = at(r, 0.76, 0.74);
    let radius = r.width() * 0.215;
    p.circle(center, radius, accent, Stroke::new(3.5, surface));
    for axis in [vec2(1., 0.), vec2(0., 1.)] {
        let half = axis * radius * 0.51;
        p.line_segment(
            [center - half, center + half],
            Stroke::new(2.5, Color32::from_rgb(25, 27, 39)),
        );
    }
}
