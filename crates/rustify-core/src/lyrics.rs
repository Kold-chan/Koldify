//! Lyrics from Spotify and from LRCLIB, which often knows when each word is sung.

use crate::catalog::load_track;
use crate::client::ApiClient;
use crate::error::SpotifyError;
use crate::Pathfinder;
use rustify_proto::endpoints::SPCLIENT_BASE;
use serde_json::Value;
use std::time::Duration;

/// LRCLIB asks clients to say who they are.
const LRCLIB_AGENT: &str = concat!("Rustify/", env!("CARGO_PKG_VERSION"), " (https://github.com/Davidonchik/rustify)");
/// How long LRCLIB may still take once Spotify has answered, with lyrics and without.
const LRCLIB_WAIT: [Duration; 2] = [Duration::from_millis(1500), Duration::from_secs(5)];

#[derive(Clone, Debug, Default)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub words: String,
    pub syllables: Vec<Syllable>,
}

#[derive(Clone, Debug)]
pub struct Syllable {
    /// Byte offset in LyricLine::words, matching the text shaper.
    pub start: usize,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

// Reject incomplete timing data as a unit: an incorrect character count
// would shift every subsequent highlight, especially for non-ASCII text.
fn parse_syllables(
    line: &Value,
    words: &str,
    from: u64,
    until: Option<u64>,
) -> Option<Vec<Syllable>> {
    let parts = line.get("syllables")?.as_array()?;
    let mut cues = Vec::with_capacity(parts.len());
    let mut chars = words.chars();
    let mut last = from;
    for (index, part) in parts.iter().enumerate() {
        let start_ms = number(part.get("startTimeMs")?)?;
        if start_ms < last
            || (index > 0 && start_ms == last)
            || until.is_some_and(|t| start_ms >= t)
        {
            return None;
        }
        let end_ms = part
            .get("endTimeMs")
            .and_then(number)
            .filter(|&t| t > start_ms);
        let count = usize::try_from(number(part.get("numChars")?)?).ok()?;
        let start = words.len() - chars.as_str().len();
        chars.nth(count.checked_sub(1)?)?;
        cues.push(Syllable {
            start,
            start_ms,
            end_ms,
        });
        last = start_ms;
    }
    chars.as_str().trim().is_empty().then_some(cues)
}

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub sync_type: String,
    pub lines: Vec<LyricLine>,
    pub provider: Option<String>,
    pub provider_display_name: Option<String>,
    pub language: Option<String>,
    pub is_rtl: bool,
}

pub fn parse_lyrics(v: &Value) -> Option<Lyrics> {
    let l = v.get("lyrics")?;
    let sync_type = l
        .get("syncType")
        .and_then(|s| s.as_str())
        .unwrap_or("UNSYNCED")
        .to_string();
    let mut lines = Vec::new();
    if let Some(arr) = l.get("lines").and_then(|x| x.as_array()) {
        for line in arr {
            let words = line
                .get("words")
                .and_then(|w| w.as_str())
                .unwrap_or("")
                .to_string();
            let start_ms = line.get("startTimeMs").and_then(number).unwrap_or(0);
            let end_ms = line
                .get("endTimeMs")
                .and_then(number)
                .filter(|&x| x > start_ms);
            lines.push(LyricLine {
                start_ms,
                end_ms,
                syllables: parse_syllables(line, &words, start_ms, end_ms).unwrap_or_default(),
                words,
            });
        }
    }
    Some(Lyrics {
        sync_type,
        lines,
        provider: l.get("provider").and_then(|x| x.as_str()).map(String::from),
        provider_display_name: l
            .get("providerDisplayName")
            .and_then(|x| x.as_str())
            .map(String::from),
        language: l.get("language").and_then(|x| x.as_str()).map(String::from),
        is_rtl: l
            .get("isRtlLanguage")
            .and_then(|x| x.as_bool())
            .unwrap_or(false),
    })
}

fn parse_lrc_timestamp(s: &str) -> Option<u64> {
    let (m, seconds) = s.split_once(':')?;
    let (sec, frac) = seconds.split_once('.').unwrap_or((seconds, ""));
    if m.is_empty() || sec.is_empty() || frac.len() > 3 || !m.bytes().chain(sec.bytes()).chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (m, sec) = (m.parse::<u64>().ok()?, sec.parse::<u64>().ok()?);
    if m > 1440 || sec >= 60 {
        return None;
    }
    let ms = if frac.is_empty() { 0 } else { frac.parse::<u64>().ok()? * 10u64.pow(3 - frac.len() as u32) };
    let t = m * 60_000 + sec * 1000 + ms;
    (t <= 86_400_000).then_some(t)
}

