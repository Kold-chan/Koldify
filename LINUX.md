# Rustify for Linux

Download a package for x86_64 from [Releases](https://github.com/Davidonchik/rustify/releases/latest).
See the [installation commands](https://github.com/Davidonchik/rustify#download) for Debian, Fedora, Arch, and AppImage.

## Building from source

You need Rust (edition 2021), `pkg-config`, and the development packages:

```sh
sudo apt install build-essential pkg-config libasound2-dev libssl-dev \
  libxkbcommon-dev libwayland-dev libx11-dev libvulkan-dev libzstd-dev zlib1g-dev
cargo build --locked --release --workspace
./target/release/Rustify
```

Prebuilt packages are published to GitHub Releases by
`.github/workflows/release.yml`. You can also build them locally:

```sh
sudo apt install rpm libarchive-tools file curl zstd
bash scripts/package-linux.sh
# outputs in dist/linux: .deb, .rpm, Arch .pkg.tar.zst, AppImage, .tar.gz,
# raw binary for the in-app updater, and SHA256SUMS.txt
```

## Package repositories and stores

Rustify ships packages for the common Linux distribution and desktop app
channels. The existing `.deb`, `.rpm`, Arch `.pkg.tar.zst`, AppImage, and
`.tar.gz` assets stay on GitHub Releases; Flatpak and Snap bundles are attached
to the same release and covered by `SHA256SUMS.txt`.

| Channel | Package / app id | Release artifact | Automatic publishing | One-time setup |
| --- | --- | --- | --- | --- |
| GitHub Releases | Debian/Ubuntu `.deb`, Fedora `.rpm`, Arch `.pkg.tar.zst`, AppImage, `.tar.gz`, raw binary | existing assets | yes | none |
| Arch Linux (AUR) | `rustify` (source build) | `packaging/aur/PKGBUILD` + `.SRCINFO` | pushes to `ssh://aur@aur.archlinux.org/rustify.git` when `AUR_SSH_PRIVATE_KEY` is set | AUR account with an SSH public key added |
| Flatpak / Flathub | `io.github.davidonchik.Rustify` | `Rustify-<version>-x86_64.flatpak` | bundle only; Flathub submission/updates are manual | initial Flathub PR, then a Flathub app repo |
| Snap Store | `rustify` | `rustify_<version>_amd64.snap` | uploads to `stable` when `SNAPCRAFT_STORE_CREDENTIALS` is set | register the `rustify` snap name and export store credentials |
| Nix / NixOS | flake `github:Davidonchik/rustify` | `nix run` / `nix build .#default` | n/a | optional nixpkgs package PR |

All package formats use the same reverse-DNS desktop/app id
`io.github.davidonchik.Rustify` for the desktop entry, icon, and AppStream
metainfo, while the window/X11 class stays `rustify`. The canonical files live
in `packaging/linux/`.

### Arch Linux (AUR)

`packaging/aur/PKGBUILD` builds Rustify from the GitHub release tag
(`v$pkgver`), installs `Rustify`, `rustify-cli`, the desktop entry, AppStream
metainfo, icon, licenses, and docs, and declares the needed ALSA, OpenSSL,
Wayland/X11, Vulkan, zstd, and zlib dependencies. `.SRCINFO` is committed and
regenerated whenever the package is updated.

Install after the package is published:

```sh
yay -S rustify          # or: paru -S rustify
# or build from a clone of the AUR repo:
git clone https://aur.archlinux.org/rustify.git
cd rustify && makepkg -si
```

The release workflow updates `pkgver`, the GitHub tag archive checksum, the
bundled metadata hashes, and `.SRCINFO`, then commits and pushes to
`ssh://aur@aur.archlinux.org/rustify.git`. It runs only when the
`AUR_SSH_PRIVATE_KEY` repository secret is configured; without it the job logs
that it is skipping the AUR publish and succeeds. Optional secrets
`AUR_GIT_NAME` and `AUR_GIT_EMAIL` override the commit identity.

To enable publishing:

1. Create an AUR account and add the public half of a dedicated SSH key under
   **My Account → SSH Public Keys**.
2. Add the private key as the `AUR_SSH_PRIVATE_KEY` GitHub Actions secret.
3. Optionally add `AUR_GIT_NAME` and `AUR_GIT_EMAIL` secrets.

If the `rustify` package does not exist yet, the first push creates it. Local
syntax check: `bash -n packaging/aur/PKGBUILD`.

### Flatpak / Flathub

`packaging/flatpak/io.github.davidonchik.Rustify.yml` builds both binaries
offline against the freedesktop 26.08 runtime/SDK with
`org.freedesktop.Sdk.Extension.rust-stable`. Every crates.io archive is pinned
by SHA-256 in the generated `packaging/flatpak/cargo-sources.json` (produced by
`scripts/generate-flatpak-sources.py` from `Cargo.lock`); flatpak-builder
fetches those checksummed archives and Cargo compiles with `--offline` inside
the sandbox. `packaging/flatpak/flathub.json` limits Flathub builds to `x86_64`
like the other release assets. The app id is
`io.github.davidonchik.Rustify`.

Build and install the release bundle:

```sh
flatpak install --user ./Rustify-<version>-x86_64.flatpak
flatpak run io.github.davidonchik.Rustify
```

After Flathub accepts the app, install/update from Flathub with
`flatpak install flathub io.github.davidonchik.Rustify`.

To build a bundle locally from the current checkout:

```sh
flatpak remote-add --user --if-not-exists flathub \
  https://flathub.org/repo/flathub.flatpakrepo
flatpak install --user -y flathub \
  org.freedesktop.Platform//26.08 \
  org.freedesktop.Sdk//26.08 \
  org.freedesktop.Sdk.Extension.rust-stable//26.08
bash scripts/package-flatpak.sh
# -> dist/linux/Rustify-<version>-x86_64.flatpak
```

The release workflow builds the `.flatpak` bundle and attaches it to the GitHub
Release; it does not require any secret. Flathub publishing is intentionally
manual:

1. Follow the Flathub submission guide once: fork `flathub/flathub`, branch from
   `new-pr`, copy the contents of `packaging/flatpak/` to the repository root,
   push, and open a PR against `flathub/flathub:new-pr` titled
   `Add io.github.davidonchik.Rustify`. See `packaging/flatpak/README.md` for the
   exact commands and lint steps.
2. After the app repository `flathub/io.github.davidonchik.Rustify` exists,
   update it on future releases by running:

   ```sh
   python3 scripts/update-linux-packaging.py --version <version> --date <YYYY-MM-DD>
   python3 scripts/generate-flatpak-sources.py
   ```

   and opening a PR with the updated manifest, `cargo-sources.json`, desktop
   entry, and metainfo XML.

Flatpak permissions in the manifest cover network, Wayland/X11, PulseAudio,
GPU (`dri`), MPRIS, read-only `xdg-music`, and the Discord IPC socket. The
folder picker relies on `zenity`/`kdialog` from the host; it is not bundled in
the Flatpak sandbox.

### Snap Store

`snap/snapcraft.yaml` builds a strictly confined `core24` snap named `rustify`
using the GNOME extension (desktop, Wayland/X11, OpenGL, audio playback, MPRIS,
network, home, and removable-media interfaces). It installs `Rustify`,
`rustify-cli`, the desktop entry, AppStream metainfo, icon, and license/docs,
and uses the Rust snapcraft plugin with the stable toolchain.

```sh
# Local build on Linux (needs snapcraft):
snapcraft pack
sudo snap install --dangerous rustify_<version>_amd64.snap

# After the snap is published:
sudo snap install rustify
```

The release workflow builds a `.snap`, attaches it to the GitHub Release, and
uploads it to the Snap Store `stable` channel only when the
`SNAPCRAFT_STORE_CREDENTIALS` secret is set. Without the secret it logs that it
is skipping the upload and still produces the release artifact. To enable
uploading:

```sh
snapcraft export-login --snaps=rustify \
  --acls package_access,package_push,package_update,package_release \
  store-login.txt
```

Commit the `rustify` snap name in the Snap Store once (or use `snapcraft
register rustify`), then save the contents of `store-login.txt` as the
`SNAPCRAFT_STORE_CREDENTIALS` GitHub Actions secret. Strict confinement does not
permit reaching the host Discord IPC socket, so Discord Rich Presence needs the
Flatpak/.deb/AppImage builds unless a `personal-files` interface is granted.

### Nix / NixOS

The repository already provides `flake.nix`; its package now installs the same
desktop entry, icon, and AppStream metainfo as the other packages.

```sh
nix run github:Davidonchik/rustify
nix profile install github:Davidonchik/rustify
nix build .#default
nix flake check
```

For an upstream nixpkgs package, open a PR adding a `rustPlatform.buildRustPackage`
expression (the flake is a working reference; use `Cargo.lock` via
`cargoLock.lockFile` and the runtime libraries listed in `flake.nix`). Nix is not
built by the GitHub release workflow, so no extra CI secret is required.

### Release automation and secrets

`.github/workflows/release.yml` keeps the existing Windows, macOS, Linux,
release, and README-refresh jobs unchanged in behavior. On a version tag push
or manual `workflow_dispatch` it additionally:

- builds `Rustify-<version>-x86_64.flatpak` (best effort; failure does not block
  the main release) and attaches it to the release;
- builds `rustify_<version>_amd64.snap` (best effort; failure does not block the
  main release) and attaches it to the release;
- regenerates `SHA256SUMS.txt` over all release assets, including `.flatpak` and
  `.snap`;
- updates and pushes the AUR package after the release is published when the
  AUR secret is present.

Required and optional secrets:

| Secret | Used by | Required for |
| --- | --- | --- |
| `AUR_SSH_PRIVATE_KEY` | `aur` job | pushing `PKGBUILD`/`.SRCINFO` to AUR |
| `AUR_GIT_NAME`, `AUR_GIT_EMAIL` | `aur` job | optional AUR commit author override |
| `SNAPCRAFT_STORE_CREDENTIALS` | `snap` job | uploading the `.snap` to the Snap Store `stable` channel |

No secret is needed to build or attach Flatpak and Snap artifacts. Forks and
pull requests never publish because the jobs run only for tag/dispatch releases
and skip cleanly when secrets are missing.

Release metadata versions and the AUR source checksum can also be updated
locally:

```sh
python3 scripts/update-linux-packaging.py --version 0.1.8 \
  --date 2026-12-23 --source-sha256 <sha256-of-tag-tarball>
python3 scripts/generate-flatpak-sources.py
```

## Runtime dependencies (Ubuntu/Debian)

```sh
sudo apt install libasound2t64 libssl3t64 libxkbcommon0 libwayland-client0 \
  libx11-6 libvulkan1 libzstd1 zlib1g zenity xdg-utils
```

## Data

Settings, session, and cache: `~/.local/share/rustify` (`$XDG_DATA_HOME/rustify`).
Login uses the in-app OAuth device flow; the Windows Spotify session and
`dbrts` are not used on Linux.

## What works

- catalog, search, library, playlists, likes, queue, autoplay, and lyrics;
- Spotify Connect (beta): control playback and switch devices from the player bar;
- Ogg/FLAC/local file playback through PipeWire or PulseAudio, and straight through ALSA (`cpal`) where neither runs.
  Mixers and visualizers find the stream by `application.name` and `node.name` (`Rustify`) and `media.role` (`music`);
  `media.name` is the song;
- Basic/Pro equalizer and effects Underwater, Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb;
- glass UI (Vulkan via wgpu, Wayland/X11 via winit);
- media keys and headphone controls via MPRIS2 (`org.mpris.MediaPlayer2.rustify`):
  Play/Pause/Next/Previous/Stop/Seek and track metadata for desktop widgets and panels;
- closing to the tray, on any bar with a StatusNotifier tray. Without one, closing quits. Starting Rustify again
  brings a hidden window back. The app id and X11 class for window rules are `rustify`;
- opening links via `xdg-open` and folder picking via `zenity`/`kdialog`;
- Discord Rich Presence via Unix sockets (`$XDG_RUNTIME_DIR`/`$TMPDIR`/`/tmp`).

## If the sound crackles

PipeWire needs realtime priority to deliver sound on time. Without it, any load on the CPU tears holes into the
sound of every app, not only of Rustify. Check with `journalctl --user -b -u pipewire | grep mod.rt`: if it says
`Realtime scheduling disabled`, install `rtkit` and log in again.

## Limitations

- Canvas video (MP4) is not decoded yet (stub instead of Windows Media Foundation);
- Widevine / MP4 video tracks are not supported;
- CI packages are built on Ubuntu 24.04 (glibc ≥ 2.39); local builds require the glibc of the build distribution.
