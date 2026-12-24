//! Mix: tempo, key and beats of songs as Spotify knows them, and how one song goes over into the
//! next in time with both.

use crate::proto::{first_bytes, first_varint, parse_fields};
use crate::{SpClient, SpotifyError};
use rustify_audio::{Blend, EqBlend, FilterBlend, VolumeBlend};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Kinds of `extended-metadata`.
const BEATS: u64 = 217;
const AUDIO_ATTRIBUTES: u64 = 222;
const WAVEFORM: u64 = 237;
/// Tracks per request for tempos.
pub const TEMPO_BATCH: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tempo {
    pub bpm: f32,
    /// Place on the Camelot wheel, like "8A". Empty when it is not known.
    pub key: String,
    /// Color of that key as 0xRRGGBB.
    pub color: Option<u32>,
}

/// The value of every entity in a batched response, by URI.
fn entries(raw: &[u8]) -> Result<Vec<(String, &[u8])>, SpotifyError> {
    let mut out = Vec::new();
    for array in parse_fields(raw)?.into_iter().filter(|f| f.num == 2 && f.wire == 2) {
        for data in parse_fields(array.bytes)?.into_iter().filter(|f| f.num == 3 && f.wire == 2) {
            let data = parse_fields(data.bytes)?;
            let (Some(uri), Some(any)) = (first_bytes(&data, 2), first_bytes(&data, 3)) else { continue };
            if let Some(value) = first_bytes(&parse_fields(any)?, 2) {
                out.push((String::from_utf8_lossy(uri).into_owned(), value))
            }
        }
    }
    Ok(out)
}

fn parse_tempo(value: &[u8]) -> Option<Tempo> {
    let fields = parse_fields(value).ok()?;
    let bpm = fields.iter().find(|f| f.num == 1 && f.wire == 1).and_then(|f| f.bytes.try_into().ok()).map(f64::from_le_bytes)?;
    if !bpm.is_finite() || bpm <= 0. {
        return None;
    }
    let camelot = first_bytes(&fields, 2).and_then(|key| parse_fields(key).ok()).and_then(|key| first_bytes(&key, 3)).and_then(|c| parse_fields(c).ok()).unwrap_or_default();
    let string = |n| first_bytes(&camelot, n).and_then(|b| std::str::from_utf8(b).ok()).unwrap_or_default();
    Some(Tempo {
        bpm: bpm as f32,
        key: string(1).to_owned(),
        color: string(2).strip_prefix('#').filter(|c| c.len() == 6).and_then(|c| u32::from_str_radix(c, 16).ok()),
    })
}

/// Where the beats of a song are, and what it sounds like between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    /// Time of every beat in ms, and whether a bar begins with it.
    pub beats: Vec<(u32, bool)>,
    /// Loudness of lows, mids and highs, evenly spread over the song.
    pub wave: Vec<[u8; 3]>,
}

fn parse_beats(value: &[u8]) -> Option<Vec<(u32, bool)>> {
    let fields = parse_fields(value).ok()?;
    let per_bar = first_varint(&fields, 1).filter(|n| (2..=12).contains(n)).unwrap_or(4) as usize;
    let mut beats: Vec<(u32, bool)> = fields
        .iter()
        .filter(|f| f.num == 2 && f.wire == 2)
        .filter_map(|f| {
            let beat = parse_fields(f.bytes).ok()?;
            // Protobuf leaves zeros out, so a song that begins on a beat has no time there.
            let at = beat.iter().find(|f| f.num == 1 && f.wire == 5).map_or(Some(0.), |f| f.bytes.try_into().ok().map(f32::from_le_bytes))?;
            (at.is_finite() && at >= 0.).then(|| ((at * 1000.) as u32, first_varint(&beat, 3) == Some(1)))
        })
        .collect();
    beats.sort_by_key(|b| b.0);
    if !beats.iter().any(|b| b.1) {
        beats.iter_mut().step_by(per_bar).for_each(|b| b.1 = true)
    }
    (beats.len() > 8).then_some(beats)
}

