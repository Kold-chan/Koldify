use super::*;
use std::{borrow::Cow, hash::Hash};
pub const WHITE: Color = Color::hex(0xfaf9ff);
pub const MUTED: Color = Color::hex(0xb9b7cb);
pub const FAINT: Color = Color::hex(0x9896af);
pub const ACCENT: Color = Color::hex(0xc0adff);
pub const INK: Color = Color::hex(0x1b1033);
pub const PINK: Color = Color::hex(0xff83ac);
pub const UV: Rect = rect(0., 0., 1., 1.);
pub fn accent_color() -> Color {
    css::active().accent.unwrap_or(ACCENT)
}
pub fn text_color() -> Color {
    css::active().text.unwrap_or(WHITE)
}
pub fn muted_color() -> Color {
    css::active().muted.unwrap_or(MUTED)
}
pub fn faint_color() -> Color {
    css::active().faint.unwrap_or(FAINT)
}
pub fn ink_color() -> Color {
    css::active().ink.unwrap_or(INK)
}
/// Sizes and glass of the layout, in points. The lab build changes them while the app runs.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "lab", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "lab", serde(default))]
pub struct Look {
    /// Blur radius of glass.
    pub blur: f32,
    /// How milky glass is, from 0 to 1.
    pub tint: f32,
    /// Brightest the artwork behind text may get, from 0 to 255. 54 keeps grey text at 4.5:1,
    /// also on a tile.
    pub light: f32,
    /// Corner radius of panels.
    pub radius: f32,
    /// Space around and between panels.
    pub gap: f32,
    /// Width of the library and of the inspector.
    pub side: f32,
    /// Height of a track row.
    pub row: f32,
    /// Width of a cover in a shelf.
    pub card: f32,
    /// Space between covers.
    pub space: f32,
}
impl Default for Look {
    fn default() -> Self {
        Self { blur: 28., tint: 0.22, light: 54., radius: 26., gap: 12., side: 304., row: 48., card: 168., space: 18. }
    }
}
impl Look {
    pub fn of(skin: Skin) -> Self {
        match skin {
            Skin::Glass => Self::default(),
            Skin::Spotify => Self { radius: 8., gap: 8., side: 320., row: 56., card: 172., space: 24., ..Self::default() },
        }
    }
    pub fn apply(&self, ctx: &mut Context) {
        ctx.theme.thick.blur = self.blur;
        ctx.theme.regular.blur = self.blur * 0.75;
        ctx.theme.glass_tint = self.tint;
        ctx.theme.flat = css::spotify().then_some(Color::hex(0x282828));
    }
}
pub fn glow(ctx: &mut Context) -> ImageId {
    let mut pixels = Vec::with_capacity(256 * 256 * 4);
    for i in 0..65536 {
        let x = (i % 256) as f32 / 127.5 - 1.;
        let y = (i / 256) as f32 / 127.5 - 1.;
        let a = (1. - x * x - y * y).max(0.).powi(3);
        pixels.extend_from_slice(&[255, 255, 255, (255. * a) as u8])
    }
    ctx.add_image(256, 256, pixels)
}
pub fn background(ctx: &mut Context, g: ImageId, color: u32) {
    background_bleed(ctx, g, color, 0.);
}
pub fn background_bleed(ctx: &mut Context, g: ImageId, color: u32, bleed: f32) {
    let s = ctx.screen;
    let (w, h) = (s.width(), s.height());
    let (hue, sat, _) = Color::hex(color).to_hsv();
    let c = Color::from_hsv(hue, sat.max(0.52), 0.84);
    let theme = css::active();
    let top = theme.bg_top.unwrap_or(Color::hex(0x211c38));
    let bottom = theme.bg_bottom.unwrap_or(Color::hex(0x090911));
    let glow_col = theme.bg_glow.unwrap_or_else(|| c.fade(0.46));
    let mut p = ctx.background();
    p.gradient(s.expand(bleed), 0., top, bottom, vec2(0.25, 1.));
    if glow_col.a > 0.001 {
        p.image(
            Rect::from_center_size(vec2(w * 0.68, h * 0.04), vec2(w * 1.7, h * 1.6)),
            0.,
            g,
            UV,
            glow_col,
        );
    }
}
pub fn welcome_panel(id: impl Hash, screen: Rect, t: f32, offset: f32) -> Panel {
    let area = Rect::from_center_size(
        screen.center() + vec2(0., offset + 15. * (1. - t)),
        vec2(534., 422.),
    );
    Panel::new(id, area).corner(36.).padding(29.).presence(t)
}

pub fn welcome_header(ui: &mut Ui, title: &str, subtitle: &str, t: f32, busy: bool) {
    let a = ui.available();
    let w = a.width();
    let area = sub(a, 0., 0., w, 58.);
    let time = (ui.ctx.time % 3600.) as f32;
    let moving = !ui.ctx.theme.reduce_motion;
    if moving && ui.ctx.input.focused {
        ui.ctx.request_repaint_after(Duration::from_millis(if ui.ctx.quality == Quality::Low {
            66
        } else {
            33
        }));
    }
    let mut p = ui.painter();
    for i in -19i32..=19 {
        let n = i.abs() as f32;
        let (x, width, height, alpha) = if n <= 2. {
            (i as f32 * 11., 7.8, [58., 39., 20.][n as usize], 1.)
        } else {
            // Stagger the peaks on each side without moving the five-bar mark.
            let level = if moving {
                let phase = time * 6. + i as f32 * 0.18;
                let wave = (phase - n * 0.72).sin();
                let beat = (phase * 1.91 + n * 1.53).sin();
                (0.53 + 0.29 * wave + 0.18 * beat).powi(2)
            } else {
                (n * 0.74).sin().powi(2) * 0.68
            };
            (
                i.signum() as f32 * (24. + 10. * n),
                4.,
                (5. + level * if busy { 35. } else { 29. }) * (0.25 + 0.75 * t),
                (20. - n) * (0.026 + 0.015 * level),
            )
        };
        let bar = Rect::from_center_size(
            area.center() + vec2(x, 0.),
            vec2(width, height),
        );
        p.gradient(
            bar,
            Corner::Capsule,
            if css::spotify() { accent_color() } else { Color::hex(0xffdbff) }.fade(alpha),
            if css::spotify() { accent_color() } else { Color::hex(0x9670ff) }.fade(alpha),
            vec2(0.2, 1.),
        );
    }
    drop(p);
    center(ui, sub(a, 0., 66., w, 38.), title, 30., Weight::Bold, WHITE);
    center(ui, sub(a, 0., 105., w, 24.), subtitle, 14., Weight::Medium, MUTED);
}

pub fn row(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate(vec2(ui.available_width(), h))
}
pub fn sub(a: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    rect(a.left() + x, a.top() + y, w, h)
}
fn themed_text_color(c: Color) -> Color {
    let theme = css::active();
    if c == WHITE {
        theme.text.unwrap_or(c)
    } else if c == MUTED {
        theme.muted.unwrap_or(c)
    } else if c == FAINT {
        theme.faint.unwrap_or(c)
    } else if c == ACCENT {
        theme.accent.unwrap_or(c)
    } else if c == INK {
        theme.ink.unwrap_or(c)
    } else {
        c
    }
}
pub fn text(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color) {
    draw_text(ui, a, s, size, weight, themed_text_color(c), false)
}
pub fn center(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color) {
    draw_text(ui, a, s, size, weight, themed_text_color(c), true)
}
fn draw_text(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color, mid: bool) {
    if s.is_empty() || a.width() < 4. || !a.intersects(&ui.clip) {
        return;
    }
    let style = TextStyle::new(size).weight(weight);
    let s = s.lines().next().unwrap_or("");
    let mut l = ui.layout_text(s, &style);
    if l.size.x > a.width() + 0.05 {
        let id = Id::new(("fit", s, size.to_bits(), weight, a.width().to_bits()));
        let short = ui
            .ctx
            .try_get::<std::rc::Rc<String>>(id)
            .unwrap_or_else(|| {
                let (mut low, mut high) = (0, s.chars().count());
                while low < high {
                    let n = (low + high).div_ceil(2);
                    let t = format!("{}…", s.chars().take(n).collect::<String>());
                    if ui.layout_text(&t, &style).size.x <= a.width().floor() {
                        low = n
                    } else {
                        high = n - 1
                    }
                }
                let t = std::rc::Rc::new(format!("{}…", s.chars().take(low).collect::<String>()));
                ui.ctx.set(id, t.clone());
                t
            });
        l = ui.layout_text(&short, &style)
    }
    let x = if mid {
        a.center().x - l.size.x * 0.5
    } else {
        a.left()
    };
    ui.painter().text(
        vec2(x.round(), (a.center().y - l.size.y * 0.5).round()),
        &l,
        c,
    )
}
/// Draws clickable text that highlights and underlines on hover.
pub fn link_text_ex(
    ui: &mut Ui,
    key: impl Hash,
    a: Rect,
    label: &str,
    size: f32,
    weight: Weight,
    base: Color,
) -> (bool, bool) {
    if label.is_empty() || a.width() < 2. {
        return (false, false);
    }
    let w = ui.ctx.measure(label, size, weight).x.min(a.width());
    if w < 2. {
        return (false, false);
    }
    let b = rect(a.left(), a.top(), w, a.height());
    let (r, h) = hit(ui, key, b, label);
    let base = themed_text_color(base);
    let accent = accent_color();
    let c = base.lerp(accent, h);
    draw_text(ui, b, label, size, weight, c, false);
    if h > 0.01 {
        let y = a.center().y + size * 0.52 + 1.;
        ui.painter().line(
            vec2(b.left(), y),
            vec2(b.right(), y),
            1.25,
            accent.fade(h.min(1.)),
        );
    }
    (r.clicked(), r.secondary_clicked)
}

