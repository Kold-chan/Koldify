"""Generate packaging/flatpak/cargo-sources.json from a Cargo.lock file.

This mirrors the output of flatpak-cargo-generator.py for registry crates,
using only the Python standard library so it can run anywhere Python 3.11+
is available. The project has no git dependencies; if one is added, this
script stops with a clear error instead of producing an incomplete manifest.
"""

import argparse
import json
import sys
import tomllib
from pathlib import Path

CRATES_IO = "https://static.crates.io/crates"
CRATES_IO_SOURCE = "registry+https://github.com/rust-lang/crates.io-index"
CARGO_HOME = "cargo"
CARGO_CRATES = f"{CARGO_HOME}/vendor"


def generate(lock_path: Path) -> list[dict]:
    with lock_path.open("rb") as handle:
        lock = tomllib.load(handle)

    packages = lock.get("package", [])
    if not packages:
        raise SystemExit(f"{lock_path}: no [[package]] entries found")

    sources: list[dict] = []
    crates: list[tuple[str, str]] = []
    for package in packages:
        source = package.get("source")
        if not source:
            continue
        name = package["name"]
        version = package["version"]
        if source != CRATES_IO_SOURCE:
            raise SystemExit(
                f"{lock_path}: unsupported Cargo source for {name} {version}: {source}\n"
                "Generate the Flatpak sources with flatpak-cargo-generator.py instead."
            )
        checksum = package.get("checksum")
        if not checksum:
            raise SystemExit(f"{lock_path}: missing checksum for {name} {version}")
        crates.append((name, version))
        vendored = f"{CARGO_CRATES}/{name}-{version}"
        sources.append(
            {
                "type": "archive",
                "archive-type": "tar-gzip",
                "url": f"{CRATES_IO}/{name}/{name}-{version}.crate",
                "sha256": checksum,
                "dest": vendored,
            }
        )
        sources.append(
            {
                "type": "inline",
                "contents": json.dumps({"package": checksum, "files": {}}),
                "dest": vendored,
                "dest-filename": ".cargo-checksum.json",
            }
        )

    if not crates:
        raise SystemExit(f"{lock_path}: no crates.io packages found")

    config = (
        "[source.vendored-sources]\n"
        f'directory = "{CARGO_CRATES}"\n'
        "\n"
        "[source.crates-io]\n"
        'replace-with = "vendored-sources"\n'
    )
    sources.append(
        {
            "type": "inline",
            "contents": config,
            "dest": CARGO_HOME,
            "dest-filename": "config",
        }
    )
    return sources


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--lock",
        type=Path,
        default=Path("Cargo.lock"),
        help="Cargo.lock to read (default: Cargo.lock)",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=Path("packaging/flatpak/cargo-sources.json"),
        help="output JSON file (default: packaging/flatpak/cargo-sources.json)",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify --output is up to date instead of rewriting it",
    )
    args = parser.parse_args()

    sources = generate(args.lock)
    rendered = json.dumps(sources, indent=4) + "\n"
    if args.check:
        current = args.output.read_text(encoding="utf-8") if args.output.exists() else ""
        if current != rendered:
            raise SystemExit(
                f"{args.output} is out of date; run scripts/generate-flatpak-sources.py"
            )
        print(f"{args.output} is up to date ({len(sources)} source entries)")
        return

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(rendered, encoding="utf-8", newline="\n")
    print(f"Wrote {args.output} ({len(sources)} source entries)")


if __name__ == "__main__":
    try:
        main()
    except BrokenPipeError:
        sys.exit(1)
