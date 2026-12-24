use super::*;

const SKY: Color = Color::hex(0x49cfff);

fn disc(c: Vec2, diameter: f32) -> Rect {
    Rect::from_center_size(c, Vec2::splat(diameter))
}

// Centerlines traced from Spotify's DJ artwork, in a 568-unit square. Each
// cubic ends where the next starts. Both paths meet the same circular arc.
const START: Vec2 = vec2(-112., -228.);
const END: Vec2 = vec2(202., 167.);
const ECHO: [[Vec2; 3]; 4] = [
    [vec2(-72., -249.), vec2(-35., -265.), vec2(0., -265.)],
    [vec2(97., -265.), vec2(118., -149.), vec2(194., -123.)],
    [vec2(241., -105.), vec2(259., -55.), vec2(259., -4.)],
    [vec2(259., 65.), vec2(233., 129.), END],
];

fn fold(inset: f32) -> [[Vec2; 3]; 4] {
    let d = vec2(-inset, inset);
    [
        [vec2(-5., -281.), vec2(37., -260.) + d, vec2(95., -165.) + d],
        [
            vec2(122., -121.) + d,
            vec2(141., -93.) + d,
            vec2(178., -75.) + d,
        ],
        [vec2(226., -51.) + d, vec2(244., -14.), vec2(244., 40.)],
        [vec2(244., 85.), vec2(225., 138.), END],
    ]
}

fn cubic(a: Vec2, [b, c, d]: [Vec2; 3], t: f32) -> Vec2 {
    let u = 1. - t;
    a * (u * u * u) + b * (3. * u * u * t) + c * (3. * u * t * t) + d * (t * t * t)
}

// Speech bends the loop like a liquid wave; at rest it settles into the
// official folded outline. The phase travels around the ring so the folds
// breathe together but the echo follows a beat later.
fn wave(p: Vec2, time: f32, level: f32, delay: f32) -> Vec2 {
    let phase = time * 1.9 - delay;
    let angle = p.y.atan2(p.x);
    let swell = (3. * angle - phase).sin() + 0.34 * (2. * angle + phase * 0.72 + delay).sin();
    p * (1. + (0.005 + 0.050 * level) * swell)
}

pub(super) fn logo(ui: &mut Ui, c: Vec2, size: f32, time: f32, level: f32) {
    let px = size * ui.ctx.pixels_per_point;
    let reduce = ui.ctx.theme.reduce_motion;
    let level = if reduce { 0. } else { level.clamp(0., 1.) };
    let time = if reduce { 0. } else { time };
    let pulse = if reduce {
        0.
    } else {
        0.012 * (time * 1.65).sin() + 0.016 * level
    };
    let warp = |p: Vec2, delay: f32| if reduce { p } else { wave(p, time, level, delay) };
    let scale = size * (1. + pulse) / 670.;
    // At button sizes, leave a little more blue between the two strokes.
    let small = 1. - smoothstep(24., 92., px);
    let width = (36. + 10. * small) * scale;
    let mut p = ui.painter();
    let body = disc(c, size);
    p.shadow(
        body,
        Corner::Capsule,
        size * 0.16,
        SKY.fade(0.16 + 3. * pulse),
    );
    p.fill(body, Corner::Capsule, Color::hex(0x0b59b4));

    let blue = Color::hex(0x1477c7);
    p.arc(
        c - vec2(8., 0.) * scale,
        284. * scale,
        32. * scale,
        -1.52,
        1.52,
        blue,
        blue,
    );
    let steps = px.sqrt().ceil().clamp(4., 32.) as usize;
    let arc = |angle: f32| {
        let point = vec2(-1., 6.) + vec2(angle.cos(), angle.sin()) * 259.;
        c + warp(point, 0.) * scale
    };
    let mut start = arc(0.67);
    for n in 1..=steps * 3 {
        let next = arc(0.67 + 3.60 * n as f32 / (steps * 3) as f32);
        p.line(start, next, width, MINT);
        start = next;
    }
    for (path, ink, stroke, delay) in [
        (ECHO, Color::hex(0x1abebb), 35. * scale, 0.55),
        (fold(18. * small), MINT, width, 0.),
    ] {
        let mut from = START;
        let mut last = c + warp(from, delay) * scale;
        for curve in path {
            for i in 1..=steps {
                let to = cubic(from, curve, i as f32 / steps as f32);
                let next = c + warp(to, delay) * scale;
                p.line(last, next, stroke, ink);
                last = next;
            }
            from = curve[2];
        }
    }
}

