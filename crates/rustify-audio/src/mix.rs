//! How one song goes over into the next: the curves, the filters, and where a song is while its
//! speed changes.
use crate::eq::{Biquad, State};
use serde::{Deserialize, Serialize};

const MIN_BLEND_MS: u64 = 250;
const GLIDE_SECS: u64 = 8;
const LOWS_HZ: f32 = 200.;
const HIGHS_HZ: f32 = 2500.;
const FLAT_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// How a song goes over into the next. `leave_ms` and `enter_ms` are positions in the songs,
/// `length_ms` is time that passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    pub leave_ms: u64,
    pub enter_ms: u64,
    pub length_ms: u64,
    /// How fast the incoming song plays while both sound. It glides back to 1 after that.
    pub speed: f32,
    pub volume: VolumeBlend,
    pub eq: EqBlend,
    pub filter: FilterBlend,
}

impl Blend {
    /// Makes it fit two songs of these lengths. `None` when there is not enough left to blend.
    pub(crate) fn fit(mut self, song_ms: u64, next_ms: u64) -> Option<Self> {
        self.length_ms = self.length_ms.min(song_ms.saturating_sub(self.leave_ms)).min(next_ms);
        if !(0.9..=1.1).contains(&self.speed) {
            self.speed = 1.;
        }
        let heard = (self.length_ms as f64 * self.speed as f64).ceil() as u64;
        self.enter_ms = self.enter_ms.min(next_ms.saturating_sub(heard));
        (self.length_ms >= MIN_BLEND_MS).then_some(self)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VolumeBlend {
    /// Equal power.
    #[default]
    Smooth,
    Linear,
    /// Both stay loud in the middle third.
    Overlap,
    /// A hard change in the middle.
    Cut,
}

impl VolumeBlend {
    pub const ALL: [Self; 4] = [Self::Smooth, Self::Linear, Self::Overlap, Self::Cut];

    /// Gain of the outgoing and the incoming song. A cut takes `cut` on each side of the middle.
    fn gains(self, progress: f32, cut: f32) -> (f32, f32) {
        match self {
            Self::Smooth => {
                let (enters, leaves) = (progress * std::f32::consts::FRAC_PI_2).sin_cos();
                (leaves, enters)
            }
            Self::Linear => (1. - progress, progress),
            Self::Overlap => ((3. * (1. - progress)).min(1.), (3. * progress).min(1.)),
            Self::Cut => {
                let enters = ramp(progress, 0.5 - cut, 0.5 + cut);
                (1. - enters, enters)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqBlend {
    #[default]
    None,
    /// The lows change over in the middle, so two bass lines never play at once.
    BassSwap,
    /// The highs of the incoming song come first, then its mids, then its lows.
    Rise,
}

impl EqBlend {
    pub const ALL: [Self; 3] = [Self::None, Self::BassSwap, Self::Rise];
}

/// A sweep on the outgoing song that closes towards the end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterBlend {
    #[default]
    None,
    LowPass,
    HighPass,
}

impl FilterBlend {
    pub const ALL: [Self; 3] = [Self::None, Self::LowPass, Self::HighPass];

    fn at(self, progress: f32, rate: f32) -> Biquad {
        match self {
            Self::None => Biquad::default(),
            Self::LowPass => Biquad::lowpass(rate, 18_000. * (200f32 / 18_000.).powf(progress), FLAT_Q),
            Self::HighPass => Biquad::highpass(rate, 20. * (8_000f32 / 20.).powf(progress), FLAT_Q),
        }
    }
}

/// From 0 to 1 while `x` goes from `from` to `to`.
fn ramp(x: f32, from: f32, to: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0., 1.)
}

/// Mixes two songs frame by frame. The callback owns it, so a blend needs no new memory.
pub(crate) struct Blender {
    rate: f32,
    /// The frame of each song to mix next.
    pub(crate) from: Vec<f32>,
    pub(crate) to: Vec<f32>,
    no_lows: Biquad,
    highs: Biquad,
    sweep: Biquad,
    states: Vec<[State; 4]>,
    decay: f32,
}

impl Blender {
    pub(crate) fn new(rate: u32, channels: usize) -> Self {
        let rate = rate.max(1) as f32;
        Self {
            rate,
            from: vec![0.; channels],
            to: vec![0.; channels],
            no_lows: Biquad::highpass(rate, LOWS_HZ, FLAT_Q),
            highs: Biquad::highpass(rate, HIGHS_HZ, FLAT_Q),
            sweep: Biquad::default(),
            states: vec![[State::default(); 4]; channels],
            decay: (-1. / (0.004 * rate)).exp(),
        }
    }

    pub(crate) fn begin(&mut self) {
        self.from.fill(0.);
        self.to.fill(0.);
        self.states.fill([State::default(); 4]);
    }

    /// The song ended before the blend did, and a jump to silence would click.
    pub(crate) fn die_away(&mut self, leaves: bool) {
        let frame = if leaves { &mut self.from } else { &mut self.to };
        frame.iter_mut().for_each(|x| *x *= self.decay)
    }

    /// Mixes frame `at` of a blend that takes `length`.
    pub(crate) fn mix(&mut self, blend: &Blend, at: u64, length: u64, out: &mut [f32]) {
        let progress = at as f32 / length as f32;
        let (leaves, enters) = blend.volume.gains(progress, 0.0025 * self.rate / length as f32);
        if at % 32 == 0 {
            self.sweep = blend.filter.at(progress, self.rate);
        }
        // Every filter is faded in or out against the plain song, as switching it would click.
        let sweep = ramp(progress, 0., 0.1) as f64;
        let swap = ramp(progress, 0.5, 0.6) as f64;
        let mids = ramp(progress, 0.33, 0.43) as f64;
        let lows = ramp(progress, 0.66, 0.76) as f64;
        for (c, out) in out.iter_mut().enumerate() {
            let (mut from, mut to) = (self.from[c] as f64, self.to[c] as f64);
            let [swept, from_lows, to_lows, to_highs] = &mut self.states[c];
            if blend.filter != FilterBlend::None {
                from += (swept.run(self.sweep, from) - from) * sweep;
            }
            match blend.eq {
                EqBlend::None => {}
                EqBlend::BassSwap => {
                    from += (from_lows.run(self.no_lows, from) - from) * swap;
                    to += (to_lows.run(self.no_lows, to) - to) * (1. - swap);
                }
                EqBlend::Rise => {
                    let highs = to_highs.run(self.highs, to);
                    let no_lows = to_lows.run(self.no_lows, to);
                    let risen = highs + (no_lows - highs) * mids;
                    to += (risen - to) * (1. - lows);
                }
            }
            *out = from as f32 * leaves + to as f32 * enters;
        }
    }
}

/// Where in a song the output is, counted in frames of the output at normal speed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tempo {
    pub(crate) from: u64,
    speed: f64,
    hold: u64,
    glide: u64,
}

impl Tempo {
    pub(crate) fn normal(from: u64) -> Self {
        Self { from, speed: 1., hold: 0, glide: 1 }
    }
    /// Plays at `speed` for `hold` frames and then glides back to normal.
    pub(crate) fn matched(from: u64, speed: f32, hold: u64, rate: u32) -> Self {
        Self { from, speed: speed as f64, hold, glide: GLIDE_SECS * rate.max(1) as u64 }
    }
    pub(crate) fn speed(&self, played: u64) -> f64 {
        let glided = played.saturating_sub(self.hold).min(self.glide) as f64 / self.glide as f64;
        1. + (self.speed - 1.) * (1. - glided)
    }
    pub(crate) fn position(&self, played: u64) -> f64 {
        let glided = played.saturating_sub(self.hold).min(self.glide) as f64;
        let ahead = played.min(self.hold) as f64 + glided - glided * glided / (2 * self.glide) as f64;
        (self.from + played) as f64 + (self.speed - 1.) * ahead
    }
    /// How many frames after `played` the song gets to `goal`, or `most` if it takes longer.
    pub(crate) fn frames_until(&self, played: u64, goal: f64, most: usize) -> usize {
        let (mut low, mut high) = (0, most);
        while low < high {
            let middle = (low + high) / 2;
            if self.position(played + middle as u64) < goal {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;
    const LENGTH: u64 = 2 * RATE as u64;

    fn blend(volume: VolumeBlend, eq: EqBlend, filter: FilterBlend) -> Blend {
        Blend { leave_ms: 0, enter_ms: 0, length_ms: 2000, speed: 1., volume, eq, filter }
    }
    /// A whole blend from a tone of one frequency into a tone of another. 0 Hz is silence.
    fn render(blend: Blend, from: f32, to: f32) -> Vec<f32> {
        let mut blender = Blender::new(RATE, 1);
        blender.begin();
        let tone = |hz: f32, n: u64| (n as f64 * std::f64::consts::TAU * hz as f64 / RATE as f64).sin() as f32 * 0.4;
        (0..LENGTH).map(|n| {
            (blender.from[0], blender.to[0]) = (tone(from, n), tone(to, n));
            let mut out = [0.];
            blender.mix(&blend, n, LENGTH, &mut out);
            out[0]
        }).collect()
    }
    /// Level around a moment of the blend, compared to that of a tone.
    fn level(heard: &[f32], progress: f32) -> f32 {
        let middle = (progress * heard.len() as f32) as usize;
        let part = &heard[middle.saturating_sub(1102)..(middle + 1103).min(heard.len())];
        (part.iter().map(|x| x * x).sum::<f32>() / part.len() as f32).sqrt() / (0.4 * FLAT_Q)
    }

    #[test]
    fn equal_power_keeps_the_level() {
        let heard = render(blend(VolumeBlend::Smooth, EqBlend::None, FilterBlend::None), 400., 1000.);
        for step in 1..20 {
            let level = level(&heard, step as f32 / 20.);
            assert!((level - 1.).abs() < 0.03, "{level} at {step}/20");
        }
    }

    #[test]
    fn overlap_keeps_both_loud_and_cut_only_ever_one() {
        for (volume, before, middle, after) in [
            (VolumeBlend::Linear, (0.6, 0.4), (0.5, 0.5), (0.4, 0.6)),
            (VolumeBlend::Overlap, (1., 1.), (1., 1.), (1., 1.)),
            (VolumeBlend::Cut, (1., 0.), (0.5, 0.5), (0., 1.)),
        ] {
            for (progress, expected) in [(0., (1., 0.)), (0.4, before), (0.5, middle), (0.6, after), (1., (0., 1.))] {
                let (leaves, enters) = volume.gains(progress, 0.001);
                assert!((leaves - expected.0).abs() < 1e-5 && (enters - expected.1).abs() < 1e-5, "{volume:?} at {progress}");
            }
        }
    }

    #[test]
    fn bass_swap_moves_the_lows_in_the_middle() {
        let swap = blend(VolumeBlend::Overlap, EqBlend::BassSwap, FilterBlend::None);
        let (leaves, enters) = (render(swap, 50., 0.), render(swap, 0., 50.));
        assert!(level(&leaves, 0.45) > 0.97 && level(&enters, 0.45) < 0.1);
        assert!(level(&leaves, 0.63) < 0.1 && level(&enters, 0.63) > 0.97);
        let (leaves, enters) = (render(swap, 3000., 0.), render(swap, 0., 3000.));
        assert!([&leaves, &enters].iter().all(|heard| level(heard, 0.4) > 0.97 && level(heard, 0.63) > 0.97), "the rest stays");
    }

    #[test]
    fn rise_brings_highs_then_mids_then_lows() {
        let rise = blend(VolumeBlend::Overlap, EqBlend::Rise, FilterBlend::None);
        for (hz, early, middle) in [(8000., true, true), (800., false, true), (50., false, false)] {
            let heard = render(rise, 0., hz);
            assert_eq!(level(&heard, 0.32) > 0.9, early, "{hz} Hz in the first third");
            assert_eq!(level(&heard, 0.55) > 0.9, middle, "{hz} Hz in the middle");
            assert!(level(&heard, 0.9) > 0.97, "{hz} Hz at the end");
        }
    }

    #[test]
    fn the_filters_close_on_the_outgoing_song_only() {
        for (filter, gone, stays) in [(FilterBlend::LowPass, 6000., 60.), (FilterBlend::HighPass, 60., 12_000.)] {
            let filter = blend(VolumeBlend::Overlap, EqBlend::None, filter);
            let heard = render(filter, gone, 0.);
            assert!(level(&heard, 0.03) > 0.9, "open at first");
            assert!(level(&heard, 0.65) < 0.35 * level(&heard, 0.03));
            assert!(level(&render(filter, stays, 0.), 0.65) > 0.9);
            assert!(level(&render(filter, 0., gone), 0.65) > 0.99);
        }
    }

    #[test]
    fn no_way_to_blend_clicks() {
        for volume in VolumeBlend::ALL {
            for eq in EqBlend::ALL {
                for filter in FilterBlend::ALL {
                    let heard = render(blend(volume, eq, filter), 110., 220.);
                    let jump = heard.windows(2).map(|w| (w[1] - w[0]).abs()).fold(heard[0].abs(), f32::max);
                    assert!(jump < 0.03, "{volume:?} {eq:?} {filter:?}: a jump of {jump}, and the tones make steps of 0.019");
                }
            }
        }
    }

    #[test]
    fn nonsense_is_brought_into_line() {
        let wild = Blend { leave_ms: 9000, enter_ms: 90_000, length_ms: 5000, speed: 2., ..blend(Default::default(), Default::default(), Default::default()) };
        let fit = wild.fit(10_000, 20_000).unwrap();
        assert_eq!((fit.leave_ms, fit.enter_ms, fit.length_ms, fit.speed), (9000, 19_000, 1000, 1.));
        assert_eq!(Blend { speed: f32::NAN, ..wild }.fit(10_000, 20_000).unwrap().speed, 1.);
        assert_eq!(Blend { speed: 0.9, ..wild }.fit(10_000, 20_000).unwrap().speed, 0.9);
        assert_eq!(wild.fit(9249, 20_000), None);
        assert_eq!(wild.fit(8000, 20_000), None);
        assert_eq!(Blend { length_ms: 249, ..wild }.fit(10_000, 20_000), None);
        assert_eq!(wild.fit(10_000, 0), None);
    }

    #[test]
    fn the_position_is_the_sum_of_the_speeds() {
        let tempo = Tempo::matched(1000, 1.05, 3000, 100);
        let mut position = 1000.;
        for played in 0..5000 {
            assert!((tempo.position(played) - position).abs() < 0.05, "{played}");
            position += tempo.speed(played);
        }
        assert_eq!(tempo.speed(3800), 1.);
        assert_eq!(tempo.frames_until(10, tempo.position(700), 1000), 690);
        assert_eq!(tempo.frames_until(10, tempo.position(700), 100), 100);
    }
}
