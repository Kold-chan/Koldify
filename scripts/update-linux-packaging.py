#!/usr/bin/env python3
"""Keep Linux packaging metadata in sync with the workspace version.

Updates:
  - packaging/aur/PKGBUILD (version, metadata hashes, optional source tarball hash)
  - packaging/aur/.SRCINFO
  - copies of the desktop file and AppStream metainfo for AUR and Flatpak
  - packaging/linux/io.github.davidonchik.Rustify.metainfo.xml release entry
  - packaging/flatpak/io.github.davidonchik.Rustify.yml source tag
  - snap/snapcraft.yaml version

The release workflow runs this before building Linux packages and before
pushing to AUR. It is idempotent, so it is also safe to run locally.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import re
import shlex
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP_ID = "io.github.davidonchik.Rustify"
DESKTOP = f"{APP_ID}.desktop"
METAINFO = f"{APP_ID}.metainfo.xml"
AUR_DIR = ROOT / "packaging" / "aur"
FLATPAK_DIR = ROOT / "packaging" / "flatpak"
LINUX_DIR = ROOT / "packaging" / "linux"
SNAPCRAFT = ROOT / "snap" / "snapcraft.yaml"
FLATPAK_MANIFEST = FLATPAK_DIR / f"{APP_ID}.yml"
SOURCE_REPO = "https://github.com/Davidonchik/rustify"
ZERO_SHA = "0" * 64


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_if_changed(path: Path, content: str) -> bool:
    if path.exists() and path.read_text(encoding="utf-8") == content:
        return False
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8", newline="\n")
    return True


def sync_metadata() -> list[str]:
    changed: list[str] = []
    for directory in (AUR_DIR, FLATPAK_DIR):
        for name in (DESKTOP, METAINFO):
            source = LINUX_DIR / name
            target = directory / name
            if not target.exists() or target.read_bytes() != source.read_bytes():
                target.write_bytes(source.read_bytes())
                changed.append(str(target.relative_to(ROOT)))
    return changed


def update_metainfo(version: str, date: str) -> list[str]:
    path = LINUX_DIR / METAINFO
    text = path.read_text(encoding="utf-8")
    pattern = re.compile(r'<release version="[^"]*" date="[^"]*"')
    replacement = f'<release version="{version}" date="{date}"'
    new_text, count = pattern.subn(replacement, text, count=1)
    if count != 1:
        raise SystemExit(f"{path}: could not find a <release version=... date=.../> entry")
    return [str(path.relative_to(ROOT))] if write_if_changed(path, new_text) else []


def parse_pkgbuild(text: str) -> dict[str, str | list[str]]:
    values: dict[str, str | list[str]] = {}
    for key in ("arch", "license", "depends", "makedepends", "optdepends", "source", "sha256sums"):
        match = re.search(rf"^{key}=\((.*?)\)[ \t]*$", text, re.M | re.S)
        if not match:
            continue
        values[key] = shlex.split(match.group(1), posix=True)
    for key in ("pkgname", "pkgver", "pkgrel", "pkgdesc", "url"):
        match = re.search(
            rf'^{key}=(?:"([^"]*)"|\'([^\']*)\'|([^\s#]+))[ \t]*$', text, re.M
        )
        if match:
            values[key] = next(group for group in match.groups() if group is not None)
    return values


def expand(value: str, variables: dict[str, str]) -> str:
    result = value
    for name, replacement in variables.items():
        result = result.replace(f"${{{name}}}", replacement)
        result = result.replace(f"${name}", replacement)
    return result


def render_srcinfo(pkgbuild: dict[str, str | list[str]]) -> str:
    def scalar(key: str) -> str:
        value = pkgbuild.get(key)
        if not isinstance(value, str):
            raise SystemExit(f"PKGBUILD: missing scalar {key}")
        return value

    def array(key: str) -> list[str]:
        value = pkgbuild.get(key, [])
        if not isinstance(value, list):
            raise SystemExit(f"PKGBUILD: {key} must be an array")
        return value

    pkgname = scalar("pkgname")
    variables = {
        "pkgname": pkgname,
        "pkgver": scalar("pkgver"),
        "pkgrel": scalar("pkgrel"),
        "url": scalar("url"),
    }
    lines = [
        f"pkgbase = {pkgname}",
        f"\tpkgdesc = {scalar('pkgdesc')}",
        f"\tpkgver = {variables['pkgver']}",
        f"\tpkgrel = {variables['pkgrel']}",
        f"\turl = {variables['url']}",
    ]
    for key in ("arch", "license", "makedepends", "depends", "optdepends"):
        for item in array(key):
            lines.append(f"\t{key} = {item}")
    for item in array("source"):
        lines.append(f"\tsource = {expand(item, variables)}")
    for item in array("sha256sums"):
        lines.append(f"\tsha256sums = {item}")
    lines.append(f"pkgname = {pkgname}")
    return "\n".join(lines) + "\n"


def update_aur(version: str, source_sha: str | None) -> list[str]:
    path = AUR_DIR / "PKGBUILD"
    text = path.read_text(encoding="utf-8")

    text, count = re.subn(
        r"^pkgver=.*$", f"pkgver={version}", text, count=1, flags=re.M
    )
    if count != 1:
        raise SystemExit(f"{path}: pkgver assignment not found")

    existing = parse_pkgbuild(text)
    current_sums = existing.get("sha256sums")
    if not isinstance(current_sums, list) or len(current_sums) != 3:
        raise SystemExit(f"{path}: expected three sha256sums entries")
    local_sums = [
        sha256(AUR_DIR / DESKTOP),
        sha256(AUR_DIR / METAINFO),
    ]
    first_sum = source_sha or current_sums[0]
    if first_sum == ZERO_SHA:
        raise SystemExit(
            "PKGBUILD source checksum is unset; pass --source-sha256 for this release"
        )
    sums = [first_sum, *local_sums]
    sums_block = "sha256sums=(" + "\n            ".join(f"'{value}'" for value in sums) + ")"
    text, count = re.subn(
        r"sha256sums=\([^)]*\)", sums_block, text, count=1, flags=re.S
    )
    if count != 1:
        raise SystemExit(f"{path}: sha256sums array not found")
    if not text.endswith("\n"):
        text += "\n"

    changed = []
    if write_if_changed(path, text):
        changed.append(str(path.relative_to(ROOT)))
    parsed = parse_pkgbuild(path.read_text(encoding="utf-8"))
    srcinfo_path = AUR_DIR / ".SRCINFO"
    if write_if_changed(srcinfo_path, render_srcinfo(parsed)):
        changed.append(str(srcinfo_path.relative_to(ROOT)))
    return changed


def update_flatpak_manifest(version: str) -> list[str]:
    path = FLATPAK_MANIFEST
    text = path.read_text(encoding="utf-8")
    new_text, count = re.subn(
        r"(\n\s*- type: git\n\s+url: [^\n]+\n\s+tag: )v[^\n]+",
        rf"\1v{version}",
        text,
        count=1,
    )
    if count != 1:
        raise SystemExit(f"{path}: git source tag not found")
    return [str(path.relative_to(ROOT))] if write_if_changed(path, new_text) else []


def update_snap(version: str) -> list[str]:
    path = SNAPCRAFT
    text = path.read_text(encoding="utf-8")
    new_text, count = re.subn(
        r"^version: .*$", f"version: '{version}'", text, count=1, flags=re.M
    )
    if count != 1:
        raise SystemExit(f"{path}: version field not found")
    return [str(path.relative_to(ROOT))] if write_if_changed(path, new_text) else []


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="workspace version, e.g. 0.1.8")
    parser.add_argument(
        "--date",
        default=dt.datetime.now(dt.timezone.utc).date().isoformat(),
        help="release date for the AppStream entry (YYYY-MM-DD, default: today UTC)",
    )
    parser.add_argument(
        "--source-sha256",
        help="SHA-256 of the GitHub tag archive for the AUR source package",
    )
    args = parser.parse_args()

    if not re.fullmatch(r"\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?", args.version):
        raise SystemExit(f"invalid version: {args.version}")
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", args.date):
        raise SystemExit(f"invalid date: {args.date}")
    if args.source_sha256 and not re.fullmatch(r"[0-9a-f]{64}", args.source_sha256):
        raise SystemExit("--source-sha256 must be 64 lowercase hex characters")

    changed: list[str] = []
    changed += update_metainfo(args.version, args.date)
    changed += sync_metadata()
    changed += update_aur(args.version, args.source_sha256)
    changed += update_flatpak_manifest(args.version)
    changed += update_snap(args.version)

    # Keep copies in sync after any metainfo edit.
    changed += sync_metadata()
    if changed:
        print("Updated:")
        for item in sorted(set(changed)):
            print(f"  {item}")
    else:
        print(f"Linux packaging already at {args.version}")


if __name__ == "__main__":
    main()