/// Lyrics from an LRC file, or from plain text when they are not `timed`.
pub fn parse_lrc(timed: bool, bytes: &[u8]) -> Option<Lyrics> {
    if bytes.len() > 128 * 1024 {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}');
    let (mut lines, mut plain) = (Vec::new(), Vec::new());
    for raw in text.lines().take(2048) {
        let mut rest = raw.trim();
        if rest.is_empty() {
            continue;
        }
        // A line that repeats carries all of its times.
        let mut stamps = Vec::new();
        while timed && stamps.len() < 16 {
            let Some((tag, next)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) else { break };
            let Some(ms) = parse_lrc_timestamp(tag) else { break };
            stamps.push(ms);
            rest = next.trim_start();
        }
        let words: String = rest.chars().take(512).collect();
        if !stamps.is_empty() {
            let room = 2048 - lines.len();
            lines.extend(stamps.into_iter().take(room).map(|start_ms| LyricLine { start_ms, words: words.clone(), ..Default::default() }));
        } else if (!timed || !raw.trim_start().starts_with('[')) && !words.is_empty() {
            plain.push(LyricLine { words, ..Default::default() });
        }
    }
    let synced = !lines.is_empty();
    if synced {
        lines.sort_by_key(|l| l.start_ms)
    } else {
        lines = plain
    }
    let sync_type = if synced { "LINE_SYNCED" } else { "UNSYNCED" }.into();
    (!lines.is_empty()).then(|| Lyrics { sync_type, lines, ..Default::default() })
}

/// A YAML string on one line.
fn scalar(s: &str) -> Option<String> {
    if let Some(inner) = s.strip_prefix('\'') {
        let inner = inner.strip_suffix('\'')?;
        return (!inner.replace("''", "").contains('\'')).then(|| inner.replace("''", "'"));
    }
    if s.starts_with('"') {
        return serde_json::from_str(s).ok();
    }
    (!s.starts_with(['|', '>', '&', '*', '!', '[', '{'])).then(|| s.to_owned())
}

/// Times of the words of a line. Some files are timed so badly that most of a line passes at once;
/// such a line is better off without them.
fn cues(text: &str, words: &[LyricLine]) -> Option<Vec<Syllable>> {
    const RUSHED_MS: u64 = 50;
    let mut out: Vec<Syllable> = Vec::with_capacity(words.len());
    let mut at = 0;
    for w in words.iter().filter(|w| !w.words.trim().is_empty()) {
        let word = w.words.trim();
        at = text.len() - text[at..].trim_start().len();
        if !text[at..].starts_with(word) || out.last().is_some_and(|c| c.start_ms > w.start_ms) {
            return None;
        }
        out.push(Syllable { start: at, start_ms: w.start_ms, end_ms: w.end_ms.filter(|t| *t > w.start_ms) });
        at += word.len();
    }
    let rushed = out.windows(2).filter(|w| w[1].start_ms - w[0].start_ms < RUSHED_MS).count();
    (text[at..].trim().is_empty() && rushed * 2 <= out.len()).then_some(out)
}

/// Lines and words of a Lyricsfile, the YAML in which LRCLIB keeps word timings. Reads only the
/// flat form that editors write. For anything else it returns `None`, and the LRC is used instead.
fn parse_lyricsfile(file: &str) -> Option<Vec<LyricLine>> {
    let mut lines: Vec<(LyricLine, Vec<LyricLine>)> = Vec::new();
    let mut margin = None;
    for raw in file.lines().skip_while(|l| l.trim_end() != "lines:").skip(1) {
        let body = raw.trim_start();
        if body.is_empty() {
            continue;
        }
        let indent = raw.len() - body.len();
        let item = body.strip_prefix("- ");
        if indent == 0 && item.is_none() {
            break;
        }
        let margin = *margin.get_or_insert(indent);
        let of_word = indent > margin + if item.is_some() { 0 } else { 2 };
        if item.is_some() && !of_word {
            lines.push(Default::default())
        }
        let (line, words) = lines.last_mut()?;
        if item.is_some() && of_word {
            words.push(LyricLine::default())
        }
        let target = if of_word { words.last_mut().unwrap_or(line) } else { line };
        let (key, value) = item.unwrap_or(body).split_once(':')?;
        let value = value.trim();
        match key.trim() {
            "text" => target.words = scalar(value)?,
            "start_ms" => target.start_ms = value.parse().ok()?,
            "end_ms" => target.end_ms = value.parse().ok(),
            _ => (),
        }
    }
    let lines: Vec<_> = lines
        .into_iter()
        .map(|(line, words)| {
            let text = line.words.trim();
            LyricLine { start_ms: line.start_ms, end_ms: line.end_ms.filter(|t| *t > line.start_ms), syllables: cues(text, &words).unwrap_or_default(), words: text.to_owned() }
        })
        .collect();
    (!lines.is_empty() && lines.is_sorted_by_key(|l| l.start_ms)).then_some(lines)
}

