use super::*;
use rust_glass::accessibility::Role;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Request,
    Pick,
    Queued,
}

pub(super) struct Thought {
    action: Action,
    start: f64,
    end: Option<f64>,
    open: bool,
    pub(super) failed: bool,
}

fn duration(seconds: f64) -> String {
    let ds = ((seconds * 10.).round() as u64).max(1);
    let (minutes, whole, tenths) = (ds / 600, ds / 10 % 60, ds % 10);
    let decimal = if i18n::current() == i18n::Language::English {
        '.'
    } else {
        ','
    };
    let seconds = format!("{whole}{decimal}{tenths}");
    if minutes > 0 {
        i18n::tf("{m}m {s}s", &[("m", &minutes.to_string()), ("s", &seconds)])
    } else {
        i18n::tf("{s}s", &[("s", &seconds)])
    }
}

impl Thought {
    pub(super) fn new(start: f64, action: Action) -> Self {
        Self {
            action,
            start,
            end: None,
            open: true,
            failed: false,
        }
    }

    pub(super) fn finish(&mut self, now: f64) {
        self.end = Some(now);
        self.open = false;
    }

    // A trace belongs to just one request. Narration and errors live in the
    // reply slot, never in the step list.
    fn steps(&self) -> impl DoubleEndedIterator<Item = &'static str> {
        let sent = (self.action == Action::Request).then(|| tr("Request sent"));
        let music = (!self.failed).then(|| match (self.action, self.end.is_some()) {
            (Action::Queued, false) => tr("Starting your set"),
            (Action::Queued, true) => tr("Set started"),
            (_, false) => tr("DJ is choosing music"),
            (_, true) => tr("Music selected"),
        });
        [sent, music].into_iter().flatten()
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, area: Rect, enter: f32) -> Rect {
        let working = self.end.is_none();
        let min_height = if working { 26. } else { 54. };
        if area.height() < min_height {
            return area;
        }
        let now = ui.ctx.time;
        let reduce = ui.ctx.theme.reduce_motion;
        let elapsed = self.end.unwrap_or(now) - self.start;
        let time = if reduce { 0. } else { elapsed as f32 };
        if working {
            ui.ctx
                .request_repaint_after(Duration::from_millis(if reduce { 100 } else { 16 }));
        }
        let settle = self.end.map_or(0., |end| {
            if reduce {
                1.
            } else {
                smoothstep(0., 0.35, (now - end) as f32)
            }
        });
        let available = area.height() - 32. - if working { 0. } else { 24. };
        let count = self.steps().count().min((available / 21.) as usize);
        let fold = if reduce {
            self.open as u8 as f32
        } else {
            ui.ctx
                .animate_bool(ui.make_id("fold"), self.open, Tuning::new(0.28, 1.))
                .clamp(0., 1.)
        };
        let spacing = (available / count.max(1) as f32).clamp(21., 26.);
        let trace_h = count as f32 * spacing;
        let pad = ((area.height() - trace_h - 32.) * 0.4).max(0.) * (1. - settle);
        let head = sub(area, 2., pad + 4. * (1. - enter), area.width() - 4., 32.);
        let base = ui.opacity;
        ui.opacity *= enter;
        self.header(ui, head, elapsed, time, settle, fold, count > 0);
        if fold > 0.5 {
            for (i, label) in self.steps().rev().take(count).enumerate() {
                let index = count - i - 1;
                let active = working && i == 0;
                let show = smoothstep(0.5 + index as f32 * 0.18, 1., fold);
                ui.opacity = base * enter * show;
                let row = sub(
                    head,
                    0.,
                    32. + spacing * index as f32 - 4. * (1. - show),
                    head.width(),
                    spacing,
                );
                step(ui, row, label, active, index > 0, time);
            }
        }
        ui.opacity = base;
        let mut reply = area;
        reply.min.y = (head.bottom() + trace_h * smoothstep(0., 0.66, fold)).min(area.bottom());
        reply
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        a: Rect,
        elapsed: f64,
        time: f32,
        settle: f32,
        fold: f32,
        trace: bool,
    ) {
        let done = settle >= 0.5;
        let active = tr("Thinking…");
        let finished = tr("Thought for");
        let label = if done { finished } else { active };
        let clock = duration(elapsed);
        let compact = a.width() < 215.;
        let timer = ui.layout_text(
            &clock,
            &TextStyle::new(if compact { 12. } else { 13. }).mono(),
        );
        let badge_w = timer.size.x.ceil() + 12.;
        let max_label = a.width() - badge_w - 40. - if trace { 22. } else { 0. };
        let (large, small) = if compact { (15., 14.) } else { (17., 15.) };
        let size = if done { small } else { large };
        let from = ui.ctx.measure(active, large, Weight::Semibold).x;
        let to = ui.ctx.measure(finished, small, Weight::Semibold).x;
        let width = lerp(from, to, smoothstep(0.3, 0.7, settle))
            .ceil()
            .min(max_label);
        let title = sub(a, 32., 0., max_label, a.height());
        let badge = rect(title.left() + width + 8., a.center().y - 10., badge_w, 20.);
        let mut hover = 0.;
        if trace {
            let id = ui.make_id("trace");
            let target = rect(
                a.left(),
                a.top(),
                badge.right() + 22. - a.left(),
                a.height(),
            );
            let r = ui.interact(id, target, Sense::Click);
            ui.ctx.focusable(id);
            if r.clicked() {
                self.open = !self.open;
            }
            if r.hovered {
                ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                hover = 1.;
            }
            ui.focus_ring(id, target, 8.);
            if let Some(node) = ui.access(id, Role::Button, target) {
                node.label(label).value(&clock).expanded(self.open);
            }
            let v = 2. * (1. - 2. * fold);
            let c = vec2(badge.right() + 13., badge.center().y);
            for dx in [-4., 4.] {
                ui.painter().line(
                    c + vec2(dx, -v),
                    c + vec2(0., v),
                    1.6,
                    ICE.fade(0.72 + 0.28 * hover),
                );
            }
        } else if let Some(node) = ui.access(ui.make_id("status"), Role::Label, a) {
            node.label(label).value(&clock);
        }
        let base = ui.opacity;
        let breath = 0.94 + 0.06 * (time * 3.8).cos();
        ui.opacity *= lerp(breath, 0.74, settle);
        mark::orbit(
            ui,
            vec2(a.left() + 12., a.center().y),
            lerp(24., 20., settle),
            time,
        );
        ui.opacity = base * (2. * settle - 1.).abs();
        let color = WHITE
            .lerp(ICE, settle)
            .fade((lerp(breath, 0.88, settle) + hover * 0.08).min(1.));
        text(ui, title, label, size, Weight::Semibold, color);
        ui.opacity = base;
        ui.painter()
            .fill(badge, 6., Color::white(0.10 - settle * 0.04));
        ui.painter().text_centered(badge, &timer, ICE, 1.);
    }
}

