"""Packs the pictures of the test `write_icon` into the icon files.

    set ICON_OUT to an empty folder, run the ignored test write_icon, then
    python scripts/pack_icon.py <that folder>
"""
import shutil
import sys
from pathlib import Path

from PIL import Image

source, assets = Path(sys.argv[1]), Path(__file__).parent.parent / "assets"
sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
images = [Image.open(source / f"{size}.png") for size in sizes]
images[0].save(assets / "revin.ico", sizes=[(size, size) for size in sizes], append_images=images[1:])
for name in ("revin.png", "readme-logo.png"):
    shutil.copyfile(source / "256.png", assets / name)