fn parse_lrclib(v: &Value) -> Option<Lyrics> {
    let text = |key: &str| v[key].as_str().filter(|s| !s.trim().is_empty());
    let mut l = if v["instrumental"] == true {
        Lyrics::default()
    } else if let Some(lines) = text("lyricsfile").filter(|_| v["hasWordSync"] == true).and_then(parse_lyricsfile) {
        Lyrics { sync_type: "LINE_SYNCED".into(), lines, ..Default::default() }
    } else {
        let synced = text("syncedLyrics").and_then(|s| parse_lrc(true, s.as_bytes()));
        synced.or_else(|| parse_lrc(false, text("plainLyrics")?.as_bytes()))?
    };
    l.is_rtl = l.lines.iter().flat_map(|l| l.words.chars()).find(|c| c.is_alphabetic()).is_some_and(|c| ('\u{590}'..='\u{8ff}').contains(&c));
    l.provider_display_name = Some("LRCLIB".into());
    Some(l)
}

async fn load_lrclib(api: &ApiClient, track_uri: &str) -> Option<Lyrics> {
    let t = load_track(&Pathfinder::new(api.clone()), track_uri).await.ok()?;
    let artist = t.artists.first().map_or(&t.artist_names, |a| &a.name);
    let seconds = (t.duration_ms as f64 / 1000.).round().to_string();
    let album = t.album.as_ref().map_or("", |a| &a.name);
    let query = [("track_name", t.title.as_str()), ("artist_name", artist), ("album_name", album), ("duration", &seconds)];
    let url = reqwest::Url::parse_with_params("https://lrclib.net/api/get", query).ok()?;
    let bytes = api.get_public_bytes(url.as_str(), &[("User-Agent", LRCLIB_AGENT)]).await.ok()?;
    parse_lrclib(&serde_json::from_slice(&bytes).ok()?)
}

/// How closely lyrics follow the song: not at all, by line, or by word.
fn precision(l: &Lyrics) -> u8 {
    let timed = l.lines.iter().filter(|l| !l.syllables.is_empty()).count();
    match l.sync_type.as_str() {
        _ if l.lines.is_empty() => 0,
        "UNSYNCED" => 1,
        _ if timed * 2 <= l.lines.len() => 2,
        _ => 3,
    }
}

/// Loads the lyrics of a track (`spotify:track:<id>`) from whoever has them timed more closely.
pub async fn load_lyrics(api: &ApiClient, track_uri: &str) -> Result<Lyrics, SpotifyError> {
    let (spotify, lrclib) = (load_spotify(api, track_uri), load_lrclib(api, track_uri));
    tokio::pin!(spotify, lrclib);
    let (spotify, early) = tokio::select! {
        spotify = &mut spotify => (spotify, None),
        lrclib = &mut lrclib => (spotify.await, Some(lrclib)),
    };
    let best = spotify.as_ref().is_ok_and(|l| precision(l) == 3);
    let lrclib = match early {
        Some(lrclib) => lrclib,
        None if best => None,
        None => tokio::time::timeout(LRCLIB_WAIT[spotify.is_err() as usize], lrclib).await.ok().flatten(),
    };
    match (spotify, lrclib) {
        (Ok(a), Some(b)) => Ok(if precision(&b) > precision(&a) { b } else { a }),
        (Err(_), Some(b)) => Ok(b),
        (spotify, None) => spotify,
    }
}

