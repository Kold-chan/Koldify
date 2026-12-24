#!/bin/bash
# Rustify on made-up data, away from the real profile, account and network. Linux only.
#
#   scripts/ui-lab.sh walk [name]   scripted walks without a window; PNGs land in target/ui-lab/shots
#   scripts/ui-lab.sh run           the app in a window; Ctrl+Shift+T opens the tuner
#
# RELEASE=1 builds with optimizations, for timings. The first start draws the covers and
# needs Python, rsvg-convert, ImageMagick and ffmpeg.
set -euo pipefail
cd "$(dirname "$0")/.."
lab=$PWD/target/ui-lab
data=$lab/fixture
flags=(--locked --offline -p rustify --features lab)
if [ -n "${RELEASE:-}" ]; then
    # A folder of its own, so a build with lab code never lies where releases are made.
    flags+=(--release --target-dir target/lab)
else
    flags+=(--config 'profile.dev.package."*".opt-level=3' --config 'profile.dev.debug="line-tables-only"')
fi

if [ ! -f "$data/silence.ogg" ]; then
    mkdir -p "$data"
    python3 scripts/ui-lab-covers.py "$data/art"
    ffmpeg -v error -f lavfi -i anullsrc=r=44100:cl=stereo -t 330 -c:a libvorbis -q:a 0 "$data/silence.ogg"
fi

# Settings the app would otherwise ask about, and a silent file for every song.
profile=$(mktemp -d "$lab/run.XXXX")
trap 'rm -rf "$profile"' EXIT
mkdir -p "$profile/data/rustify" "$profile/cache/audio"
echo '{"no_connect":true,"discord_migrated":true,"discord":false,"search_history_v2":true,"lyric_size":1,"close_behavior":"Quit"}' > "$profile/data/rustify/interface.json"
# Without it every start would open with the release notes.
sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml > "$profile/data/rustify/last-version"
for album in water ferry oda harbor mikro quiet arcade towers hills rain lime ember; do
    for n in {0..9}; do
        ln "$data/silence.ogg" "$profile/cache/audio/$album$n.auto.ogg"
        echo 2 > "$profile/cache/audio/$album$n.auto.fmt"
    done
done
export XDG_DATA_HOME=$profile/data RUSTIFY_CACHE=$profile/cache RUSTIFY_FIXTURE=$data
export SPOTIFY_ACCESS_TOKEN=fixture DBUS_SESSION_BUS_ADDRESS=disabled:

case ${1:-} in
walk)
    export LAB_OUT=${LAB_OUT:-$lab/shots}
    # Without the network, or the news of a release would cover what is being tested.
    unshare --user --map-current-user --net cargo test "${flags[@]}" -- --ignored --nocapture --test-threads=1 "lab::walk::${2:-}"
    ;;
run)
    cargo build "${flags[@]}"
    unshare --user --map-current-user --net cargo run --quiet "${flags[@]}"
    ;;
*)
    sed -n '2,9s/^# \{0,1\}//p' "$0"
    exit 2
    ;;
esac