fn parse_wave(value: &[u8]) -> Option<Vec<[u8; 3]>> {
    let fields = parse_fields(value).ok()?;
    let band = |n: u32| {
        let mut rest = first_bytes(&fields, n).unwrap_or_default();
        let mut out: Vec<u64> = Vec::with_capacity(rest.len());
        while let Some(end) = rest.iter().position(|b| b & 0x80 == 0) {
            out.push(rest[..=end].iter().take(9).enumerate().fold(0, |v, (i, b)| v | ((b & 0x7f) as u64) << (7 * i)));
            rest = &rest[end + 1..];
        }
        out
    };
    let bands = [3, 4, 5].map(band);
    let most = bands.iter().flatten().copied().max().filter(|m| *m > 0)?;
    let len = bands.iter().map(Vec::len).max()?;
    let level = |band: &Vec<u64>, i: usize| (band.get(i).copied().unwrap_or(0) * 255 / most) as u8;
    Some((0..len).map(|i| [level(&bands[0], i), level(&bands[1], i), level(&bands[2], i)]).collect())
}

/// What the listener chose for a pair of songs. Without a choice [`plan`] decides.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transition {
    pub bars: u8,
    pub volume: VolumeBlend,
    pub eq: EqBlend,
    pub filter: FilterBlend,
    /// Beats that the way out of the first song and the way into the second are moved by.
    pub shift: [i16; 2],
}
impl Default for Transition {
    fn default() -> Self {
        Self { bars: 8, volume: VolumeBlend::Smooth, eq: EqBlend::BassSwap, filter: FilterBlend::None, shift: [0; 2] }
    }
}
/// Ready-made transitions, by the names Spotify gives them.
pub const PRESETS: [(&str, VolumeBlend, EqBlend, FilterBlend); 4] = [
    ("Fade", VolumeBlend::Smooth, EqBlend::None, FilterBlend::None),
    ("Rise", VolumeBlend::Overlap, EqBlend::Rise, FilterBlend::HighPass),
    ("Blend", VolumeBlend::Overlap, EqBlend::BassSwap, FilterBlend::None),
    ("Cut", VolumeBlend::Cut, EqBlend::None, FilterBlend::None),
];

/// What [`plan`] knows about a song. Tempo is 0 and there is no grid when Spotify has none.
#[derive(Clone, Copy)]
pub struct Song<'a> {
    pub duration_ms: u64,
    pub bpm: f32,
    pub grid: Option<&'a Grid>,
}
impl Song<'_> {
    fn beat_ms(&self) -> f32 {
        if self.bpm > 0. { 60_000. / self.bpm } else { 500. }
    }
    fn beats(&self) -> &[(u32, bool)] {
        self.grid.map_or(&[], |g| &g.beats)
    }
    /// The last bar from which `length` still fits before the music ends, moved by `shift` beats.
    fn leaves(&self, length: u64, shift: i16) -> u64 {
        let beats = self.beats();
        let end = beats.last().map_or(self.duration_ms, |b| (b.0 as u64 + self.beat_ms() as u64).min(self.duration_ms));
        let latest = end.saturating_sub(length);
        let at = match beats.iter().rposition(|b| b.1 && b.0 as u64 <= latest) {
            Some(n) => beats[n.saturating_add_signed(shift as isize).min(beats.len() - 1)].0 as u64,
            None => latest.saturating_add_signed((shift as f32 * self.beat_ms()) as i64),
        };
        at.min(self.duration_ms.saturating_sub(length))
    }
    /// The first bar, moved by `shift` beats.
    fn enters(&self, shift: i16) -> u64 {
        let beats = self.beats();
        match beats.iter().position(|b| b.1) {
            Some(n) => beats[n.saturating_add_signed(shift as isize).min(beats.len() - 1)].0 as u64,
            None => (shift.max(0) as f32 * self.beat_ms()) as u64,
        }
    }
}
/// How fast the second song has to play for its beats to fall on those of the first. Twice or half
/// the tempo falls on them too. `None` when they are too far apart to hide it.
fn matched(a: f32, b: f32) -> Option<f32> {
    let ratio = if a > 0. && b > 0. { a / b } else { return None };
    [1., 2., 0.5].into_iter().map(|k| ratio * k).find(|r| (0.92..=1.08).contains(r))
}
/// The transition for a pair nobody has chosen one for: long with the basses swapped where the
/// beats match, and otherwise a short fade.
fn auto(matched: bool) -> Transition {
    if matched { Transition::default() } else { Transition { bars: 4, eq: EqBlend::None, ..Default::default() } }
}
/// Where and how `a` goes over into `b`. `None` when one of them is too short for it.
pub fn plan(a: &Song, b: &Song, chosen: Option<&Transition>) -> Option<Blend> {
    // The same tempo is no use without knowing where the beats are.
    let speed = matched(a.bpm, b.bpm).filter(|_| !a.beats().is_empty() && !b.beats().is_empty());
    let t = chosen.copied().unwrap_or_else(|| auto(speed.is_some()));
    let beats = a.beats();
    let bars: Vec<usize> = beats.iter().enumerate().filter(|b| b.1 .1).map(|b| b.0).take(2).collect();
    let per_bar = if let [from, to] = bars[..] { to - from } else { 4 };
    let length = (t.bars as f32 * per_bar as f32 * a.beat_ms()) as u64;
    let length_ms = length.min(a.duration_ms / 3).min(b.duration_ms / 3);
    (length_ms >= 250).then(|| Blend {
        leave_ms: a.leaves(length_ms, t.shift[0]),
        enter_ms: b.enters(t.shift[1]),
        length_ms,
        speed: speed.unwrap_or(1.),
        volume: t.volume,
        eq: t.eq,
        filter: t.filter,
    })
}