async fn load_spotify(api: &ApiClient, track_uri: &str) -> Result<Lyrics, SpotifyError> {
    let id = track_uri
        .strip_prefix("spotify:track:")
        .unwrap_or(track_uri);
    let url = format!(
        "{SPCLIENT_BASE}/color-lyrics/v2/track/{id}?format=json&vocalRemoval=false&market=from_token"
    );
    let v = api.get_json(&url).await?;
    parse_lyrics(&v).ok_or_else(|| SpotifyError::Status {
        status: 200,
        body: "lyrics response has no `lyrics` field".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_synced_lyrics() {
        let v = json!({"lyrics": {
            "syncType": "LINE_SYNCED",
            "provider": "musixmatch",
            "providerDisplayName": "Musixmatch",
            "language": "en",
            "isRtlLanguage": false,
            "lines": [
                {"startTimeMs": "1000", "words": "Hello", "endTimeMs": "0"},
                {"startTimeMs": "2500", "words": "World", "endTimeMs": "4000"}
            ]
        }});
        let l = parse_lyrics(&v).unwrap();
        assert_eq!(l.sync_type, "LINE_SYNCED");
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].start_ms, 1000);
        assert_eq!(l.lines[0].end_ms, None);
        assert_eq!(l.lines[1].words, "World");
        assert_eq!(l.lines[1].end_ms, Some(4000));
        assert_eq!(l.provider.as_deref(), Some("musixmatch"));
    }

    #[test]
    fn syllable_offsets_are_utf8_and_bad_cues_fall_back_to_lines() {
        let mut line = json!({"syllables": [
            {"startTimeMs":"1000", "numChars":2},
            {"startTimeMs":1300, "numChars":"2", "endTimeMs":1700}
        ]});
        let parts = parse_syllables(&line, "тест", 1000, None).unwrap();
        assert_eq!(parts[1].start, "те".len());
        assert_eq!(parts[1].end_ms, Some(1700));
        assert!(parse_syllables(&line, "тесто", 1000, None).is_none());
        line["syllables"][1]["startTimeMs"] = json!(999);
        assert!(parse_syllables(&line, "тест", 1000, None).is_none());
    }

    fn lyricsfile(lines: &str) -> Value {
        json!({"hasWordSync": true, "syncedLyrics": "[00:01.00] From the LRC", "lyricsfile": format!("version: '1.0'\nmetadata:\n  title: x\nlines:\n{lines}plain: |\n  - text: no line\n")})
    }

    #[test]
    fn word_timings_are_read_from_both_styles_of_quotes() {
        let single = "- text: Say \"don't\" uh-uh\n  start_ms: 1000\n  end_ms: 3000\n  words:\n  - text: 'Say '\n    start_ms: 1000\n  - text: '\"don''t\" '\n    start_ms: 1400\n  - text: uh-\n    start_ms: 1900\n  - text: uh\n    start_ms: 2200\n";
        let double = "  - text: \"Тёмная ночь \"\n    start_ms: 4000\n    words:\n      - text: \"Тёмная \"\n        start_ms: 4000\n        end_ms: 4300\n      - text: \"ночь \"\n        start_ms: 4400\n    end_ms: 5000\n";
        let l = parse_lrclib(&lyricsfile(single)).unwrap();
        assert_eq!(l.lines[0].words, "Say \"don't\" uh-uh");
        assert_eq!(l.lines[0].syllables.iter().map(|s| (s.start, s.start_ms)).collect::<Vec<_>>(), [(0, 1000), (4, 1400), (12, 1900), (15, 2200)]);
        let l = parse_lrclib(&lyricsfile(double)).unwrap();
        assert_eq!((l.lines.len(), l.lines[0].words.as_str(), l.lines[0].end_ms), (1, "Тёмная ночь", Some(5000)));
        assert_eq!((l.lines[0].syllables[1].start, l.lines[0].syllables[0].end_ms), ("Тёмная ".len(), Some(4300)));
        assert_eq!(precision(&l), 3);
    }

    #[test]
    fn words_that_all_pass_at_once_are_dropped() {
        let starts = [38_400, 41_134, 41_155, 41_182, 41_201];
        let words: String = ["They", "told", "him", "don't", "come"].iter().zip(starts).map(|(w, at)| format!("  - text: \"{w} \"\n    start_ms: {at}\n")).collect();
        let l = parse_lrclib(&lyricsfile(&format!("- text: They told him don't come\n  start_ms: 38400\n  words:\n{words}"))).unwrap();
        assert_eq!((l.lines[0].start_ms, l.lines[0].syllables.len(), precision(&l)), (38_400, 0, 2));
    }

    #[test]
    fn what_the_lyricsfile_parser_cannot_read_comes_from_the_lrc() {
        for lines in ["- text: 'broken over\n    two lines'\n  start_ms: 1\n", "- text: |\n    block\n  start_ms: 1\n", "- text: a\n  start_ms: soon\n", ""] {
            assert_eq!(parse_lrclib(&lyricsfile(lines)).unwrap().lines[0].words, "From the LRC", "{lines:?}");
        }
        assert!(parse_lrclib(&json!({"instrumental": true})).unwrap().lines.is_empty());
        assert!(parse_lrclib(&json!({"instrumental": false, "plainLyrics": null})).is_none());
        assert_eq!(precision(&parse_lrclib(&json!({"plainLyrics": "One\nTwo"})).unwrap()), 1);
    }

    #[test]
    fn missing_lyrics_field_returns_none() {
        assert!(parse_lyrics(&json!({"error": "not found"})).is_none());
    }
}
