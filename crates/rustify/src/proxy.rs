//! The form for the proxy, in Settings and on the sign-in screen.
use super::*;
use rustify_core::proxy::{current, set, ProxyMode, ProxySettings};

/// Edits a copy, so a half-typed address is never used.
pub struct Form {
    draft: ProxySettings,
    port: String,
    /// Whether one of the fields had the keyboard when they were last drawn.
    pub typing: bool,
}
impl Default for Form {
    fn default() -> Self {
        let draft = current();
        let port = if draft.port == 0 { String::new() } else { draft.port.to_string() };
        Self { draft, port, typing: false }
    }
}
impl Form {
    pub fn mode(&mut self, ui: &mut Ui, a: Rect) {
        let mut mode = self.draft.mode as usize;
        let labels = ProxyMode::ALL.map(|m| tr(m.label()));
        ui.in_rect("proxy-type", a, |ui| ComboBox::new(&mut mode, &labels).width(a.width()).show(ui));
        self.draft.mode = ProxyMode::ALL[mode];
    }
    pub fn fields(&mut self, ui: &mut Ui) {
        let mode = self.draft.mode;
        let mut focused = false;
        let mut field = |ui: &mut Ui, key: &str, a: Rect, edit: TextEdit| focused |= ui.in_rect(key, a, |ui| ui.add(edit.width(a.width())).focused);
        if mode.is_manual() {
            let a = row(ui, 36.);
            let w = a.width();
            field(ui, "proxy-host", sub(a, 0., 0., w - 118., 36.), TextEdit::new(&mut self.draft.host).hint(tr("Host")));
            field(ui, "proxy-port", sub(a, w - 110., 0., 110., 36.), TextEdit::new(&mut self.port).hint(tr("Port")));
            self.draft.port = parse_port(&self.port);
        }
        if mode.has_login() {
            let a = row(ui, 36.);
            let half = (a.width() - 8.) * 0.5;
            field(ui, "proxy-username", sub(a, 0., 0., half, 36.), TextEdit::new(&mut self.draft.username).hint(tr("Username")));
            field(ui, "proxy-password", sub(a, half + 8., 0., half, 36.), TextEdit::new(&mut self.draft.password).password().hint(tr("Password")));
        }
        if mode == ProxyMode::Auto {
            para(ui, tr("Uses the proxy set in your system, if there is one."))
        } else if !usable(&self.draft) {
            para(ui, tr("Enter a host and a port from 1 to 65535."))
        }
        self.typing = focused
    }
    /// Whether there is something new to apply.
    pub fn ready(&self) -> bool {
        ready(&self.draft, &current())
    }
    /// Saves the settings for all connections made from now on. Returns whether that worked.
    pub fn apply(&self, ctx: &mut Context) -> bool {
        let saved = set(self.draft.clone()).is_ok();
        if !saved {
            ctx.toast(Some(Icon::Warning), tr("Couldn’t save the proxy settings. Check disk permissions."))
        }
        saved
    }
}
/// 0 stands for anything that is not a port. `parse` alone would take `+80`.
fn parse_port(s: &str) -> u16 {
    s.parse().ok().filter(|_| !s.starts_with('+')).unwrap_or(0)
}
fn usable(s: &ProxySettings) -> bool {
    !s.mode.is_manual() || s.url().is_some()
}
fn ready(draft: &ProxySettings, old: &ProxySettings) -> bool {
    // Fields that the mode hides are no reason to interrupt the music.
    (draft.mode, draft.url()) != (old.mode, old.url()) && usable(draft)
}

#[test]
fn only_a_changed_and_complete_proxy_is_applied() {
    assert_eq!(["1", "8080", "65535"].map(parse_port), [1, 8080, 65535]);
    assert_eq!(["", "0", "65536", "-1", "+80", " 80", "80a", "8.0"].map(parse_port), [0; 8]);
    let old = ProxySettings::default();
    let with = |mode, host: &str, port| ProxySettings { mode, host: host.into(), port, ..Default::default() };
    assert!(!ready(&old, &old), "nothing changed");
    assert!(ready(&with(ProxyMode::Off, "", 0), &old), "no address needed");
    for mode in [ProxyMode::Http, ProxyMode::Socks4, ProxyMode::Socks5] {
        assert!(!ready(&with(mode, "", 1080), &old) && !ready(&with(mode, "localhost", 0), &old));
        let new = with(mode, "localhost", 1080);
        assert!(ready(&new, &old) && !ready(&new, &new));
        assert!(ready(&ProxySettings { mode: ProxyMode::Auto, ..new.clone() }, &new), "back to Auto");
        assert!(!ready(&ProxySettings { mode: ProxyMode::Auto, ..new.clone() }, &old), "typed, then Auto again");
        let login = ProxySettings { username: "listener".into(), ..new.clone() };
        assert_eq!(ready(&login, &new), mode.has_login());
    }
}