pub struct ArtistHit {
    pub artist: ArtistRef,
    pub secondary: bool,
}

/// Renders a comma-separated artist line with individual hoverable links.
/// Returns the activated artist and whether it was a secondary (right) click.
pub fn artist_links(
    ui: &mut Ui,
    id: Id,
    a: Rect,
    artists: &[ArtistRef],
    fallback: &str,
    size: f32,
    weight: Weight,
    base: Color,
    targets: &mut Vec<(Rect, ArtistRef)>,
) -> Option<ArtistHit> {
    if artists.is_empty() {
        text(ui, a, i18n::label(fallback), size, weight, base);
        return None;
    }
    let base = themed_text_color(base);
    let mut clicked = None;
    let mut x = a.left();
    let style = TextStyle::new(size).weight(weight);
    let sep_w = ui.ctx.measure(", ", size, weight).x;
    for (i, ar) in artists.iter().enumerate() {
        if i > 0 {
            if a.right() - x < sep_w + 2. {
                break;
            }
            let l = ui.layout_text(", ", &style);
            let y = (a.center().y - l.size.y * 0.5).round();
            ui.painter().text(vec2(x.round(), y), &l, base);
            x += sep_w;
        }
        let max_w = a.right() - x;
        if max_w < 2. {
            break;
        }
        let w = ui.ctx.measure(&ar.name, size, weight).x;
        let b = rect(x, a.top(), w.min(max_w), a.height());
        let clickable = ar.uri.starts_with("spotify:") && !local_files::is_local_uri(&ar.uri);
        if clickable {
            targets.push((b, ar.clone()));
            let (left, right) =
                link_text_ex(ui, id.with(("artist", i)), b, &ar.name, size, weight, base);
            if left || right {
                clicked = Some(ArtistHit {
                    artist: ar.clone(),
                    secondary: right,
                });
            }
        } else {
            draw_text(ui, b, &ar.name, size, weight, base, false);
        }
        x += w;
        if w > max_w + 0.5 {
            break;
        }
    }
    clicked
}

/// Mint-green verified seal with a transparent check cutout (matches the badge asset).
pub fn verified_badge(ui: &mut Ui, center: Vec2, size: f32) {
    let mut p = ui.painter();
    p.icon(center, size, Icon::VerifiedBadge, Color::hex(0xc5f0c9));
}

/// Draws the explicit-content badge at the start of `a` and returns the
/// horizontal offset for the following text.
pub fn explicit_badge(ui: &mut Ui, a: Rect) -> f32 {
    let badge = rect(a.left(), a.center().y - 9., 19., 18.);
    ui.painter().fill(badge, 5.5, Color::white(0.26));
    center(ui, badge, "E", 12.5, Weight::Bold, WHITE);
    24.
}

#[derive(Clone)]
pub struct BioWord {
    pub text: String,
    pub uri: Option<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub semibold: bool,
}

pub struct BioLayout {
    pub words: Vec<BioWord>,
    pub height: f32,
    pub line_h: f32,
}