pub(super) fn orbit(ui: &mut Ui, c: Vec2, size: f32, time: f32) {
    let time = if ui.ctx.theme.reduce_motion { 0. } else { time };
    let spin = time * (TAU / 4.8);
    // View the spinning stack slightly off-axis so the openings change in depth.
    let (sin, cos) = (spin + 0.72).sin_cos();
    let (sin_pitch, cos_pitch) = 0.065_f32.sin_cos();
    let across = vec2(cos, sin * cos_pitch);
    let along = vec2(-sin, cos * cos_pitch);
    let depth = vec2(0., sin_pitch);
    let (sin_tilt, cos_tilt) = 0.75_f32.sin_cos();
    let minor = along * cos_tilt - depth * sin_tilt;
    let spacing = (along * sin_tilt + depth * cos_tilt) * (size * 0.245);
    let radius = size * 0.36;
    let rings = [
        (c - spacing, Color::hex(0x1497e4), SKY),
        (c, Color::hex(0x1abebb), Color::hex(0x3cf2e4)),
        (c + spacing, Color::hex(0x1ed760), Color::hex(0x26ffaf)),
    ];
    let px = size * ui.ctx.pixels_per_point;
    let steps = 6 * px.sqrt().ceil().clamp(5., 12.) as usize;
    let highlight = vec2(0.005, 0.01) * size;
    let mut p = ui.painter();
    for (center, far, near) in rings {
        // Finish each tube before drawing the next one over it.
        for (center, weight, shade) in [(center, 1., 0.33), (center - highlight, 0.76, 0.)] {
            let mut last = center + across * radius;
            for n in 1..=steps {
                let angle = n as f32 * TAU / steps as f32;
                let (y, x) = angle.sin_cos();
                let next = center + (across * x + minor * y) * radius;
                let light = 0.5 - 0.34 * y + 0.16 * (angle - spin).cos();
                let width = size * (0.10 - 0.009 * y);
                let ink = far.lerp(near, light).lerp(DEEP, shade);
                p.line(last, next, width * weight, ink);
                last = next;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "lab")]
    #[test]
    #[ignore = "needs LAB_OUT and a GPU"]
    fn mark_frames() {
        struct Phases;
        impl App for Phases {
            fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
                let area = ctx.screen;
                let id = Id::new("dj-marks");
                let layer = ctx.layer(id, Order::Popover);
                let mut ui = Ui::new(ctx, layer, id, area);
                ui.painter().fill(area, 0., Color::hex(0x171728));
                logo(&mut ui, vec2(96., 96.), 172., 0., 0.);
                ui.painter().fill(sub(area, 192., 48., 240., 96.), 0., BLUE);
                for (i, size) in [23., 28., 31., 32., 34.].into_iter().enumerate() {
                    let x = 216. + 48. * i as f32;
                    let time = i as f32 * 0.4;
                    logo(&mut ui, vec2(x, 24.), size, 0., 0.);
                    logo(&mut ui, vec2(x, 72.), size, time, 0.);
                    logo(&mut ui, vec2(x, 120.), size, time, 1.);
                    orbit(&mut ui, vec2(x, 168.), 24., time);
                }

                let panel = sub(area, 0., 192., 432., 216.);
                ui.painter().gradient(
                    panel,
                    0.,
                    BLUE.fade(0.66),
                    Color::hex(0x1e4f9b).fade(0.86),
                    vec2(0.24, 1.),
                );
                let now = ui.ctx.time;
                for (i, time) in [0., 0.6, 1.7, 3.3, 5.2].into_iter().enumerate() {
                    let y = panel.top() + 28. + i as f32 * 40.;
                    for (j, size) in [20., 23., 24., 31., 34.].into_iter().enumerate() {
                        orbit(&mut ui, vec2(252. + j as f32 * 40., y), size, time);
                    }
                }
                for i in 0..3 {
                    ui.ctx.theme.reduce_motion = i == 1;
                    let row = sub(panel, 10., 4. + i as f32 * 84., 220., 84.);
                    ui.in_rect(i, row, |ui| {
                        let mut thought = Thought::new(now - 3.3, Action::Request);
                        if i == 2 {
                            thought.finish(now - 0.5);
                        }
                        thought.draw(ui, row, 1.);
                    });
                }
            }
        }
        let out = PathBuf::from(std::env::var_os("LAB_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        for scale in [1, 2, 4] {
            let (w, h) = (432 * scale, 408 * scale);
            let mut host = rust_glass::headless::Headless::new(w, h, scale as f32).unwrap();
            host.step(&mut Phases, 1. / 60., &[]);
            let frame = image::RgbaImage::from_raw(w, h, host.pixels()).unwrap();
            frame
                .save(out.join(format!("dj-marks-{scale}x.png")))
                .unwrap();
            for x in [96, 216, 264, 312, 360, 408] {
                let y = if x == 96 { 96 } else { 24 };
                assert_eq!(frame.get_pixel(x * scale, y * scale).0, [11, 89, 180, 255]);
            }
            if scale == 4 {
                // The opening through all three rings stays clear as they turn.
                for x in [216, 264, 312, 360, 408] {
                    assert!(frame.get_pixel(x * scale, 168 * scale)[1] < 32);
                }
                // At 0.8 s the horizontal diameter cuts each hoop twice.
                let stroke = |x| frame.get_pixel(x, 168 * scale)[1] > 80;
                let crossings = (300 * scale..324 * scale)
                    .filter(|&x| stroke(x) && !stroke(x - 1))
                    .count();
                assert_eq!(crossings, 6);
            }
        }
    }

    #[test]
    fn speech_waves_bend_the_loop_within_the_disc() {
        for step in 0..240 {
            let time = step as f32 / 24.;
            for level in [0., 0.5, 1.] {
                for n in 0..72 {
                    let angle = n as f32 * TAU / 72.;
                    let point = vec2(angle.cos(), angle.sin()) * 281.;
                    for delay in [0., 0.55] {
                        let moved = wave(point, time, level, delay);
                        assert!(moved.length() <= 306., "{time} {level} {delay} {moved:?}");
                    }
                }
            }
        }
        let point = vec2(0., -281.);
        let rest = wave(point, 1.2, 0., 0.);
        let loud = wave(point, 1.2, 1., 0.);
        assert!((loud - rest).length() > 8.);
        assert_ne!(wave(point, 1.2, 1., 0.), wave(point, 1.8, 1., 0.));
    }

    #[test]
    fn fold_splits_at_the_upper_right_and_rejoins_the_loop() {
        let diagonal = |path: [[Vec2; 3]; 4]| {
            let mut start = START;
            let mut radius = None;
            for curve in path {
                for i in 1..=100 {
                    let point = cubic(start, curve, i as f32 / 100.);
                    assert!((140.0..=270.0).contains(&point.length()));
                    if point.x + point.y >= 0. && radius.is_none() {
                        radius = Some(point.length());
                    }
                }
                start = cubic(start, curve, 1.);
            }
            assert_eq!(start, END);
            radius.unwrap()
        };
        let echo = diagonal(ECHO);
        assert!((209.0..=216.0).contains(&echo));
        assert!((170.0..=176.0).contains(&diagonal(fold(0.))));
        assert!(echo - diagonal(fold(18.)) > 60.);
    }
}
