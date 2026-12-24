//! The big player, and what the inspector says about the song and the devices.
use super::*;
use changes::Change;
use menus::Menu;
use std::sync::atomic::Ordering;
/// Height of the title and controls next to the big cover.
const DECK: f32 = 256.;
#[derive(Default)]
pub struct Stage {
    /// 1 shows the lyrics next to the cover.
    pub mode: usize,
    /// Direction the listener skipped in, until the next track arrives.
    requested: i8,
}
pub(crate) fn phase(time: f64, start: f64, duration: f64) -> f32 {
    let x = ((time - start) / duration).clamp(0., 1.) as f32;
    1. - (1. - x).powi(3) * (1. + 3. * x)
}
fn device_icon(kind: connect::DeviceKind) -> Icon {
    use connect::DeviceKind as K;
    match kind {
        K::Computer | K::Chromebook | K::Observer => Icon::Desktop,
        K::Phone | K::Tablet | K::Smartwatch => Icon::Smartphone,
        K::Tv | K::CastVideo | K::CastAudio | K::Stb => Icon::Cast,
        K::Speaker | K::Avr | K::AudioDongle | K::HomeThing => Icon::Volume,
        K::GameConsole => Icon::Grid,
        K::Automobile | K::CarThing => Icon::PointerArrow,
        _ => Icon::Devices,
    }
}
fn draw_connect_active(
    ui: &mut Ui,
    card: Rect,
    dev: &connect::DeviceView,
    alpha: f32,
    dy: f32,
) {
    if alpha <= 0.002 {
        return;
    }
    let old = ui.opacity;
    ui.opacity = old * alpha;
    ui.painter().icon(
        vec2(card.left() + 34., card.center().y + dy),
        34.,
        device_icon(dev.kind),
        accent_color(),
    );
    let tx = card.left() + 68.;
    let tw = (card.right() - tx - 16.).max(60.);
    text(
        ui,
        rect(tx, card.top() + 16. + dy, tw, 24.),
        &ellipsize(&dev.name, 30),
        18.,
        Weight::Bold,
        accent_color(),
    );
    text(
        ui,
        rect(tx, card.top() + 41. + dy, tw, 20.),
        &ellipsize(&dev.subtitle(), 42),
        13.,
        Weight::Medium,
        accent_color().lerp(MUTED, 0.45),
    );
    ui.opacity = old;
}
impl Desk {
    pub fn skip(&mut self, step: i8) {
        self.v.stage.requested = step;
        if let Some(id) = self.remote_target().map(str::to_owned) {
            self.v.remote_ab.clear();
            self.connect.skip(&id, step);
        } else if step < 0 {
            self.player.previous()
        } else {
            self.player.next()
        }
    }
    pub fn show_mode(&mut self, mode: usize) {
        self.v.stage.mode = mode;
        if self.v.pane == Pane::Lyrics {
            self.v.pane = Pane::None
        }
    }
    pub fn track_transition(&mut self, ctx: &Context, next: &PlayerState) {
        if let Some(media) = &self.media {
            let step = media.direction.swap(0, Ordering::Relaxed);
            if step != 0 {
                self.v.stage.requested = step
            }
        }
        if self.audio.now_playing.as_ref().map(|t| &t.uri)
            != next.now_playing.as_ref().map(|t| &t.uri)
        {
            let sign = if self.v.stage.requested < 0 { -1. } else { 1. };
            self.v.stage.requested = 0;
            self.v.bar_old = self.audio.now_playing.clone();
            self.v.bar_sign = sign;
            self.v.bar_since = ctx.time;
            self.v.seek = None
        } else if self.audio.position_ms > 2000 && next.position_ms < 500 {
            self.v.stage.requested = 0
        }
    }
    pub fn devices(&mut self, ui: &mut Ui) {
        let a = row(ui, 54.);
        surface(ui, a, 16., 0.);
        ui.painter().icon(
            vec2(a.left() + 25., a.center().y),
            23.,
            Icon::Devices,
            accent_color(),
        );
        text(
            ui,
            sub(a, 47., 0., a.width() - 96., 54.),
            tr("This computer"),
            16.,
            Weight::Bold,
            WHITE,
        );
        if icon(
            ui,
            "refresh-outputs",
            sub(a, a.width() - 45., 8., 38., 38.),
            Icon::Repeat,
            tr("Refresh outputs"),
            false,
        ) {
            self.v.outputs = None;
            self.jobs.outputs()
        }
        let Some(devices) = &self.v.outputs else {
            spinner(ui, ui.available().center(), 1.);
            return;
        };
        if self
            .extra
            .output
            .as_ref()
            .is_some_and(|id| !devices.iter().any(|(d, _)| d == id))
        {
            para(ui, tr("Output unavailable. Choose a connected device."))
        }
        let mut change = None;
        ScrollArea::new()
            .id("outputs")
            .fade(6., 20.)
            .show(ui, |ui| {
                for (id, name) in std::iter::once((None, tr("System default")))
                    .chain(devices.iter().map(|(d, name)| (Some(d), name.as_str())))
                {
                    let b = row(ui, 54.);
                    let on = self.extra.output.as_ref() == id;
                    let (r, h) = hit(ui, id, b, name);
                    ui.painter()
                        .fill(b, 14., Color::white(if on { 0.12 } else { 0.07 * h }));
                    text(
                        ui,
                        sub(b, 11., 0., b.width() - 50., 54.),
                        name,
                        14.,
                        Weight::Semibold,
                        if on { accent_color() } else { WHITE },
                    );
                    if on {
                        ui.painter().icon(
                            vec2(b.right() - 21., b.center().y),
                            20.,
                            Icon::Check,
                            accent_color(),
                        )
                    }
                    if r.hovered {
                        tooltip(ui.ctx, r.id, b, name)
                    }
                    if r.clicked() && !on {
                        change = Some(id.cloned());
                    }
                }
            });
        if let Some(output) = change {
            self.extra.switch_eq_output(output);
            self.v.eq = Default::default();
            self.player.equalizer().configure(self.extra.eq_config());
            self.player
                .send(PlayerCommand::SetOutput(self.extra.output.clone()));
            self.save();
        }
    }
    pub fn connect_pane(&mut self, ui: &mut Ui) {
        let snap = self.v.connect.clone();
        if self.extra.no_connect || !snap.enabled {
            if state(ui, Icon::Devices, tr("Connect is off"), tr("Plays here, controlled from anywhere"), Some((tr("Turn on Connect"), Icon::Devices))) {
                self.extra.no_connect = false;
                self.connect.enable(true);
                self.save();
            }
            return;
        }
        let Some(cluster) = snap.cluster.clone() else {
            let a = row(ui, 170.);
            spinner(ui, a.center(), 1.);
            center(
                ui,
                sub(a, 0., 96., a.width(), 24.),
                if snap.status.is_empty() {
                    tr("Connecting…")
                } else {
                    tr(&snap.status)
                },
                14.,
                Weight::Medium,
                MUTED,
            );
            let b = row(ui, 42.);
            if !snap.connected
                && pill(
                    ui,
                    "connect-retry",
                    Rect::from_center_size(b.center(), vec2(126., 36.)),
                    tr("Try again"),
                    Some(Icon::Repeat),
                    false,
                )
            {
                self.connect.refresh();
            }
            return;
        };
        let connected = snap.connected;
        let local_id = snap.local_id.clone();
        let active = cluster
            .active()
            .cloned()
            .or_else(|| cluster.device(&local_id).cloned())
            .or_else(|| {
                Some(connect::DeviceView {
                    id: local_id.clone(),
                    name: "Koldify".into(),
                    kind: connect::DeviceKind::Computer,
                    is_self: true,
                    can_play: true,
                    ..Default::default()
                })
            });
        let active_id = active.as_ref().map(|d| d.id.as_str()).unwrap_or_default();
        if self
            .v
            .connect_active
            .as_ref()
            .map(|d| d.id.as_str())
            != Some(active_id)
        {
            self.v.connect_prev_active = self.v.connect_active.take();
            if self.v.connect_prev_active.is_some() {
                self.v.connect_switch_at = ui.ctx.time;
            }
            self.v.connect_active = active.clone();
        } else {
            self.v.connect_active = active.clone();
        }
        let swap = phase(ui.ctx.time, self.v.connect_switch_at, 0.36);
        if swap < 1. {
            ui.ctx.request_repaint();
        }
        let prev_active = if swap < 1. {
            self.v.connect_prev_active.clone()
        } else {
            self.v.connect_prev_active = None;
            None
        };
        let body = ui.available();
        let footer_h = 32.;
        let footer_bottom = 6.;
        let content_h = (body.height() - footer_h - footer_bottom).max(120.);
        let mut transfer: Option<(String, String, bool)> = None;
        let mut open_help = false;
        let content_rect = ui.allocate(vec2(body.width(), content_h));
        ui.in_rect("connect-body", content_rect, |ui| {
            ScrollArea::new()
                .id("connect-scroll")
                .height(content_h)
                .fade(6., 18.)
                .show(ui, |ui| {
                    ui.spacing = 8.;
                    if !connected {
                        let b = row(ui, 30.);
                        surface(ui, b, 12., 0.12);
                        spinner(ui, vec2(b.left() + 19., b.center().y), 0.9);
                        text(
                            ui,
                            sub(b, 40., 0., b.width() - 48., 30.),
                            if snap.status.is_empty() {
                                tr("Reconnecting to Connect…")
                            } else {
                                tr(&snap.status)
                            },
                            12.5,
                            Weight::Medium,
                            MUTED,
                        );
                    }
                    if let Some(dev) = &active {
                        let card = row(ui, 78.);
                        surface(ui, card, 20., 0.18);
                        ui.painter().fill(card, 20., accent_color().fade(0.10));
                        ui.painter().stroke(card, 20., 1., accent_color().fade(0.36));
                        if let Some(prev) = &prev_active {
                            if swap < 1. {
                                draw_connect_active(ui, card, prev, 1. - swap, -4. * swap);
                            }
                        }
                        draw_connect_active(ui, card, dev, swap, (1. - swap) * 6.);
                    }
                    let others: Vec<connect::DeviceView> = cluster
                        .devices
                        .iter()
                        .filter(|d| active.as_ref().is_none_or(|a| a.id != d.id))
                        .cloned()
                        .collect();
                    if !others.is_empty() {
                        ui.space(4.);
                        let h = row(ui, 24.);
                        text(
                            ui,
                            sub(h, 4., 0., h.width() - 8., 24.),
                            tr("DEVICES"),
                            11.5,
                            Weight::Bold,
                            FAINT,
                        );
                        for dev in others {
                            let b = row(ui, 58.);
                            let pending = self
                                .v
                                .connect_pending
                                .as_ref()
                                .is_some_and(|(id, _)| id == &dev.id);
                            let available =
                                connected && dev.can_play && !dev.is_offline && dev.can_transfer;
                            let anim_id = ui.make_id(("connect-row", &dev.id));
                            let sel = ui
                                .ctx
                                .animate_bool(
                                    anim_id.with("sel"),
                                    pending,
                                    Tuning::new(0.34, 0.88),
                                )
                                .clamp(0., 1.);
                            let spin = ui
                                .ctx
                                .animate_bool(anim_id.with("spin"), pending, Tuning::SMOOTH)
                                .clamp(0., 1.);
                            let (r, h) =
                                hit(ui, ("connect-device", &dev.id), b, &dev.name);
                            let hv = if available { h } else { h * 0.35 };
                            ui.painter().fill(
                                b,
                                15.,
                                Color::white(0.075 * hv).lerp(accent_color().fade(0.19), sel),
                            );
                            if hv > 0.1 || sel > 0.01 {
                                ui.painter().stroke(
                                    b,
                                    15.,
                                    1.,
                                    Color::white(0.08 * hv).lerp(accent_color().fade(0.42), sel),
                                );
                            }
                            let base_icon = if dev.is_offline {
                                FAINT
                            } else {
                                muted_color().lerp(WHITE, hv)
                            };
                            ui.painter().icon(
                                vec2(b.left() + 33., b.center().y),
                                28.,
                                device_icon(dev.kind),
                                base_icon.lerp(accent_color(), sel),
                            );
                            text(
                                ui,
                                sub(b, 64., 5., b.width() - 120., 24.),
                                &dev.name,
                                15.5,
                                Weight::Semibold,
                                (if dev.is_offline { MUTED } else { WHITE }).lerp(accent_color(), sel),
                            );
                            text(
                                ui,
                                sub(b, 64., 29., b.width() - 120., 20.),
                                &dev.subtitle(),
                                12.5,
                                Weight::Regular,
                                muted_color().lerp(accent_color(), sel * 0.75),
                            );
                            if spin > 0.01 {
                                spinner(ui, vec2(b.right() - 28., b.center().y), 0.9 * spin);
                            }
                            if spin < 0.99 {
                                let old = ui.opacity;
                                ui.opacity = old * (1. - spin);
                                if dev.is_offline {
                                    center(
                                        ui,
                                        sub(b, b.width() - 86., 0., 74., 58.),
                                        tr("Offline"),
                                        12.,
                                        Weight::Medium,
                                        FAINT,
                                    );
                                } else if available && hv > 0.05 {
                                    ui.painter().icon(
                                        vec2(b.right() - 22., b.center().y),
                                        16.,
                                        Icon::ChevronRight,
                                        muted_color().lerp(WHITE, hv),
                                    );
                                }
                                ui.opacity = old;
                            }
                            if r.clicked() && !pending {
                                if !connected {
                                    ui.ctx.toast(Some(Icon::Warning), tr("Spotify Connect is offline."));
                                } else if dev.is_offline || !available {
                                    ui.ctx.toast(
                                        Some(Icon::Info),
                                        tr("This device can't receive playback."),
                                    );
                                } else if cluster.active_device_id.is_empty() {
                                    ui.ctx.toast(
                                        Some(Icon::Info),
                                        tr("There is no active playback to transfer."),
                                    );
                                } else {
                                    let paused = if cluster.active_device_id == local_id {
                                        self.local.paused || !self.local.is_playing()
                                    } else {
                                        cluster.player.is_paused
                                            || !cluster.player.is_active_playing()
                                    };
                                    transfer = Some((
                                        cluster.active_device_id.clone(),
                                        dev.id.clone(),
                                        paused,
                                    ));
                                }
                            }
                        }
                    }
                });
        });
        let f = rect(
            body.left(),
            body.bottom() - footer_bottom - footer_h,
            body.width(),
            footer_h,
        );
        let (r, h) = hit(ui, "connect-help", f, tr("Don't see your device?"));
        let c = muted_color().lerp(WHITE, h);
        text(
            ui,
            sub(f, 4., 0., f.width() - 34., footer_h),
            tr("Don't see your device?"),
            13.,
            Weight::Medium,
            c,
        );
        ui.painter().icon(
            vec2(f.right() - 13., f.center().y),
            16.,
            Icon::Link,
            c,
        );
        if r.clicked() {
            open_help = true;
        }
        if open_help {
            ui.ctx
                .host_commands
                .push(rust_glass::context::HostCommand::OpenUrl(
                    "https://support.spotify.com/us/article/spotify-connect/".into(),
                ));
        }
        if let Some((from, to, paused)) = transfer {
            self.connect_transfer(ui.ctx, &from, &to, paused);
        }
    }
    /// The big player: cover with its title and controls right beside it. Mode 1 adds the lyrics.
    pub fn stage(&mut self, ctx: &mut Context, area: Rect, t: f32) {
        let playing = self.audio.now_playing.clone();
        let words = self.v.stage.mode == 1 && playing.is_some();
        region(ctx, "stage", area.translate(vec2(0., 12. * (1. - t))), |ui| {
            ui.opacity = t;
            let a = ui.available();
            if icon(ui, "down", sub(a, 0., 0., 40., 40.), Icon::ChevronDown, tr("Close player"), false) {
                self.v.expanded = false;
                self.v.fullscreen = false
            }
            let (label, uri) = (self.audio.context_label.clone(), self.audio.context_uri.clone());
            if !label.is_empty() && link_text_ex(ui, "from", sub(a, 48., 0., a.width() - 96., 40.), &self.source_line(), 14., Weight::Medium, MUTED).0 && !uri.is_empty() {
                self.v.expanded = false;
                self.open(ui.ctx, &uri)
            }
            let b = Rect { min: a.min + vec2(0., 52.), max: a.max - vec2(0., 12.) };
            let (w, h) = (b.width(), b.height());
            let gap = if w < 760. { 28. } else { 48. };
            if words && w < 560. {
                // No room for both: the words take the place of the cover.
                let deck = w.min(480.);
                self.deck(ui, sub(b, (w - deck) * 0.5, h - DECK, deck, DECK));
                if let Some(t) = &playing {
                    self.verse(ui, sub(b, 0., 0., w, h - DECK - 16.), t, self.audio.position_ms, false, false)
                }
            } else if words || w < 560. {
                let col = if words { (w * 0.36).clamp(256., 400.) } else { w };
                let z = col.min(h - DECK - 24.).max(80.);
                let top = (h - z - 24. - DECK) * 0.5;
                self.stage_art(ui, sub(b, if words { 0. } else { (col - z) * 0.5 }, top, z, z));
                self.deck(ui, sub(b, 0., top + z + 8., col, DECK));
                if let (Some(t), true) = (&playing, words) {
                    self.verse(ui, sub(b, col + gap, 0., w - col - gap, h), t, self.audio.position_ms, w >= 760., false)
                }
            } else {
                let z = (w * 0.46).min(h - 24.).min(640.);
                let deck = (w - z - gap).min(440.);
                let x = (w - z - gap - deck) * 0.5;
                self.stage_art(ui, sub(b, x, (h - z) * 0.5, z, z));
                // Most titles take one of the two lines, so the middle of the deck lies lower.
                self.deck(ui, sub(b, x + z + gap, (h - DECK) * 0.5 - 16., deck, DECK))
            }
        });
    }
    /// The Canvas of the current track when it has one and it is wanted, otherwise its cover.
    pub fn now_art(&mut self, ui: &mut Ui, a: Rect) {
        let video = self.extra.canvas && !self.movie.frames.is_empty() && self.audio.now_playing.as_ref().is_some_and(|t| t.uri == self.movie.uri);
        if video {
            let clip = Rect::from_center_size(a.center(), vec2(a.height() * worker::VW as f32 / worker::VH as f32, a.height()));
            ui.painter().shadow(clip, 30., 25., Color::black(0.48));
            self.movie.draw(ui, clip, self.audio.is_playing())
        } else {
            self.now_cover(ui, a)
        }
    }
    /// The artwork of the big player: a press plays or pauses.
    fn stage_art(&mut self, ui: &mut Ui, a: Rect) {
        self.now_art(ui, a);
        let r = hit(ui, "art", a, if self.audio.is_playing() { tr("Pause") } else { tr("Play") }).0;
        if r.clicked() {
            self.toggle()
        } else if r.secondary_clicked {
            self.song_menu(ui.ctx)
        }
    }
    /// Title, artists, seek line, transport and tools, `DECK` high.
    fn deck(&mut self, ui: &mut Ui, a: Rect) {
        let w = a.width();
        let song = self.audio.now_playing.clone();
        let name = song.as_ref().map_or(tr("Nothing playing"), |t| {
            if t.title.is_empty() {
                tr("Untitled")
            } else {
                item_title(&t.uri, &t.title)
            }
        });
        let l = clamp(ui, name, if w < 360. { 22. } else { 28. }, Weight::Bold, w - 48., 2);
        // The title grows upwards, so everything under it stays put.
        ui.painter().text(vec2(a.left(), (a.top() + 72. - l.size.y).round()), &l, WHITE);
        let low = sub(a, 0., 76., w, 24.);
        if let Some(t) = &song {
            let about = sub(a, 0., 0., w, 100.);
            self.v.right_targets.push((about, Menu::track(t.clone(), None)));
            let low = if t.explicit {
                explicit_badge(ui, sub(low, 0., 0., 17., low.height()));
                sub(low, 24., 0., (low.width() - 24.).max(0.), low.height())
            } else {
                low
            };
            let menu = self.artist_line(ui, ui.make_id("stage-by"), low, t, 16.);
            if !menu
                && ui.ctx.input.secondary_clicked
                && ui.ctx.input.pointer.is_some_and(|p| about.contains(p))
                && !self.updater.visible()
                && self.v.artist_modal.is_none()
                && self.v.credits.is_none()
                && !self.dj.open
                && self.v.menu.is_none()
            {
                self.song_menu(ui.ctx)
            }
            self.heart(ui, "stage-like", sub(a, w - 38., 36., 38., 38.), t, 1.)
        } else {
            text(ui, low, tr("Press play for Liked Songs"), 16., Weight::Regular, MUTED)
        }
        if song.as_ref().is_some_and(|t| t.narration.is_some()) {
            self.v.seek = None;
        } else {
            self.progress(ui, sub(a, -4., 112., w + 8., 32.));
        }
        self.transport(ui, vec2(a.center().x, a.top() + 176.), if w < 300. { 0.9 } else { 1.1 });
        let y = 220.;
        self.volume(ui, sub(a, -6., y + 1., (w - 128.).min(170.), 34.));
        let words = self.v.stage.mode == 1;
        if icon(ui, "stage-words", sub(a, w - 108., y, 36., 36.), Icon::Lyrics, tr("Lyrics"), words) {
            self.show_mode(if words { 0 } else { 1 })
        }
        if icon(ui, "stage-next", sub(a, w - 72., y, 36., 36.), Icon::MusicQueue, tr("Queue"), self.v.pane == Pane::Queue) {
            self.flip(Pane::Queue)
        }
        self.more_button(ui, sub(a, w - 36., y, 36., 36.), true)
    }
    /// Everything about the current song: its cover, the people behind it, what comes next.
    pub fn details(&mut self, ui: &mut Ui) {
        let Some(song) = self.audio.now_playing.clone() else {
            state(ui, Icon::Music, tr("Nothing playing"), tr("Details appear when a song plays"), None);
            return;
        };
        let lead = song.artists.iter().find(|a| a.uri.starts_with("spotify:artist:")).map(|a| Route::item(&a.uri));
        if let Some(r) = &lead {
            self.ensure(r)
        }
        ScrollArea::new().id("about").fade(8., 22.).show(ui, |ui| {
            ui.spacing = 0.;
            let w = ui.available_width();
            let a = row(ui, w);
            self.now_art(ui, a);
            if hit(ui, "show", a, tr("Expand player")).0.clicked() {
                self.expand_player()
            }
            ui.space(16.);
            let l = clamp(ui, if song.title.is_empty() { tr("Untitled") } else { &song.title }, 20., Weight::Bold, w - 40., 2);
            let a = row(ui, l.size.y);
            ui.painter().text(a.min, &l, WHITE);
            self.heart(ui, "like", sub(a, w - 34., a.height() * 0.5 - 17., 34., 34.), &song, 1.);
            let a = row(ui, 24.);
            let a = if song.explicit {
                explicit_badge(ui, sub(a, 0., 0., 17., a.height()));
                sub(a, 24., 0., (a.width() - 24.).max(0.), a.height())
            } else {
                a
            };
            self.artist_line(ui, ui.make_id("by"), a, &song, 14.);
            if let Some(Page::Artist(p)) = lead.and_then(|r| self.pages.get(&r).cloned()).as_deref() {
                self.about(ui, p)
            }
            if song.artists.len() > 1 || song.uri.starts_with("spotify:track:") {
                ui.space(24.);
                self.people(ui, &song)
            }
            if let Some(item) = self.audio.upcoming.first().cloned() {
                ui.space(24.);
                section_title(ui, tr("Next"));
                ui.space(4.);
                let b = row(ui, 56.);
                let (r, h) = hit(ui, "next", b, &item.track.title);
                ui.painter().fill(b, 12., Color::white(0.08 * h));
                self.cover(ui, sub(b, 4., 4., 48., 48.), &item.track.art, false, Icon::Music);
                text(ui, sub(b, 64., 7., w - 72., 22.), &item.track.title, 14., Weight::Semibold, WHITE);
                let artist_x = if item.track.explicit {
                    64. + explicit_badge(ui, sub(b, 64., 29., 17., 18.))
                } else {
                    64.
                };
                text(ui, sub(b, artist_x, 29., (w - artist_x - 8.).max(10.), 18.), i18n::label(&item.track.artist_names), 13.5, Weight::Regular, MUTED);
                if r.clicked() {
                    self.play_next_up(ui.ctx, 0)
                }
            }
            ui.space(12.)
        })
    }
    fn about(&mut self, ui: &mut Ui, p: &ArtistPage) {
        ui.space(24.);
        section_title(ui, tr("About the artist"));
        ui.space(8.);
        let w = ui.available_width();
        let b = row(ui, 56.);
        let pic = sub(b, 0., 0., 56., 56.);
        self.cover(ui, pic, &p.art, true, Icon::User);
        let on = self.saved(&p.uri);
        let label = if on { tr("Following") } else { tr("Follow") };
        let follow = ui.ctx.measure(label, 13., Weight::Semibold).x + 26.;
        let name = sub(b, 68., 5., w - 76. - follow, 22.);
        let (open, menu) = link_text_ex(ui, "artist", name, &p.name, 16., Weight::Semibold, WHITE);
        if open {
            self.v.expanded = false;
            self.open(ui.ctx, &p.uri)
        } else if menu {
            self.popup(ui.ctx, Menu::artist(ArtistRef { uri: p.uri.clone(), name: p.name.clone() }))
        }
        let listeners = tf("{count} monthly listeners", &[("count", &format_count(p.monthly_listeners))]);
        text(ui, sub(b, 68., 33., w - 68., 18.), &listeners, 12.5, Weight::Regular, MUTED);
        if chip(ui, "follow", sub(b, w - follow, 1., follow, 30.), label, 13., false) {
            let item = LibraryItem { name: p.name.clone(), uri: p.uri.clone(), kind: LibraryKind::Artist, art: p.art.clone(), ..Default::default() };
            self.change(ui.ctx, Change::Save(item, !on))
        }
        let bio = strip_html(&p.bio);
        if !bio.is_empty() {
            ui.space(10.);
            let l = clamp(ui, &bio, 13.5, Weight::Regular, w, 4);
            let a = row(ui, l.size.y);
            ui.painter().text(a.min, &l, MUTED)
        }
        let a = row(ui, 26.);
        if link_text_ex(ui, "read", a, tr("Read more"), 13., Weight::Semibold, WHITE).0 {
            self.open_artist_modal(&p.uri, ui.ctx.time)
        }
    }
    pub fn people(&mut self, ui: &mut Ui, song: &Track) {
        let a = row(ui, 32.);
        text(ui, a, tr("Credits"), if css::spotify() { 16. } else { section_size() }, Weight::Bold, WHITE);
        for (n, a) in song.artists.iter().enumerate() {
            let b = row(ui, 44.);
            let name = sub(b, 0., 4., b.width(), 20.);
            if a.uri.is_empty() {
                text(ui, name, &a.name, 14., Weight::Semibold, WHITE)
            } else {
                let (open, menu) = link_text_ex(ui, ("credit", n), name, &a.name, 14., Weight::Semibold, WHITE);
                if open {
                    self.v.expanded = false;
                    self.open(ui.ctx, &a.uri)
                } else if menu {
                    self.popup(ui.ctx, Menu::artist(a.clone()))
                }
            }
            text(ui, sub(b, 0., 24., b.width(), 18.), if n == 0 { tr("Main artist") } else { tr("Featured artist") }, 12.5, Weight::Regular, MUTED)
        }
        if song.uri.starts_with("spotify:track:") {
            let a = row(ui, 26.);
            if link_text_ex(ui, "all-credits", a, tr("All credits"), 13., Weight::Semibold, WHITE).0 {
                self.open_credits(ui.ctx, song.clone())
            }
        }
    }
}