/// Parses Spotify biography HTML into paragraphs of inline text/link segments.
pub fn parse_bio_blocks(html: &str) -> Vec<Vec<(String, Option<String>)>> {
    let mut runs: Vec<(String, Option<String>)> = Vec::new();
    let mut link: Option<String> = None;
    let mut i = 0usize;
    let mut plain = String::new();
    while i < html.len() {
        let rest = &html[i..];
        if rest.starts_with("<a ") || rest.starts_with("<a>") {
            if !plain.is_empty() {
                runs.push((decode_entities(&plain), link.take()));
                plain.clear();
            }
            let Some(end) = rest.find('>') else {
                break;
            };
            let tag = &rest[..end];
            let href = tag.find("href=\"").and_then(|p| {
                let after = &tag[p + 6..];
                after.find('"').map(|e| after[..e].to_string())
            });
            link = href;
            i += end + 1;
        } else if rest.starts_with("</a>") {
            if !plain.is_empty() {
                runs.push((decode_entities(&plain), link.take()));
                plain.clear();
            }
            link = None;
            i += 4;
        } else if rest.starts_with('<') {
            if let Some(end) = rest.find('>') {
                i += end + 1;
            } else {
                break;
            }
        } else {
            let next = rest.find('<').unwrap_or(rest.len());
            plain.push_str(&rest[..next]);
            i += next;
        }
    }
    if !plain.is_empty() {
        runs.push((decode_entities(&plain), link));
    } else if let Some(u) = link {
        // Nothing after an unclosed link tag.
        let _ = u;
    }
    let mut blocks: Vec<Vec<(String, Option<String>)>> = Vec::new();
    let mut cur: Vec<(String, Option<String>)> = Vec::new();
    for (text, uri) in runs {
        let mut parts = text.split('\n').peekable();
        while let Some(part) = parts.next() {
            let clean = part.trim_end_matches('\r');
            if !clean.is_empty() {
                if let Some(last) = cur.last_mut().filter(|(_, u)| *u == uri) {
                    last.0.push_str(clean);
                } else {
                    cur.push((clean.to_string(), uri.clone()));
                }
            }
            if parts.peek().is_some() && !cur.is_empty() {
                blocks.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        blocks.push(cur);
    }
    blocks
}

/// Lays out biography HTML with bold clickable inline links.
pub fn bio_layout(ui: &mut Ui, html: &str, width: f32) -> BioLayout {
    let size = 14.;
    let line_h = size * 1.42;
    let para_gap = size * 0.62;
    let space_w = ui.ctx.measure(" ", size, Weight::Regular).x.max(3.2);
    let blocks = parse_bio_blocks(html);
    let mut words = Vec::new();
    let mut y = 0f32;
    let mut first_block = true;
    let width = width.max(40.);
    for block in blocks {
        if !first_block {
            y += para_gap;
        }
        first_block = false;
        let mut tokens: Vec<(String, Option<String>, bool)> = Vec::new();
        let mut space = false;
        for (text, uri) in &block {
            let mut word = String::new();
            for ch in text.chars() {
                if ch.is_whitespace() {
                    if !word.is_empty() {
                        tokens.push((std::mem::take(&mut word), uri.clone(), space));
                    }
                    space = true;
                } else {
                    word.push(ch);
                }
            }
            if !word.is_empty() {
                tokens.push((word, uri.clone(), space));
                space = false;
            }
        }
        let mut x = 0f32;
        let mut line_has = false;
        for (word, uri, space_before) in tokens {
            let semibold = uri.is_some();
            let weight = if semibold {
                Weight::Semibold
            } else {
                Weight::Regular
            };
            let ww = ui.ctx.measure(&word, size, weight).x;
            let sp = if space_before && line_has {
                space_w
            } else {
                0.
            };
            if line_has && x + sp + ww > width {
                y += line_h;
                x = 0.;
            } else if line_has {
                x += sp;
            }
            words.push(BioWord {
                text: word,
                uri: uri.filter(|u| u.starts_with("spotify:") || u.starts_with("http")),
                x,
                y,
                width: ww,
                semibold,
            });
            x += ww;
            line_has = true;
        }
        if line_has {
            y += line_h;
        }
    }
    BioLayout {
        words,
        height: y.max(line_h),
        line_h,
    }
}

/// Draws a biography layout at `origin`. Returns a clicked link URI, if any.
pub fn draw_bio(
    ui: &mut Ui,
    id: Id,
    origin: Vec2,
    layout: &BioLayout,
    base: Color,
) -> Option<String> {
    let size = 14.;
    let mut clicked = None;
    for (i, w) in layout.words.iter().enumerate() {
        let style = TextStyle::new(size).weight(if w.semibold {
            Weight::Semibold
        } else {
            Weight::Regular
        });
        let l = ui.layout_text(&w.text, &style);
        let pos = vec2((origin.x + w.x).round(), (origin.y + w.y).round());
        if let Some(uri) = &w.uri {
            let a = rect(
                origin.x + w.x,
                origin.y + w.y,
                w.width.max(2.),
                layout.line_h,
            );
            let (r, h) = hit(ui, id.with(("bio-link", i)), a, &w.text);
            let c = text_color().lerp(accent_color(), h);
            ui.painter().text(pos, &l, c);
            if h > 0.01 {
                let y = origin.y + w.y + size * 1.16;
                ui.painter().line(
                    vec2(a.left(), y),
                    vec2(a.left() + a.width(), y),
                    1.2,
                    accent_color().fade(h.min(1.)),
                );
            }
            if r.clicked() {
                clicked = Some(uri.clone());
            }
        } else {
            ui.painter().text(pos, &l, base);
        }
    }
    clicked
}

pub fn heading(ui: &mut Ui, s: &str) {
    let a = row(ui, 35.);
    text(ui, a, s, 22., Weight::Bold, WHITE)
}
pub fn para(ui: &mut Ui, s: &str) {
    if !s.is_empty() {
        ui.styled_text(s, TextStyle::new(14.).wrap(ui.available_width()), muted_color());
    }
}
pub fn hit(ui: &mut Ui, key: impl Hash, a: Rect, label: &str) -> (Response, f32) {
    let id = ui.make_id(key);
    let r = ui.interact(id, a, Sense::Click);
    if r.hovered {
        ui.ctx.cursor = rust_glass::context::Cursor::Pointer
    }
    ui.ctx.focusable(id);
    if let Some(n) = ui.access(id, rust_glass::accessibility::Role::Button, a) {
        n.label(label);
    }
    let t = ui
        .ctx
        .animate_bool(id.with("hover"), r.hovered, Tuning::SNAP);
    ui.focus_ring(id, a, 12.);
    (r, t)
}
pub fn press(ui: &mut Ui, r: &Response) -> f32 {
    ui.ctx
        .animate_bool(r.id.with("down"), r.held, Tuning::PRESS)
}
pub fn surface(ui: &mut Ui, a: Rect, r: f32, t: f32) {
    let theme = css::active();
    let op = theme.surface_opacity.unwrap_or(1.0);
    let top = theme
        .surface_bg
        .unwrap_or_else(|| Color::white(0.105 + t * 0.082))
        .fade(op);
    let bottom = theme
        .surface_bg_bottom
        .or(theme.surface_bg)
        .unwrap_or_else(|| Color::white(0.05 + t * 0.07))
        .fade(op);
    let border = theme
        .surface_border
        .unwrap_or_else(|| Color::white(0.105 + t * 0.10))
        .fade(op);
    let mut p = ui.painter();
    p.gradient(a, r, top, bottom, vec2(0.4, 1.));
    p.stroke(a, r, 1., border)
}
pub fn icon(ui: &mut Ui, key: impl Hash, a: Rect, i: Icon, label: &str, on: bool) -> bool {
    let (r, h) = hit(ui, key, a, label);
    let d = press(ui, &r);
    let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SMOOTH);
    let b = a.shrink(d * 2.);
    let acc = accent_color();
    let txt = text_color();
    let mut muted = muted_color();
    let theme = css::active();
    if let Some(c) = theme.icon_color {
        muted = c;
    }
    let c = if i == Icon::Heart { PINK } else { acc };
    let mode = matches!(i, Icon::Shuffle | Icon::Repeat | Icon::RepeatOne);
    let mut p = ui.painter();
    if css::spotify() {
        if mode {
            let dot = Rect::from_center_size(vec2(a.center().x, a.bottom() - 2.), vec2(4., 4.));
            p.fill(dot, Corner::Capsule, acc.fade(t))
        }
    } else if mode {
        p.gradient(
            b,
            Corner::Capsule,
            txt.fade(h * 0.13 + t * 0.13),
            acc.fade(h * 0.08 + t * 0.075),
            vec2(0.16, 1.),
        );
        p.stroke(b, Corner::Capsule, 1., acc.fade(t * 0.26));
    } else if let Some(hbg) = theme.icon_hover_bg {
        p.fill(b, Corner::Capsule, hbg.fade((h * 0.6 + t * 0.55).min(1.0)));
    } else {
        p.fill(b, Corner::Capsule, Color::white(h * 0.115 + t * 0.065));
    }
    let side = a.width().min(a.height());
    let size = match i {
        Icon::TrackDetails
        | Icon::Lyrics
        | Icon::MusicQueue
        | Icon::Connect
        | Icon::ArrowsOut
        | Icon::ArrowsIn => {
            if a.width() >= 37. {
                22.
            } else {
                20.
            }
        }
        Icon::Volume | Icon::VolumeLow | Icon::VolumeX => 22.,
        _ if mode => side.min(40.) * 0.63,
        _ => side * 0.56,
    };
    p.icon(a.center(), size, i, muted.lerp(txt, h).lerp(c, t));
    if r.hovered && !label.is_empty() {
        tooltip(ui.ctx, r.id, r.rect, label)
    }
    r.clicked()
}
pub fn play(ui: &mut Ui, key: impl Hash, a: Rect, on: bool, loading: bool) -> bool {
    play_in(ui, key, a, on, loading, false)
}
/// The play button. `plain` is the one of the player, which Spotify keeps white.
pub fn play_in(ui: &mut Ui, key: impl Hash, a: Rect, on: bool, loading: bool, plain: bool) -> bool {
    let (r, h) = hit(ui, key, a, if on { tr("Pause") } else { tr("Play") });
    let d = press(ui, &r);
    let t = ui.ctx.animate_bool(r.id.with("play"), on, Tuning::PRESS);
    let b = a.expand(1.45 * h - 2.8 * d);
    let theme = css::active();
    let op = theme.button_opacity.unwrap_or(1.0);
    let top = theme
        .play_bg
        .or(theme.button_active_bg)
        .unwrap_or_else(text_color)
        .fade(op);
    let bottom = theme
        .play_bg_bottom
        .or(theme.play_bg)
        .or(theme.button_active_bg_bottom)
        .or(theme.button_active_bg)
        .unwrap_or(Color::hex(0xdacfff))
        .fade(op);
    let fg = theme
        .play_color
        .or(theme.button_active_color)
        .unwrap_or_else(ink_color)
        .fade(op);
    let (top, bottom, fg) = if plain && css::spotify() { (text_color(), text_color(), ink_color()) } else { (top, bottom, fg) };
    let mut p = ui.painter();
    p.shadow(b, Corner::Capsule, 12., Color::black(0.28 * op));
    p.gradient(b, Corner::Capsule, top, bottom, vec2(0.25, 1.));
    if !loading {
        for (i, k) in [(Icon::Pause, t), (Icon::Play, 1. - t)] {
            if k > 0.01 {
                p.icon(
                    a.center(),
                    b.width() * 0.55 * (0.6 + k * 0.4),
                    i,
                    fg.fade(k.min(1.)),
                )
            }
        }
    } else {
        ui.in_rect(r.id.with("wait"), a.shrink(a.width() * 0.24), |ui| {
            ui.add(Spinner::new().size(a.width() * 0.52).color(fg));
        });
    }
    r.clicked()
}
pub fn pill(ui: &mut Ui, key: impl Hash, a: Rect, s: &str, i: Option<Icon>, on: bool) -> bool {
    let (r, h) = hit(ui, key, a, s);
    let d = press(ui, &r);
    let t = ui.ctx.animate_bool(r.id.with("sel"), on, Tuning::SNAP);
    let b = a.shrink(1.7 * d - 0.7 * h);
    let theme = css::active();
    let op = theme.button_opacity.unwrap_or(1.0);
    let fg_normal = theme.button_color.unwrap_or_else(text_color);
    let fg_active = theme.button_active_color.unwrap_or_else(ink_color);
    let c = fg_normal.lerp(fg_active, t).fade(op);
    let base_top = theme
        .button_bg
        .unwrap_or_else(|| Color::white(0.13 + h * 0.1));
    let base_bottom = theme
        .button_bg_bottom
        .or(theme.button_bg)
        .unwrap_or_else(|| Color::white(0.065 + h * 0.08));
    let (norm_top, norm_bottom) = if let Some(hov) = theme.button_hover_bg {
        (base_top.lerp(hov, h), base_bottom.lerp(hov, h))
    } else if theme.button_bg.is_some() {
        (
            base_top.lerp(Color::white(base_top.a), h * 0.18),
            base_bottom.lerp(Color::white(base_bottom.a), h * 0.18),
        )
    } else {
        (base_top, base_bottom)
    };
    let act_top = theme.button_active_bg.unwrap_or_else(text_color);
    let act_bottom = theme
        .button_active_bg_bottom
        .or(theme.button_active_bg)
        .unwrap_or(Color::hex(0xd8ceff));
    let border = theme
        .button_border
        .unwrap_or_else(|| Color::white(0.13 + h * 0.09))
        .fade(op);
    let mut p = ui.painter();
    p.gradient(
        b,
        Corner::Capsule,
        norm_top.lerp(act_top, t).fade(op),
        norm_bottom.lerp(act_bottom, t).fade(op),
        vec2(0.1, 1.),
    );
    p.stroke(b, Corner::Capsule, 1., border);
    let mut label = b.shrink2(vec2(8., 0.));
    if let Some(i) = i {
        let width = ui
            .ctx
            .measure(s, 14., Weight::Semibold)
            .x
            .min(b.width() - 43.);
        ui.painter().icon(
            vec2(b.center().x - width * 0.5 - 5., b.center().y),
            18.,
            i,
            c,
        );
        label.min.x += 23.;
    }
    center(ui, label, s, 14., Weight::Semibold, c);
    r.clicked()
}
/// A button that is only an outline, as Spotify draws Follow.
pub fn outline(ui: &mut Ui, key: impl Hash, a: Rect, s: &str) -> bool {
    let (r, h) = hit(ui, key, a, s);
    ui.painter().stroke(a.expand(h), Corner::Capsule, 1., muted_color().lerp(text_color(), h));
    center(ui, a, s, 14., Weight::Bold, WHITE);
    r.clicked()
}
pub fn action(ui: &mut Ui, label: &str, i: Icon, primary: bool) -> bool {
    let w = ui.ctx.measure(label, 14., Weight::Semibold).x + 51.;
    let a = ui.allocate(vec2(w, 36.));
    pill(ui, label, a, label, Some(i), primary)
}
/// Right-aligned text, for columns of numbers.
pub fn right(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color) {
    let w = ui.ctx.measure(s, size, weight).x.min(a.width());
    text(ui, rect(a.right() - w - 0.5, a.top(), w + 1., a.height()), s, size, weight, c)
}

/// The five bars of the logo mark the current track; they move while it plays.
pub fn bars(ui: &mut Ui, mid: Vec2, size: f32, playing: bool) {
    // Low quality is the energy saver.
    let moving = playing && !ui.ctx.theme.reduce_motion && ui.ctx.quality != Quality::Low;
    if moving {
        ui.ctx.request_repaint_after(Duration::from_millis(66));
    }
    let time = (ui.ctx.time % 3600.) as f32;
    let mut p = ui.painter();
    for (i, rest) in [0.35, 0.73, 1., 0.62, 0.34].into_iter().enumerate() {
        let k = if moving { rest * (0.62 + 0.38 * (time * 5.2 + i as f32 * 1.7).sin()) } else { rest * 0.8 };
        let b = Rect::from_center_size(mid + vec2((i as f32 - 2.) * size * 0.2, 0.), vec2(size * 0.12, size * k));
        p.fill(b, Corner::Capsule, accent_color());
    }
}

/// A centered message with its action right below it.
pub fn state(ui: &mut Ui, i: Icon, title: &str, detail: &str, action: Option<(&str, Icon)>) -> bool {
    let a = row(ui, if action.is_some() { 226. } else { 164. });
    ui.painter().icon(vec2(a.center().x, a.top() + 56.), 34., i, muted_color());
    center(ui, sub(a, 0., 86., a.width(), 28.), title, 18., Weight::Semibold, text_color());
    center(ui, sub(a, 0., 114., a.width(), 24.), detail, 14., Weight::Regular, muted_color());
    action.is_some_and(|(label, i)| {
        let w = ui.ctx.measure(label, 14., Weight::Semibold).x + 58.;
        pill(ui, label, Rect::from_center_size(vec2(a.center().x, a.top() + 176.), vec2(w, 38.)), label, Some(i), true)
    })
}

/// Placeholder in the shape of a page that is on its way.
pub fn skeleton(ui: &mut Ui, head: f32, line: f32) {
    let k = if ui.ctx.theme.reduce_motion { 1. } else { 0.78 + 0.22 * ((ui.ctx.time * 3.4) as f32).sin() };
    ui.ctx.request_repaint_after(Duration::from_millis(66));
    let c = Color::white(0.085 * k);
    if head > 0. {
        let a = row(ui, head);
        let mut p = ui.painter();
        p.fill(sub(a, 0., 0., head, head), head * 0.14, c);
        p.fill(sub(a, head + 24., head * 0.2, a.width() * 0.36, 28.), 9., c);
        p.fill(sub(a, head + 24., head * 0.2 + 42., a.width() * 0.22, 14.), 6., c);
        ui.space(14.);
    }
    for i in 0..9 {
        let a = row(ui, line - ui.spacing);
        let z = a.height() - 8.;
        let mut p = ui.painter();
        p.fill(sub(a, 40., 4., z, z), z * 0.18, c);
        p.fill(sub(a, 54. + z, a.height() * 0.5 - 13., a.width() * (0.2 + 0.05 * (i % 4) as f32), 11.), 5., c);
        p.fill(sub(a, 54. + z, a.height() * 0.5 + 4., a.width() * 0.13, 9.), 4., c);
    }
}

/// Rectangles of a grid with `n` cells. Those out of view are left out.
pub fn cells(ui: &mut Ui, n: usize, cols: usize, gap: Vec2, h: f32) -> Vec<(usize, Rect)> {
    let lines = n.div_ceil(cols);
    let a = row(ui, (lines as f32 * (h + gap.y) - gap.y).max(0.));
    let w = (a.width() + gap.x) / cols as f32 - gap.x;
    let line = |y: f32| ((y - a.top()) / (h + gap.y)).max(0.);
    let (first, last) = (line(ui.clip.top()).floor() as usize, line(ui.clip.bottom()).ceil() as usize);
    (first * cols..(last * cols).min(n))
        .map(|i| (i, sub(a, (i % cols) as f32 * (w + gap.x), (i / cols) as f32 * (h + gap.y), w, h)))
        .filter(|(_, b)| b.intersects(&ui.clip))
        .collect()
}

/// Where items of these widths go in lines no wider than `w`: x, and the number of the line.
pub fn flow(widths: &[f32], gap: f32, w: f32) -> Vec<(f32, usize)> {
    let (mut x, mut line) = (0., 0);
    let mut out = Vec::with_capacity(widths.len());
    for a in widths {
        if x > 0. && x + a > w + 0.5 {
            (x, line) = (0., line + 1)
        }
        out.push((x, line));
        x += a + gap
    }
    out
}

/// Wrapped text, cut to `lines`.
pub fn clamp(ui: &mut Ui, s: &str, size: f32, weight: Weight, w: f32, lines: usize) -> std::rc::Rc<rust_glass::text::TextLayout> {
    let style = TextStyle::new(size).weight(weight).wrap(w);
    let whole = ui.layout_text(s, &style);
    let max = ui.layout_text("A", &style).size.y * (lines as f32 + 0.5);
    if whole.size.y <= max {
        return whole;
    }
    let (mut low, mut high) = (0, s.chars().count());
    while low < high {
        let n = (low + high).div_ceil(2);
        if ui.layout_text(&ellipsize(s, n), &style).size.y <= max { low = n } else { high = n - 1 }
    }
    ui.layout_text(&ellipsize(s, low), &style)
}

/// A message that is alone on its page does not stick to the top edge.
pub fn lower(ui: &mut Ui) {
    let h = ui.ctx.screen.height();
    ui.space((h * 0.16 / 4.).round() * 4.)
}

pub fn page_title(ui: &mut Ui, s: &str) {
    let a = row(ui, 40.);
    text(ui, a, s, 30., Weight::Bold, WHITE)
}

/// Text size of a section title.
pub fn section_size() -> f32 {
    if css::spotify() { 24. } else { 20. }
}
pub fn section_title(ui: &mut Ui, s: &str) {
    let a = row(ui, 32.);
    text(ui, a, s, section_size(), Weight::Bold, WHITE)
}

/// A small choice in a line of choices. The chosen one is filled.
pub fn chip(ui: &mut Ui, key: impl Hash, a: Rect, s: &str, size: f32, on: bool) -> bool {
    let (r, h) = hit(ui, key, a, s);
    let d = press(ui, &r);
    let t = ui.ctx.animate_bool(r.id.with("sel"), on, Tuning::SNAP);
    ui.painter().fill(a.shrink(d), Corner::Capsule, Color::white(0.09 + 0.07 * h).lerp(text_color(), t));
    center(ui, a, s, size, Weight::Semibold, text_color().lerp(ink_color(), t));
    r.clicked()
}

/// A tooltip to the right of `a`. Above it would cover the neighbor in the rail.
pub fn beside(ui: &mut Ui, id: Id, a: Rect, label: &str) {
    let half = (ui.ctx.measure(label, 12., Weight::Medium).x + 22.) * 0.5;
    let mid = vec2(a.right() + 12. + half, a.center().y + 22.);
    tooltip(ui.ctx, id, Rect::from_center_size(mid, Vec2::ZERO), label)
}

/// Corner radius of a square cover. Spotify prints labels into the corners of its own covers,
/// so it has to stay small.
pub fn cover_radius(width: f32) -> f32 {
    if css::spotify() {
        return if width > 90. { 6. } else { 4. };
    }
    (width * 0.05).clamp(6., 20.)
}
/// Colors of a cover that is not there yet.
fn placeholder(fallback: Icon) -> (u32, u32) {
    match fallback {
        Icon::Heart => (0x6439ed, 0xe7beff),
        _ if css::spotify() => (0x333333, 0x282828),
        _ => (0x50496d, 0x211e32),
    }
}
pub fn folder_art(ui: &mut Ui, a: Rect) {
    ui.painter().fill(a, cover_radius(a.width()), Color::white(0.1));
    ui.painter().icon(a.center(), a.width() * 0.44, Icon::Folder, accent_color())
}
pub fn spinner(ui: &mut Ui, mid: Vec2, alpha: f32) {
    let tick = (ui.ctx.time * 12.) as usize;
    let mut p = ui.painter();
    for i in 0..12 {
        let a = i as f32 * std::f32::consts::TAU / 12.;
        let d = vec2(a.sin(), -a.cos());
        p.line(
            mid + d * 9.,
            mid + d * 16.,
            3.5,
            Color::white(alpha * (1. - ((tick + 12 - i) % 12) as f32 * 0.073)),
        )
    }
    ui.ctx.request_repaint_after(Duration::from_millis(75));
}
pub fn sized_spinner(ui: &mut Ui, mid: Vec2, alpha: f32, radius: f32) {
    let tick = (ui.ctx.time * 12.) as usize;
    let mut p = ui.painter();
    for i in 0..12 {
        let a = i as f32 * std::f32::consts::TAU / 12.;
        let d = vec2(a.sin(), -a.cos());
        p.line(
            mid + d * (radius * 0.5625),
            mid + d * radius,
            3.5 * radius / 16.,
            Color::white(alpha * (1. - ((tick + 12 - i) % 12) as f32 * 0.073)),
        )
    }
    ui.ctx.request_repaint_after(Duration::from_millis(75));
}
/// Luma that all but the brightest twentieth of an RGBA picture stays below.
fn brightest(rgba: &[u8]) -> f32 {
    let mut luma: Vec<f32> = rgba.chunks_exact(4).map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
    luma.sort_by(f32::total_cmp);
    luma.get(luma.len() * 19 / 20).copied().unwrap_or(0.)
}
struct ImageEntry {
    id: ImageId,
    bytes: usize,
    avg: u32,
    born: f64,
    seen: u64,
    aspect: f32,
    blur: ImageId,
    light: f32,
    /// Loaded for another artwork quality, and not asked for since.
    old: bool,
}
// Base RGBA surfaces, before GPU mipmaps, which add a third. Keep the memory
// cache small; older covers reload quickly from the on-disk cover cache.
const ART_BUDGET: usize = 64 * 1024 * 1024;
const MAX_ART_IMAGES: usize = 96;
const MAX_PENDING_ART: usize = 16;
/// Covers are kept no larger than this until one is shown larger. A power of two, because older
/// GPUs round textures with mipmaps up to one: 640 pixels take as much memory as 1024.
pub const COVER_PX: u32 = 512;

#[derive(Default)]
pub struct Art {
    images: HashMap<String, ImageEntry>,
    bytes: usize,
    pending: HashSet<String>,
    /// URLs already shown (or loaded from disk) in this session: their
    /// re-insertion must not fade from a placeholder again.
    known: HashSet<u64>,
    /// Pictures that were shown larger than [`COVER_PX`], and are loaded in full since.
    full: HashSet<String>,
    /// When, and whether the server said that there is no such picture.
    failed: HashMap<String, (f64, bool)>,
    wall: Option<ImageId>,
    previous: Option<ImageId>,
    since: f64,
}
fn url_hash(url: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
/// Every address a picture may be loaded under.
fn urls(art: &ImageSet) -> impl Iterator<Item = Cow<'_, str>> {
    art.sources.iter().map(|s| Cow::Borrowed(s.url.as_str())).chain(art.best_url().map(Cow::Owned))
}
impl Art {
    /// The file for a cover whose longer side is `side` points.
    fn source(&self, art: &ImageSet, side: f32, ppp: f32, quality: ArtworkQuality, now: f64) -> Option<String> {
        let px = side * ppp;
        match quality {
            // At least 1, so that a source of unknown size does not pass for the smallest.
            ArtworkQuality::Low => art.pick((px / 2.5).ceil().max(1.) as u32),
            ArtworkQuality::Highest if side > 230. => art
                .best_url()
                .filter(|u| self.failed.get(u).is_none_or(|(t, gone)| !gone && now - t > 60.))
                .or_else(|| art.pick(u32::MAX)),
            ArtworkQuality::Highest if side > 90. => art.pick(u32::MAX),
            // A picture drawn at nearly its own size turns soft, so it has to be a bit larger.
            _ => art.pick((px * 1.3).max(80.) as u32),
        }
    }

    fn reserve(&mut self, url: &str, now: f64, avatar: bool) -> bool {
        !url.is_empty()
            && self.pending.len() < MAX_PENDING_ART + usize::from(avatar)
            && !self.images.contains_key(url)
            && !self.pending.contains(url)
            && self.failed.get(url).is_none_or(|(t, _)| now - t > 60.)
            && self.pending.insert(url.to_owned())
    }

    pub fn preload_avatar(&mut self, ctx: &Context, jobs: &Jobs, art: &ImageSet, quality: ArtworkQuality) {
        // 30 is how large `Desk::me` draws it.
        let url = self.source(art, 30., ctx.pixels_per_point, quality, ctx.time);
        if let Some(url) = url.filter(|url| self.reserve(url, ctx.time, true)) {
            jobs.image(url, true, false);
        }
    }

    fn request(&mut self, ctx: &Context, jobs: &Jobs, url: String) {
        if self.reserve(&url, ctx.time, false) {
            let full = self.full.contains(&url);
            jobs.image(url, false, full);
        }
    }

    /// Image, time it appeared and aspect of a cover whose longer side is `side` points. Until the
    /// right file is there, the largest loaded one stands in. A cover that was already visible in
    /// another size appeared at minus infinity, so it does not fade in again.
    pub(crate) fn picture(&mut self, ctx: &Context, jobs: &Jobs, art: &ImageSet, side: f32, quality: ArtworkQuality) -> Option<(ImageId, f64, f32)> {
        let url = self.source(art, side, ctx.pixels_per_point, quality, ctx.time)?;
        // As in `source`, a picture has to be a bit larger than it is drawn.
        let failed = self.failed.get(&url).is_some_and(|(t, _)| ctx.time - t <= 60.);
        if side * ctx.pixels_per_point * 1.3 > COVER_PX as f32 && !failed && !self.full.contains(&url) && !self.pending.contains(&url) {
            self.full.insert(url.clone());
            if self.images.contains_key(&url) && self.pending.insert(url.clone()) {
                jobs.image(url.clone(), false, true)
            }
        }
        let other = urls(art).filter(|u| *u != url).filter_map(|u| Some((self.images.get(&*u)?.bytes, u))).max_by_key(|x| x.0).map(|x| x.1);
        let shown = other.is_some();
        let e = if let Some(e) = self.images.get_mut(&url) {
            e.old = false;
            // Another source was already on screen (or the morph overlay):
            // swap to the requested one instantly instead of flashing a placeholder.
            if shown {
                e.born = f64::NEG_INFINITY;
            }
            e
        } else {
            // A file that is not listed is large and may be missing: the listed one covers the wait.
            if !shown && art.sources.iter().all(|s| s.url != url) {
                self.request(ctx, jobs, art.pick(u32::MAX)?)
            }
            self.request(ctx, jobs, url);
            let e = self.images.get_mut(&*other?)?;
            e.born = f64::NEG_INFINITY;
            e
        };
        e.seen = ctx.frame;
        Some((e.id, e.born, e.aspect))
    }

    pub fn idle(&self) -> bool {
        self.pending.is_empty()
    }
    pub fn clear(&mut self, ctx: &mut Context) {
        for (_, e) in self.images.drain() {
            ctx.remove_image(e.id);
            ctx.remove_image(e.blur)
        }
        *self = Self::default();
    }
    pub fn trim(&mut self, ctx: &mut Context) {
        loop {
            let full = self.bytes > ART_BUDGET || self.images.len() > MAX_ART_IMAGES;
            let Some(key) = self
                .images
                .iter()
                .filter(|(_, e)| {
                    (full || e.old)
                        && ctx.frame.saturating_sub(e.seen) > 1
                        && Some(e.blur) != self.wall
                        && Some(e.blur) != self.previous
                })
                .min_by_key(|(_, e)| e.seen)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            let e = self.images.remove(&key).unwrap();
            self.bytes -= e.bytes;
            ctx.remove_image(e.id);
            ctx.remove_image(e.blur);
        }
    }
    pub fn insert(
        &mut self,
        ctx: &mut Context,
        u: String,
        data: Result<(u32, u32, Vec<u8>, u32, Vec<u8>), bool>,
    ) {
        self.insert_with(ctx, u, data, false);
    }

    pub fn insert_with(
        &mut self,
        ctx: &mut Context,
        u: String,
        data: Result<(u32, u32, Vec<u8>, u32, Vec<u8>), bool>,
        cached: bool,
    ) {
        self.pending.remove(&u);
        let (w, h, bytes, avg, backdrop) = match data {
            Ok(data) => data,
            Err(gone) => {
                self.full.remove(&u);
                self.failed.retain(|_, (t, gone)| *gone || ctx.time - *t <= 60.);
                self.failed.insert(u, (ctx.time, gone));
                return ctx.request_repaint();
            }
        };
        // Nothing there is blurred, and one pixel stands in for the backdrop.
        let backdrop = if css::spotify() { vec![0; 4] } else { backdrop };
        let size = bytes.len() + backdrop.len();
        self.failed.remove(&u);
        if let Some(e) = self.images.get_mut(&u) {
            // The same picture in full. Its backdrop may be the wallpaper right now, and stays.
            if size > e.bytes {
                let full = ctx.add_image(w, h, bytes);
                ctx.remove_image(std::mem::replace(&mut e.id, full));
                self.bytes += size - e.bytes;
                e.bytes = size;
                e.born = f64::NEG_INFINITY;
                self.trim(ctx);
                ctx.request_repaint()
            }
            return;
        }
        if self.known.len() > 8192 {
            self.known.clear();
        }
        let seen_before = !self.known.insert(url_hash(&u));
        let born = if cached || seen_before {
            f64::NEG_INFINITY
        } else {
            ctx.time
        };
        let light = brightest(&backdrop);
        let edge = (backdrop.len() as f32 / 4.).sqrt() as u32;
        self.bytes += size;
        self.images.insert(
            u,
            ImageEntry {
                bytes: size,
                blur: ctx.add_image(edge, edge, backdrop),
                id: ctx.add_image(w, h, bytes),
                avg,
                born,
                seen: ctx.frame,
                aspect: w as f32 / h as f32,
                light,
                old: false,
            },
        );
        self.trim(ctx);
        ctx.request_repaint()
    }
    /// `light` is the brightest the picture may get behind text, from 0 to 255.
    pub fn wallpaper(&mut self, ctx: &mut Context, art: Option<&ImageSet>, g: ImageId, color: u32, light: f32) {
        let id = art.and_then(|art| {
            urls(art).find_map(|u| {
                self.images.get_mut(&*u).map(|e| {
                    e.seen = ctx.frame;
                    e.blur
                })
            })
        });
        let next = if art.is_none() {
            None
        } else {
            id.or(self.wall)
        };
        if next != self.wall {
            self.previous = self.wall;
            self.wall = next;
            self.since = ctx.time
        }
        let t = if ctx.theme.reduce_motion {
            1.
        } else {
            ((ctx.time - self.since) * 2.1).clamp(0., 1.) as f32
        };
        if t < 1. {
            ctx.request_repaint()
        } else {
            self.previous = None
        }
        let theme = css::active();
        let solid_custom_bg = theme.has_custom_bg()
            && theme.bg_top.map_or(true, |c| c.a >= 0.99)
            && theme.bg_bottom.map_or(true, |c| c.a >= 0.99);
        let wall_alpha = match theme.wallpaper_opacity {
            Some(op) => op.clamp(0., 1.),
            None if solid_custom_bg => 0.,
            None => 1.,
        };
        if theme.has_custom_bg()
            || self.wall.is_none()
            || (self.previous.is_none() && t < 1.)
            || wall_alpha < 0.999
        {
            background(ctx, g, color)
        }
        let s = ctx.screen;
        let mut p = ctx.background();
        let uv = rect(0.03, 0.06, 0.94, 0.88);
        if wall_alpha > 0.001 {
            if let Some(old) = self.previous {
                p.image(
                    s,
                    0.,
                    old,
                    uv,
                    Color::white((if self.wall.is_none() { 1. - t } else { 1. }) * wall_alpha),
                )
            }
            if let Some(new) = self.wall {
                p.image(
                    s,
                    0.,
                    new,
                    uv,
                    Color::white(t * t * (3. - 2. * t) * wall_alpha),
                )
            }
            if self.wall.is_some() || self.previous.is_some() {
                let ov = theme.bg_overlay_opacity.unwrap_or(1.);
                p.gradient(
                    s,
                    0.,
                    Color::hex(0x080714).fade(0.48 * wall_alpha * ov),
                    Color::hex(0x080714).fade(0.75 * wall_alpha * ov),
                    vec2(-0.14, 1.),
                );
                drop(p);
                // Bright covers get a second veil, as strong as grey text needs, that moves with the crossfade.
                let bright = self.images.values().filter(|e| Some(e.blur) == self.wall).map(|e| e.light).fold(0., f32::max);
                let bright = ctx.animate(Id::new("wall-light"), bright, Tuning::SMOOTH);
                let veil = |kept: f32| {
                    Color::hex(0x080714)
                        .fade((1. - light / (bright * kept).max(1.)).clamp(0., 1.) * wall_alpha * ov)
                };
                ctx.background().gradient(s, 0., veil(0.52), veil(0.25), vec2(-0.14, 1.))
            }
        }
    }
    /// Mini player may reuse an image already present in the ordinary cover
    /// cache. A cache miss is deliberately a fallback, not an extra request.
    pub(crate) fn cached_mini_cover(&mut self, ui: &mut Ui, a: Rect, art: &ImageSet) -> bool {
        let Some(source) = art.sources.iter().filter(|s| self.images.contains_key(&s.url))
            .max_by_key(|s| s.width.or(s.height).unwrap_or(0)) else {
            return false;
        };
        let Some(entry) = self.images.get_mut(&source.url) else {
            return false;
        };
        entry.seen = ui.ctx.frame;
        let ratio = entry.aspect.max(0.01);
        let target = (a.width() / a.height().max(1.)).max(0.01);
        let uv = if ratio > target {
            let w = target / ratio;
            rect((1. - w) * 0.5, 0., w, 1.)
        } else {
            let h = ratio / target;
            rect(0., (1. - h) * 0.5, 1., h)
        };
        ui.painter().image(a, 0., entry.id, uv, WHITE);
        true
    }
    pub fn color(&self, art: &ImageSet) -> Option<u32> {
        urls(art).find_map(|u| self.images.get(&*u).map(|i| i.avg))
    }
}
impl Desk {
    /// Covers on screen stay until they have arrived in the new quality.
    pub fn set_artwork(&mut self, ctx: &mut Context, quality: ArtworkQuality) {
        self.extra.artwork = quality;
        self.art.images.values_mut().for_each(|e| e.old = true);
        self.art.trim(ctx);
        self.save();
        ctx.request_repaint()
    }

    pub fn cover(&mut self, ui: &mut Ui, a: Rect, art: &ImageSet, round: bool, fallback: Icon) {
        self.cover_ex(ui, a, art, round, fallback, false, 1., 0.)
    }

    /// Cover art drawn without UV cropping (used for flip/squash transitions)
    /// with an optional darkening shade.
    pub fn cover_squashed(
        &mut self,
        ui: &mut Ui,
        a: Rect,
        art: &ImageSet,
        round: bool,
        fallback: Icon,
        alpha_mul: f32,
        shade: f32,
    ) {
        self.cover_ex(ui, a, art, round, fallback, true, alpha_mul, shade)
    }

    /// Fits the whole image inside `area` preserving its real aspect ratio,
    /// with sharp square corners and no shadow (black letterbox bars show
    /// around it). Used by the artist gallery.
    pub fn cover_plain(&mut self, ui: &mut Ui, area: Rect, art: &ImageSet, fallback: Icon) {
        if !ui.clip.intersects(&area) || area.width() < 2. || area.height() < 2. {
            return;
        }
        let loaded = self.art.picture(ui.ctx, &self.jobs, art, area.width().max(area.height()), self.extra.artwork);
        let alpha = if ui.ctx.theme.reduce_motion {
            1.
        } else {
            loaded.map_or(0., |(_, born, _)| {
                ((ui.ctx.time - born) * 5.5).clamp(0., 1.) as f32
            })
        };
        if loaded.is_some() && alpha < 1. {
            ui.ctx.request_repaint();
        }
        let mut p = ui.painter();
        match loaded {
            Some((id, _, aspect)) => {
                let aspect = aspect.max(0.01);
                let target = area.width() / area.height();
                let size = if aspect > target {
                    vec2(area.width(), area.width() / aspect)
                } else {
                    vec2(area.height() * aspect, area.height())
                };
                let r = Rect::from_center_size(area.center(), size);
                p.image(r, 0., id, rect(0., 0., 1., 1.), WHITE.fade(alpha));
            }
            None => {
                p.icon(
                    area.center(),
                    area.height().min(200.) * 0.4,
                    fallback,
                    WHITE.fade(0.8),
                );
            }
        }
    }

    fn cover_ex(
        &mut self,
        ui: &mut Ui,
        a: Rect,
        art: &ImageSet,
        round: bool,
        fallback: Icon,
        full_uv: bool,
        alpha_mul: f32,
        shade: f32,
    ) {
        if !ui.clip.intersects(&a) || a.width() < 0.5 || a.height() < 0.5 {
            return;
        }
        let corner = if round {
            Corner::Capsule
        } else {
            Corner::Radius(cover_radius(a.width()))
        };
        let big = a.width() > 90.;
        let loaded = self.art.picture(ui.ctx, &self.jobs, art, a.width().max(a.height()), self.extra.artwork);
        let instant = loaded.is_some_and(|(_, born, _)| born == f64::NEG_INFINITY);
        let alpha = (if ui.ctx.theme.reduce_motion || instant {
            1.
        } else {
            loaded.map_or(0., |(_, born, _)| {
                ((ui.ctx.time - born) * 5.5).clamp(0., 1.) as f32
            })
        }) * alpha_mul;
        if loaded.is_some() && alpha < 1. && alpha_mul >= 1. && !instant {
            ui.ctx.request_repaint()
        }
        let mut p = ui.painter();
        if big && shade < 0.05 {
            p.shadow(a, corner, 19., Color::black(0.38))
        }
        if loaded.is_none() || (!instant && alpha < 1.) {
            let (hi, lo) = placeholder(fallback);
            p.gradient(a, corner, Color::hex(hi), Color::hex(lo), vec2(0.65, 1.));
            p.icon(
                a.center(),
                (a.width().min(a.height()) * 0.44).max(4.),
                fallback,
                WHITE.fade((1. - alpha).max(0.)),
            )
        }
        if let Some((id, _, aspect)) = loaded {
            let aspect = aspect.max(0.01);
            let target = (a.width() / a.height().max(1.)).max(0.01);
            let (ux, uy, uw, uh) = if full_uv {
                (0., 0., 1., 1.)
            } else if aspect > target {
                let w = target / aspect;
                ((1. - w) * 0.5, 0., w, 1.)
            } else {
                let h = aspect / target;
                (0., (1. - h) * 0.5, 1., h)
            };
            p.image(
                a,
                corner,
                id,
                rect(ux, uy, uw, uh),
                WHITE.fade(alpha.min(1.)),
            )
        }
        if shade > 0.001 {
            p.fill(a, corner, Color::black(shade));
        }
        if !css::spotify() {
            p.stroke(a, corner, 1., Color::white(0.12))
        }
    }

    /// Floating artwork used by shared-element page transitions. Prefers the
    /// largest already loaded source so the card never flashes its fallback.
    /// `round` goes from 0, a square cover, to 1, a circle.
    pub fn morph_cover(
        &mut self,
        ui: &mut Ui,
        a: Rect,
        art: &ImageSet,
        round: f32,
        fallback: Icon,
        alpha: f32,
    ) {
        if !ui.clip.intersects(&a) || a.width() < 0.5 {
            return;
        }
        let square = cover_radius(a.width());
        let corner = Corner::Circular(square + (a.width() * 0.5 - square) * round);
        let loaded = self.art.picture(ui.ctx, &self.jobs, art, a.width().max(a.height()), self.extra.artwork);
        let mut p = ui.painter();
        if a.width() > 90. {
            p.shadow(a, corner, 19., Color::black(0.38 * alpha));
        }
        if let Some((id, _, aspect)) = loaded {
            let aspect = aspect.max(0.01);
            let target = (a.width() / a.height().max(1.)).max(0.01);
            let (ux, uy, uw, uh) = if aspect > target {
                let w = target / aspect;
                ((1. - w) * 0.5, 0., w, 1.)
            } else {
                let h = aspect / target;
                (0., (1. - h) * 0.5, 1., h)
            };
            p.image(a, corner, id, rect(ux, uy, uw, uh), WHITE.fade(alpha.min(1.)));
        } else {
            let (hi, lo) = placeholder(fallback);
            p.gradient(a, corner, Color::hex(hi), Color::hex(lo), vec2(0.65, 1.));
            p.icon(
                a.center(),
                (a.width().min(a.height()) * 0.44).max(4.),
                fallback,
                WHITE.fade(alpha),
            );
        }
        if !css::spotify() {
            p.stroke(a, corner, 1., Color::white(0.12 * alpha));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_that_do_not_fit_go_to_the_next_line() {
        assert_eq!(flow(&[60., 60., 60.], 4., 188.), [(0., 0), (64., 0), (128., 0)]);
        assert_eq!(flow(&[60., 60., 60.], 4., 187.), [(0., 0), (64., 0), (0., 1)]);
        // One that never fits still gets a line and does not leave an empty one above it.
        assert_eq!(flow(&[300., 60.], 4., 188.), [(0., 0), (0., 1)]);
        assert_eq!(flow(&[], 4., 188.), []);
    }
    #[test]
    fn profile_photo_has_one_extra_slot_and_is_deduplicated() {
        let mut art = Art::default();
        for i in 0..MAX_PENDING_ART {
            assert!(art.reserve(&i.to_string(), 0., false));
        }
        assert!(!art.reserve("cover", 0., false));
        assert!(art.reserve("avatar", 0., true));
        assert!(!art.reserve("other", 0., true));
        art.pending.clear();
        assert!(art.reserve("avatar", 0., true));
        assert!(!art.reserve("avatar", 0., false));
        assert!(!art.reserve("avatar", 0., true));
        let mut ctx = Context::new();
        art.insert(&mut ctx, "avatar".into(), Ok((1, 1, vec![0; 4], 0, vec![0; 80 * 80 * 4])));
        assert!(!art.reserve("avatar", 1., true));
    }

    const ALBUM: &str = "https://i.scdn.co/image/ab67616d0000";
    const HASH: &str = "2c5b24ecfa39523a75c993c4";
    fn listed(sizes: &[(&str, Option<u32>)]) -> ImageSet {
        ImageSet { sources: sizes.iter().map(|(size, width)| ImageSource { url: format!("{ALBUM}{size}{HASH}"), width: *width, height: *width }).collect() }
    }
    fn album() -> ImageSet {
        listed(&[("1e02", Some(300)), ("4851", Some(64)), ("b273", Some(640))])
    }
    fn pixels() -> (u32, u32, Vec<u8>, u32, Vec<u8>) {
        (1, 1, vec![0; 4], 7, vec![0; 80 * 80 * 4])
    }

    #[test]
    fn artwork_source_follows_quality_and_scale() {
        use ArtworkQuality::*;
        let art = Art::default();
        let pick = |set: &ImageSet, side, ppp, q| art.source(set, side, ppp, q, 0.).unwrap()[ALBUM.len()..][..4].to_owned();
        for (side, ppp, low, default, highest) in [
            (38., 1., "4851", "1e02", "1e02"),
            (38., 2., "4851", "1e02", "1e02"),
            (64., 2.5, "4851", "1e02", "1e02"),
            (132., 1., "4851", "1e02", "b273"),
            (168., 1., "1e02", "1e02", "b273"),
            (168., 1.5, "1e02", "b273", "b273"),
            (168., 2., "1e02", "b273", "b273"),
            (230., 1., "1e02", "1e02", "b273"),
            (272., 1., "1e02", "b273", "82c1"),
            (460., 1.5, "1e02", "b273", "82c1"),
            (460., 2., "b273", "b273", "82c1"),
        ] {
            for (q, want) in [(Low, low), (Default, default), (Highest, highest)] {
                assert_eq!(pick(&album(), side, ppp, q), want, "{side} pt at {ppp}, {q:?}");
            }
        }
        // Without a width a source is only taken when there is no other.
        let some = listed(&[("4851", None), ("1e02", Some(300)), ("b273", Some(0))]);
        let none = listed(&[("4851", None), ("b273", None)]);
        for q in ArtworkQuality::ALL {
            assert_eq!(pick(&some, 38., 1., q), "1e02");
            assert_eq!(pick(&some, 200., 1., q), "1e02");
            assert_eq!(pick(&none, 38., 1., q), "b273");
        }
        assert!(art.source(&ImageSet::default(), 38., 1., Highest, 0.).is_none());
    }

    #[test]
    fn cached_or_reloaded_artwork_does_not_fade_from_placeholder() {
        let (mut ctx, mut art) = (Context::new(), Art::default());
        art.insert_with(&mut ctx, "disk".into(), Ok(pixels()), true);
        assert_eq!(art.images["disk"].born, f64::NEG_INFINITY);
        art.insert(&mut ctx, "net".into(), Ok(pixels()));
        assert!(art.images["net"].born.is_finite());
        art.images.remove("net");
        art.insert(&mut ctx, "net".into(), Ok(pixels()));
        assert_eq!(art.images["net"].born, f64::NEG_INFINITY);
        art.clear(&mut ctx);
        assert!(art.known.is_empty());
    }

    #[test]
    fn missing_best_artwork_is_not_asked_for_again() {
        let (mut ctx, mut art, set) = (Context::new(), Art::default(), album());
        let (best, listed) = (set.best_url().unwrap(), set.pick(640).unwrap());
        let source = |art: &Art, now| art.source(&set, 460., 1., ArtworkQuality::Highest, now).unwrap();
        art.insert(&mut ctx, best.clone(), Err(false));
        assert_eq!((source(&art, 1.), source(&art, 61.)), (listed.clone(), best.clone()));
        art.insert(&mut ctx, best.clone(), Err(true));
        ctx.time = 1000.;
        art.insert(&mut ctx, "other".into(), Err(false));
        assert_eq!(source(&art, 1e6), listed);
        // Colour and backdrop find a picture that is only there under its best address.
        assert_eq!(art.color(&set), None);
        art.insert(&mut ctx, best, Ok(pixels()));
        assert_eq!(art.color(&set), Some(7));
    }

    #[tokio::test]
    async fn listed_artwork_covers_the_wait_for_the_best() {
        // No permits, so nothing reaches the network.
        let jobs = Jobs {
            api: ApiClient::new(""),
            user: String::new(),
            tx: mpsc::channel().0,
            limit: Arc::new(tokio::sync::Semaphore::new(0)),
            tracks: Default::default(),
        };
        let (mut ctx, mut art, set) = (Context::new(), Art::default(), album());
        let (small, large, best) = (set.pick(300).unwrap(), set.pick(640).unwrap(), set.best_url().unwrap());
        let highest = ArtworkQuality::Highest;
        assert!(art.picture(&ctx, &jobs, &set, 38., highest).is_none());
        assert_eq!(art.pending, HashSet::from([small.clone()]));
        assert!(art.picture(&ctx, &jobs, &set, 460., highest).is_none());
        assert_eq!(art.pending, HashSet::from([small.clone(), large.clone(), best.clone()]));
        // The first one there fades in, the next takes its place without fading.
        art.insert(&mut ctx, large.clone(), Ok(pixels()));
        assert_eq!(art.picture(&ctx, &jobs, &set, 460., highest).unwrap().0, art.images[&large].id);
        art.insert(&mut ctx, best.clone(), Ok(pixels()));
        let (id, born, _) = art.picture(&ctx, &jobs, &set, 460., highest).unwrap();
        assert_eq!((id, born), (art.images[&best].id, f64::NEG_INFINITY));
        // After a change to Low the old picture stays until the small one is there.
        art.images.values_mut().for_each(|e| e.old = true);
        for _ in 0..3 {
            ctx.frame += 1;
            art.trim(&mut ctx);
            assert!(art.picture(&ctx, &jobs, &set, 38., ArtworkQuality::Low).is_some());
        }
        let low = set.pick(1).unwrap();
        art.insert(&mut ctx, low.clone(), Ok(pixels()));
        for _ in 0..3 {
            ctx.frame += 1;
            art.trim(&mut ctx);
            assert_eq!(art.picture(&ctx, &jobs, &set, 38., ArtworkQuality::Low).unwrap().0, art.images[&low].id);
        }
        assert_eq!(art.images.len(), 1);
    }

    #[test]
    fn artwork_of_another_quality_goes_once_it_is_out_of_sight() {
        let (mut ctx, mut art) = (Context::new(), Art::default());
        ctx.frame = 5;
        for key in ["visible", "scrolled away"] {
            art.insert(&mut ctx, key.into(), Ok(pixels()));
        }
        art.images.values_mut().for_each(|e| e.old = true);
        art.images.get_mut("scrolled away").unwrap().seen = 2;
        art.trim(&mut ctx);
        assert_eq!(art.images.keys().collect::<Vec<_>>(), ["visible"]);
        ctx.frame += 2;
        art.trim(&mut ctx);
        assert!(art.images.is_empty() && art.bytes == 0);
    }

    #[tokio::test]
    async fn a_cover_is_loaded_in_full_once_it_is_shown_large() {
        let jobs = Jobs { api: ApiClient::new(""), user: String::new(), tx: mpsc::channel().0, limit: Arc::new(tokio::sync::Semaphore::new(0)), tracks: Default::default() };
        let (mut ctx, mut art, set) = (Context::new(), Art::default(), listed(&[("b273", Some(640))]));
        let url = set.pick(640).unwrap();
        let (quality, side) = (ArtworkQuality::Default, COVER_PX as f32);
        let picture = |px: usize| (px as u32, px as u32, vec![0; px * px * 4], 7, vec![0; 80 * 80 * 4]);
        assert!(art.picture(&ctx, &jobs, &set, 200., quality).is_none());
        art.insert(&mut ctx, url.clone(), Ok(picture(8)));
        assert!(art.picture(&ctx, &jobs, &set, 200., quality).is_some() && art.pending.is_empty());
        let small = art.picture(&ctx, &jobs, &set, side, quality).unwrap().0;
        assert_eq!(art.pending, HashSet::from([url.clone()]), "the small one is shown while the large one loads");
        art.insert(&mut ctx, url.clone(), Ok(picture(16)));
        let (large, born, _) = art.picture(&ctx, &jobs, &set, side, quality).unwrap();
        assert!(large != small && born == f64::NEG_INFINITY && art.pending.is_empty(), "it takes over without fading, and only once");
        assert_eq!((art.images.len(), art.bytes), (1, 16 * 16 * 4 + 80 * 80 * 4));
        // Shown large while the small one was still on its way: asked for again once that is there.
        let mut art = Art::default();
        assert!(art.picture(&ctx, &jobs, &set, 200., quality).is_none() && art.picture(&ctx, &jobs, &set, side, quality).is_none());
        art.insert(&mut ctx, url.clone(), Ok(picture(8)));
        art.picture(&ctx, &jobs, &set, side, quality);
        assert_eq!(art.pending, HashSet::from([url.clone()]));
        // A failure leaves the small one, and another try for later.
        art.insert(&mut ctx, url.clone(), Err(false));
        assert!(art.picture(&ctx, &jobs, &set, side, quality).is_some() && art.pending.is_empty());
        ctx.time += 61.;
        art.picture(&ctx, &jobs, &set, side, quality);
        assert_eq!(art.pending, HashSet::from([url]));
    }

    #[test]
    fn artwork_trim_keeps_visible_and_wallpaper() {
        let mut ctx = Context::new();
        let mut art = Art::default();
        for key in ["wall", "old", "visible"] {
            let image = (1, 1, vec![0; 4], 0, vec![0; 80 * 80 * 4]);
            art.insert(&mut ctx, key.into(), Ok(image));
        }
        art.wall = Some(art.images["wall"].blur);
        ctx.frame += 3;
        art.images.get_mut("visible").unwrap().seen = ctx.frame - 1;
        art.images.get_mut("old").unwrap().bytes += ART_BUDGET;
        art.bytes += ART_BUDGET;
        art.trim(&mut ctx);
        assert_eq!(art.images.len(), 2);
        assert!(!art.images.contains_key("old"));
        assert_eq!(art.bytes, (4 + 80 * 80 * 4) * 2);
        art.clear(&mut ctx);
        assert_eq!(art.bytes, 0);
        assert!(art.images.is_empty() && art.wall.is_none());
    }

    #[test]
    fn brightness_ignores_a_few_bright_pixels() {
        let mut rgba = vec![40u8; 100 * 4];
        rgba[..4 * 4].fill(255);
        assert!((brightest(&rgba) - 40.).abs() < 0.5);
        rgba[..10 * 4].fill(255);
        assert!(brightest(&rgba) > 250.);
        assert_eq!(brightest(&[]), 0.);
    }

    #[test]
    fn parses_bio_links_paragraphs_and_entities() {
        let html = "Hello &#34;world&#34;.\n\nWith <a href=\"spotify:artist:a1\" data-name=\"A\">Artist One</a> and more.\n\nEnd.";
        let blocks = parse_bio_blocks(html);
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0][0].0, "Hello \"world\".");
        assert_eq!(blocks[1].len(), 3);
        assert_eq!(blocks[1][0].0, "With ");
        assert_eq!(
            blocks[1][1],
            (
                "Artist One".to_string(),
                Some("spotify:artist:a1".to_string())
            )
        );
        assert_eq!(blocks[1][2].0, " and more.");
        assert_eq!(blocks[2][0].0, "End.");
    }
}
