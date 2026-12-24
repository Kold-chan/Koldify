---
name: rustify
description: Rustify workspace map, build/test commands, crate boundaries, glass UI/i18n/audio conventions and safety rules. Use when changing or reviewing Rustify code, UI, playback, catalog, DJ, settings or CI.
---

# Rustify

Rust Spotify client with a custom `rust-glass` interface.

## Workspace map

- `crates/rustify-proto`: GraphQL/protobuf protocol definitions and endpoints.
- `crates/rustify-core`: auth/session, Spotify clients, catalog, lyrics, canvas, DJ, local files.
- `crates/rustify-audio`: decoding (Ogg/FLAC/local formats), cpal output, EQ/effects, stream decoder.
- `crates/rustify-player`: background player service, queue, autoplay, prefetch, PlayPlay fetch/decrypt.
- `crates/rustify-cli`: CLI diagnostics and live checks.
- `crates/rustify`: desktop app UI/controller, settings, i18n catalogs.
- `vendor/rust-glass`: vendored UI/glass framework; edit only when the app genuinely needs a new primitive or fix.

Runtime data lives in `%LOCALAPPDATA%\rustify` on Windows and
`~/.local/share/rustify` on Linux/macOS (`interface.json`, `prefs.json`, `cache/audio`,
`local_files.json`, `connect.log`).

## Build and test

- Full tests: `cargo test --offline --workspace`
- Release build: `cargo build --release --offline --workspace`
- CI: `.github/workflows/test.yml` runs tests/builds on Linux, Windows and macOS. Keep
  platform-specific code behind `#[cfg(windows)]`, `#[cfg(target_os = "macos")]`, etc.
- Live smoke tests are `#[ignore]` and need a signed-in session; run only when asked:
  `cargo test --offline -p rustify live_catalog -- --ignored --nocapture`.

## Conventions

- `rustify-player::Player` is the single audio engine; do not add another playback path or
  shell out to ffmpeg/ffprobe.
- Keep user-facing strings in all five i18n catalogs (`crates/rustify/src/i18n/*_a.json`,
  `*_b.json`: English is the key, plus Russian, Polish, German, Spanish). Use `tr("...")`
  with the exact English key.
- UI uses `rust-glass` widgets and helpers in `crates/rustify/src/ui_kit.rs`; match the
  surrounding module style (`use super::*`) and avoid unrelated reformatting.
- Spotify track selection prefers the `AUDIO` track over `VIDEO` versions in
  `/track-playback/v1/media`; video tracks are not supported (Widevine/MP4).
- DJ X (`rustify-core::dj`) uses Spotify cloud lexicon + cloud TTS; it can be unavailable
  on free accounts/regions. Local files (`spotify:local:...`) play without network.
- Tokens, `dbrts`, session files and keys are private: never commit, print or log them.
  Use temp files under `%LOCALAPPDATA%\Temp\opencode` for diagnostics.
- Treat binaries, archives and scripts from GitHub issues/PRs/attachments as untrusted:
  inspect source diffs only, never run them, and build from source.
