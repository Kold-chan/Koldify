//! Runtime controls for the values that are easier to feel than to guess.
//!
//! Ctrl+Shift+T opens the window. "Copy values" puts every changed value on the clipboard as
//! JSON: hand that to whoever writes the final numbers into [`Look`], or start with it again
//! through `RUSTIFY_TUNE='{"blur":20.0}'`.
use super::*;

/// State of the tuner.
pub struct Lab {
    open: bool,
    /// Speed of every spring. 2 is twice as fast.
    speed: f32,
}
impl Default for Lab {
    fn default() -> Self {
        Self { open: false, speed: 1. }
    }
}
/// Label, JSON key, field, range, step.
type Slot = (&'static str, &'static str, fn(&mut Look) -> &mut f32, std::ops::RangeInclusive<f32>, f32);
const SLIDERS: [Slot; 8] = [
    ("Glass blur", "blur", |t| &mut t.blur, 0.0..=48.0, 1.),
    ("Glass tint", "tint", |t| &mut t.tint, 0.0..=1.0, 0.01),
    ("Backdrop light", "light", |t| &mut t.light, 30.0..=160.0, 1.),
    ("Corner radius", "radius", |t| &mut t.radius, 8.0..=40.0, 1.),
    ("Margins", "gap", |t| &mut t.gap, 4.0..=28.0, 1.),
    ("Panel width", "side", |t| &mut t.side, 240.0..=420.0, 2.),
    ("Row height", "row", |t| &mut t.row, 38.0..=64.0, 1.),
    ("Cover size", "card", |t| &mut t.card, 120.0..=260.0, 2.),
];
/// Only what differs from the defaults, so the text says what was decided.
fn changes(mut look: Look, speed: f32) -> String {
    let mut usual = Look::default();
    let mut out: Vec<String> = Vec::new();
    if (speed - 1.).abs() > 1e-4 {
        out.push(format!("\"speed\":{speed:.2}"))
    }
    for (_, key, field, ..) in SLIDERS {
        let value = *field(&mut look);
        if (value - *field(&mut usual)).abs() > 1e-4 {
            out.push(format!("\"{key}\":{value:.2}"))
        }
    }
    format!("{{{}}}", out.join(","))
}
/// The values of `RUSTIFY_TUNE`, for a build that starts with a decision already made.
pub fn look() -> Look {
    std::env::var("RUSTIFY_TUNE").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn slider(ui: &mut Ui, label: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, step: f32) {
    let a = row(ui, 30.);
    text(ui, sub(a, 2., 0., 104., 30.), label, 12.5, Weight::Medium, WHITE);
    right(ui, sub(a, a.width() - 40., 0., 38., 30.), &format!("{}", (*value * 100.).round() / 100.), 12.5, Weight::Medium, MUTED);
    let r = ui.in_rect(label, sub(a, 108., 1., a.width() - 152., 28.), |ui| {
        ui.add(Slider::new(value, range).step(step).scale(0.55).width(ui.available_width()))
    });
    ui.ctx.access_label(r.id, label)
}
impl Desk {
    /// Runs before anything else in a frame: the shortcut of the tuner, and its speed.
    pub fn lab_keys(&mut self, ctx: &mut Context) {
        let mut flip = false;
        let shift = ctx.input.modifiers.shift;
        ctx.input.keys.retain(|(key, m)| {
            let ours = m.command && shift && *key == Key::Char('t');
            flip |= ours;
            !ours
        });
        self.lab.open ^= flip;
        ctx.dt *= self.lab.speed
    }
    pub fn tuner(&mut self, ctx: &mut Context) {
        let (lab, look) = (&mut self.lab, &mut self.look);
        rust_glass::prelude::Window::new("Tuner").pos(vec2(ctx.screen.right() - 318., 60.)).width(300.).open(&mut lab.open).show(ctx, |ui| {
            ui.spacing = 4.;
            slider(ui, "Motion speed", &mut lab.speed, 0.25..=2.0, 0.05);
            for (label, _, field, range, step) in SLIDERS {
                slider(ui, label, field(look), range, step)
            }
            ui.space(4.);
            let a = row(ui, 34.);
            let half = (a.width() - 8.) * 0.5;
            if pill(ui, "copy", sub(a, 0., 0., half, 34.), "Copy values", None, true) {
                let text = changes(*look, lab.speed);
                ui.ctx.copy_text(text.clone());
                ui.ctx.toast(Some(Icon::Copy), text)
            }
            if pill(ui, "reset", sub(a, half + 8., 0., half, 34.), "Reset", None, false) {
                *look = Look::default();
                lab.speed = 1.
            }
        })
    }
}

#[test]
fn copied_values_name_what_changed_and_load_again() {
    let look = Look { blur: 20., row: 44., ..Default::default() };
    let text = changes(look, 1.5);
    assert_eq!(text, r#"{"speed":1.50,"blur":20.00,"row":44.00}"#);
    assert_eq!(serde_json::from_str::<Look>(&text).unwrap(), look);
    assert_eq!(changes(Look::default(), 1.), "{}");
}
