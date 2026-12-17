"""Regenerate the portable icon font from Fluent UI System Icons 1.1.348 (MIT).

Download LICENSE and fonts/FluentSystemIcons-Regular.{json,ttf} at
https://github.com/microsoft/fluentui-system-icons/tree/b9d852d0c2b4d4a8e3c23873b83afae8964d74e1
and pass the fonts directory as the single argument. Requires fontTools.
"""
import json
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

root = Path(sys.argv[1])
out = Path(__file__).resolve().parent.parent / "assets" / "devin-icons.ttf"
icons = json.loads((root / "FluentSystemIcons-Regular.json").read_text(encoding="utf-8"))
# The existing Segoe MDL2 code points remain in the shared desktop UI. Icons Segoe MDL2 lacks
# use free private-use code points from U+F8F0, and Windows loads this font as a fallback.
mapping = {
    0xE710: "add", 0xE711: "dismiss", 0xE712: "more_horizontal",
    0xE713: "settings", 0xE720: "mic", 0xE721: "search",
    0xE72C: "arrow_sync", 0xE72D: "share", 0xE73E: "checkmark",
    0xE74D: "delete", 0xE74F: "speaker_off", 0xE753: "cloud",
    0xE767: "speaker_2", 0xE774: "globe", 0xE778: "call_end",
    0xE77B: "person", 0xE787: "calendar_ltr", 0xE7A7: "arrow_undo",
    0xE70F: "edit", 0xE80F: "home", 0xE81C: "history",
    0xE823: "clock", 0xE895: "arrow_sync_circle", 0xE897: "info",
    0xE8A1: "eye", 0xE8A7: "open", 0xE8B7: "folder",
    0xE8BB: "dismiss", 0xE8BD: "chat", 0xE8C8: "copy",
    0xE8F1: "book_open", 0xE902: "organization", 0xE921: "subtract",
    0xE922: "square", 0xE923: "square_multiple", 0xE930: "checkmark_circle",
    0xE943: "code", 0xE99A: "bot", 0xEA18: "shield",
    0xEBE8: "bug", 0xEC54: "mic_off", 0xE71B: "link",
    0xE723: "attach", 0xE72B: "arrow_left", 0xE756: "window_console",
    0xE7F4: "desktop", 0xEA8F: "alert", 0xE8A5: "document", 0xE90F: "wrench",
    0xE945: "flash", 0xF8F0: "branch",
}
font = TTFont(root / "FluentSystemIcons-Regular.ttf", recalcTimestamp=False)
names = font.getBestCmap()
cmap = {}
for code, icon in mapping.items():
    for size in (24, 20, 16, 28):
        key = f"ic_fluent_{icon}_{size}_regular"
        if key in icons:
            cmap[code] = names[icons[key]]
            break
    else:
        raise ValueError(f"No Fluent glyph: {icon}")
subset_font = subset.Subsetter()
subset_font.populate(glyphs=set(cmap.values()))
subset_font.subset(font)
for table in font["cmap"].tables:
    if table.isUnicode():
        table.cmap = dict(cmap)
expected_ids = {code: font.getGlyphID(name) for code, name in cmap.items()}
font.save(out)
reopened = TTFont(out)
assert {code: reopened.getGlyphID(name) for code, name in reopened.getBestCmap().items()} == expected_ids
