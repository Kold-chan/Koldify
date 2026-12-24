# Rustify 0.1.8

## What’s new

- Localized interface in English, Русский, Polski, Deutsch and Español with a language picker, Custom CSS and theme settings, playlist sorting (title, artist, album, added date, duration and custom order), a localized date-added column in Liked Songs, explicit-content E badges, refined track rows and a drag-reorderable compact queue.
- Playback and search upgrades: official track relinking for explicit and clean editions while keeping the requested track in the UI, fresher auth-token handling with refresh/retry fixes, streaming-quality selection with lossless fallback, pinned search filters with infinite scroll, deduplicated search history, restored player state and complete loading of long albums.
- Platform and reliability fixes: the macOS tray build is repaired, Wayland now closes and quits cleanly, Linux returns large temporary decode buffers to the system, Windows gets its taskbar icon and GPU choice fixed, update restarts quit the old copy reliably, and equalizer controls, installer labels and remaining untranslated strings are cleaned up.

## Updating from 0.1.7

Choose **Update Now** when prompted or open **Settings → Check for updates**.

## Downloads

| Platform | Files |
| --- | --- |
| Windows x64 | `Rustify-0.1.8-windows-x86_64-Setup.exe` (installer) or `Rustify-0.1.8-windows-x86_64.exe` (portable) |
| macOS 12+ (Apple Silicon and Intel) | `Rustify-0.1.8-macos-universal.dmg` or `.zip` |
| Linux x86_64 (glibc 2.39+) | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, AppImage, `.tar.gz`, or the standalone binary |
| NixOS / Nix | `nix run github:Davidonchik/rustify` or `nix profile install github:Davidonchik/rustify` |

The macOS app is ad-hoc signed. See the [macOS guide](https://github.com/Davidonchik/rustify/blob/v0.1.8/MACOS.md#running-on-a-mac) for first-launch instructions.

[Full changelog](https://github.com/Davidonchik/rustify/compare/v0.1.7...v0.1.8) · [License and third-party resources](https://github.com/Davidonchik/rustify/tree/v0.1.8#license-and-third-party-resources)
