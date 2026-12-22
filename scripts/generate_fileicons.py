"""Packs Material Icon Theme into assets/file-icons.json.gz, for the app and the IDE view.

    git clone https://github.com/material-extensions/vscode-material-icon-theme
    cd vscode-material-icon-theme && npm ci --ignore-scripts && npm run build
    python scripts/generate_fileicons.py <that folder>
"""
import gzip
import json
import shutil
import sys
from pathlib import Path

source = Path(sys.argv[1])
assets = Path(__file__).parent.parent / "assets"
theme = json.loads((source / "dist/material-icons.json").read_text(encoding="utf-8"))
icons = {}
for name, icon in theme.pop("iconDefinitions").items():
    path = source / "icons" / icon["iconPath"].rsplit("/", 1)[1]
    icons[name] = path.read_text(encoding="utf-8").strip()
version = json.loads((source / "package.json").read_text(encoding="utf-8"))["version"]
pack = {"version": version, "theme": theme, "icons": icons}
raw = json.dumps(pack, separators=(",", ":"), ensure_ascii=False, sort_keys=True)
# No time in the header, so the same icons always give the same file.
(assets / "file-icons.json.gz").write_bytes(gzip.compress(raw.encode(), 9, mtime=0))
shutil.copyfile(source / "LICENSE", assets / "MATERIAL-ICON-THEME-LICENSE")
print(version, len(icons), "icons", (assets / "file-icons.json.gz").stat().st_size, "bytes")