impl SpClient {
    /// Beats and waveform of one track. Either may be missing.
    pub async fn grid(&self, uri: &str) -> Result<Grid, SpotifyError> {
        let (uris, mut grid) = ([uri], Grid::default());
        let (beats, wave) = tokio::join!(self.extended_metadata(&uris, BEATS), self.extended_metadata(&uris, WAVEFORM));
        if let Some((_, value)) = entries(&beats?)?.first() {
            grid.beats = parse_beats(value).unwrap_or_default()
        }
        if let Some((_, value)) = wave.as_deref().ok().and_then(|raw| entries(raw).ok()).unwrap_or_default().first() {
            grid.wave = parse_wave(value).unwrap_or_default()
        }
        Ok(grid)
    }
    /// Tempo and key of up to [`TEMPO_BATCH`] tracks by URI. Those Spotify has not analyzed are left out.
    pub async fn tempos(&self, uris: &[String]) -> Result<HashMap<String, Tempo>, SpotifyError> {
        let raw = self.extended_metadata(uris, AUDIO_ATTRIBUTES).await?;
        Ok(entries(&raw)?.into_iter().filter_map(|(uri, value)| Some((uri, parse_tempo(value)?))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{field_bytes, field_string, field_varint};

    fn attributes(bpm: f64, camelot: Option<(&str, &str)>) -> Vec<u8> {
        let mut out = vec![1 << 3 | 1];
        out.extend(bpm.to_le_bytes());
        if let Some((value, color)) = camelot {
            let (mut wheel, mut key) = (Vec::new(), Vec::new());
            field_string(&mut wheel, 1, value);
            field_string(&mut wheel, 2, color);
            field_string(&mut key, 1, "D#");
            field_varint(&mut key, 2, 1);
            field_bytes(&mut key, 3, &wheel);
            field_bytes(&mut out, 2, &key);
        }
        out
    }

    /// A song with a bar of four beats, beginning at `from`.
    fn grid(bpm: f32, from: u32, beats: usize) -> Grid {
        Grid { beats: (0..beats).map(|n| (from + (n as f32 * 60_000. / bpm) as u32, n % 4 == 0)).collect(), wave: Vec::new() }
    }
    fn song(bpm: f32, grid: Option<&Grid>) -> Song<'_> {
        Song { duration_ms: 180_000, bpm, grid }
    }

    fn blend_kind(b: &Blend) -> (f32, EqBlend) {
        (b.speed, b.eq)
    }

    #[test]
    fn beats_and_waveforms_are_read_from_the_wire() {
        let mut raw = Vec::new();
        field_varint(&mut raw, 1, 3);
        for n in 0..12u32 {
            let mut beat = Vec::new();
            if n > 0 {
                beat.push(1 << 3 | 5);
                beat.extend((n as f32 * 0.5).to_le_bytes());
            }
            field_varint(&mut beat, 3, (n % 3 + 1) as u64);
            field_bytes(&mut raw, 2, &beat);
        }
        let beats = parse_beats(&raw).unwrap();
        assert_eq!((beats[0], beats[1], beats[3]), ((0, true), (500, false), (1500, true)));
        let mut raw = Vec::new();
        field_bytes(&mut raw, 3, &[0, 200, 1, 50]);
        field_bytes(&mut raw, 5, &[100, 100]);
        assert_eq!(parse_wave(&raw).unwrap(), [[0, 0, 127], [255, 0, 127], [63, 0, 0]]);
        assert!(parse_wave(&[]).is_none() && parse_beats(&[]).is_none());
    }

    #[test]
    fn songs_meet_on_the_first_beat_of_a_bar() {
        let (a, b) = (grid(120., 250, 340), grid(124., 700, 300));
        let blend = plan(&song(120., Some(&a)), &song(124., Some(&b)), None).unwrap();
        assert_eq!((blend.length_ms, blend.enter_ms), (16_000, 700));
        assert!(a.beats.contains(&(blend.leave_ms as u32, true)), "{} is no first beat", blend.leave_ms);
        let end = a.beats.last().unwrap().0 as u64 + 500;
        assert!(blend.leave_ms + blend.length_ms <= end && blend.leave_ms + blend.length_ms + 2_000 > end, "as late as it fits");
        assert!((blend.speed - 120. / 124.).abs() < 1e-3);
        let moved = Transition { shift: [-4, 8], ..Default::default() };
        let moved = plan(&song(120., Some(&a)), &song(124., Some(&b)), Some(&moved)).unwrap();
        assert_eq!((blend.leave_ms - moved.leave_ms, moved.enter_ms), (2_000, b.beats[8].0 as u64));
    }

    #[test]
    fn tempo_is_matched_only_where_it_can_be_hidden() {
        assert!((matched(139., 135.).unwrap() - 1.0296).abs() < 1e-3);
        assert!((matched(140., 70.).unwrap() - 1.).abs() < 1e-3, "every other beat falls on one");
        assert_eq!(matched(90., 128.), None);
        assert_eq!(matched(0., 128.), None);
        let blind = plan(&song(120., None), &song(122., None), None).unwrap();
        assert_eq!((blend_kind(&blind), blind.length_ms), ((1., EqBlend::None), 8_000), "without beats it is a short fade");
        let far = plan(&song(90., None), &song(128., None), None).unwrap();
        assert_eq!((far.speed, far.eq, far.enter_ms), (1., EqBlend::None, 0));
        assert_eq!(far.leave_ms + far.length_ms, 180_000);
    }

    #[test]
    fn short_songs_and_wild_shifts_stay_inside_the_song() {
        let short = Song { duration_ms: 600, bpm: 120., grid: None };
        assert_eq!(plan(&short, &song(120., None), None), None);
        let g = grid(120., 0, 340);
        for shift in [[-30_000, -30_000], [30_000, 30_000]] {
            for grid in [None, Some(&g)] {
                let t = Transition { shift, bars: 16, ..Default::default() };
                let blend = plan(&song(120., grid), &song(120., grid), Some(&t)).unwrap();
                assert!(blend.leave_ms + blend.length_ms <= 180_000, "{shift:?}: {blend:?}");
            }
        }
    }

    #[test]
    fn tempo_and_key_are_read_per_track() {
        let mut array = Vec::new();
        field_varint(&mut array, 2, AUDIO_ATTRIBUTES);
        for (uri, value) in [("spotify:track:a", attributes(138.7, Some(("2A", "#5CEFA2")))), ("spotify:track:b", attributes(90., None)), ("spotify:track:c", attributes(0., None))] {
            let (mut any, mut data) = (Vec::new(), Vec::new());
            field_string(&mut any, 1, "type.googleapis.com/x");
            field_bytes(&mut any, 2, &value);
            field_string(&mut data, 2, uri);
            field_bytes(&mut data, 3, &any);
            field_bytes(&mut array, 3, &data);
        }
        let mut raw = Vec::new();
        field_bytes(&mut raw, 2, &array);
        let all: HashMap<_, _> = entries(&raw).unwrap().into_iter().filter_map(|(u, v)| Some((u, parse_tempo(v)?))).collect();
        assert_eq!(all["spotify:track:a"], Tempo { bpm: 138.7, key: "2A".into(), color: Some(0x5cefa2) });
        assert_eq!(all["spotify:track:b"], Tempo { bpm: 90., ..Default::default() });
        assert!(!all.contains_key("spotify:track:c"), "0 BPM means that it is not known");
    }
}