pub(super) fn refill(ui: &mut Ui, row: Rect) {
    let time = if ui.ctx.theme.reduce_motion {
        0.
    } else {
        ui.ctx.time as f32
    };
    step(
        ui,
        row,
        tr("Loading more music from DJ…"),
        true,
        false,
        time,
    );
}

fn step(ui: &mut Ui, row: Rect, label: &str, active: bool, connected: bool, time: f32) {
    let c = vec2(row.left() + 12., row.center().y);
    let mut p = ui.painter();
    if connected {
        p.line(
            c - vec2(0., row.height() - 8.),
            c - vec2(0., 8.),
            1.,
            ICE.fade(0.32),
        );
    }
    if active {
        let pulse = 0.5 + 0.5 * (time * 3.9).cos();
        p.fill(
            Rect::from_center_size(c, Vec2::splat(11. + 2. * pulse)),
            Corner::Capsule,
            ICE.fade(0.14),
        );
        p.fill(
            Rect::from_center_size(c, Vec2::splat(5.5)),
            Corner::Capsule,
            WHITE.fade(0.7 + 0.3 * pulse),
        );
    } else {
        let ink = Color::hex(0x87ffdc);
        let bend = c + vec2(-1., 3.);
        p.line(c + vec2(-4.5, -0.5), bend, 1.7, ink);
        p.line(bend, c + vec2(5., -3.), 1.7, ink);
    }
    let ink = if active { WHITE } else { ICE.fade(0.85) };
    text(
        ui,
        sub(row, 32., 0., row.width() - 32., row.height()),
        label,
        14.,
        Weight::Medium,
        ink,
    );
    if let Some(n) = ui.access(ui.make_id(("step", label)), Role::Label, row) {
        n.label(label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_has_a_nonzero_first_tick_and_rolls_over() {
        assert_eq!(duration(0.), "0.1s");
        assert_eq!(duration(1.27), "1.3s");
        assert_eq!(duration(60.), "1m 0.0s");
        assert_eq!(duration(62.4), "1m 2.4s");
    }

    #[test]
    fn only_a_real_submission_adds_a_sent_step() {
        let mut t = Thought::new(1., Action::Request);
        assert_eq!(
            t.steps().collect::<Vec<_>>(),
            ["Request sent", "DJ is choosing music"]
        );
        t.finish(2.2);
        assert!(!t.open);
        assert_eq!(
            t.steps().collect::<Vec<_>>(),
            ["Request sent", "Music selected"]
        );
        let mut pick = Thought::new(1., Action::Pick);
        assert_eq!(pick.steps().count(), 1);
        pick.failed = true;
        pick.finish(2.);
        assert_eq!(pick.steps().count(), 0);
    }
}
