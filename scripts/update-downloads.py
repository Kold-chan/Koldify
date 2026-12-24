"""Refresh the READMEs from `gh release view --json tagName,assets` on stdin."""

import json
import re
import sys
from pathlib import Path

LABELS = {
    "README.md": ("Setup", "Portable EXE"),
    "README_RU.md": ("Установщик", "Портативный EXE"),
}


def refresh(readme, release, labels=("Setup", "Portable EXE")):
    tag = release["tagName"]
    if not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
        raise ValueError(f"Unexpected release tag: {tag}")
    version = tag[1:]
    assets = {asset["name"] for asset in release["assets"] if asset["state"] == "uploaded"}
    start = readme.index("<!-- downloads:start -->")
    end = readme.index("<!-- downloads:end -->", start)
    block = readme[start:end]
    previous = re.search(r"/releases/tag/v(\d+\.\d+\.\d+)", block).group(1)
    block = block.replace(previous, version)

    # The first Windows link is the main button. Keep the portable link below it.
    base = f"Rustify-{version}-windows-x86_64"
    setup = f"{base}-Setup.exe"
    primary = setup if setup in assets else f"{base}.exe"
    block = re.sub(re.escape(base) + r"(?:-Setup)?\.exe", primary, block, count=1)
    regular, portable = labels
    label = regular if primary == setup else portable
    block = re.sub(
        r"(x64\s*(?:·|—|-)\s*)(?:Setup|Portable EXE|Установщик|Портативный EXE)",
        lambda m: m.group(1) + label,
        block,
    )

    files = re.findall(r'/releases/download/v[\d.]+/([^\s"]+)', block)
    missing = set(files) - assets
    if missing or len(set(files)) < 9 or primary not in files:
        raise ValueError(f"Check README download links; missing assets: {sorted(missing)}")
    return readme[:start] + block + readme[end:]


if __name__ == "__main__":
    release = json.load(sys.stdin)
    for name, labels in LABELS.items():
        path = Path(name)
        if not path.exists():
            continue
        updated = refresh(path.read_text(encoding="utf-8"), release, labels)
        path.write_text(updated, encoding="utf-8")
