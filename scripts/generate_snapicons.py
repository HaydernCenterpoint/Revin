"""Generate src/snapicons_data.rs from SnapIcon (https://snapicon.dev/r/*.json) SVGs.

Usage: python scripts/generate_snapicons.py <snapicons_json_dir>
"""
import json
import math
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src" / "snapicons_data.rs"

# Exact SVG path tokenizer (numbers + single-letter commands).
TOKEN_RE = re.compile(r"[MmZzLlHhVvCcSsQqTtAa]|[+-]?(?:\d+\.\d*|\.\d+|\d+)(?:[eE][+-]?\d+)?")


def cubic(p0, p1, p2, p3, steps=12):
    pts = []
    for i in range(1, steps + 1):
        t = i / steps
        mt = 1.0 - t
        x = mt**3 * p0[0] + 3 * mt**2 * t * p1[0] + 3 * mt * t**2 * p2[0] + t**3 * p3[0]
        y = mt**3 * p0[1] + 3 * mt**2 * t * p1[1] + 3 * mt * t**2 * p2[1] + t**3 * p3[1]
        pts.append((x, y))
    return pts


def quad(p0, p1, p2, steps=10):
    pts = []
    for i in range(1, steps + 1):
        t = i / steps
        mt = 1.0 - t
        x = mt**2 * p0[0] + 2 * mt * t * p1[0] + t**2 * p2[0]
        y = mt**2 * p0[1] + 2 * mt * t * p1[1] + t**2 * p2[1]
        pts.append((x, y))
    return pts


def arc_points(p0, rx, ry, rot_deg, large_arc, sweep, p1):
    """W3C SVG F.6.5 endpoint-to-center elliptical arc parameterization."""
    x1, y1 = p0
    x2, y2 = p1
    if math.hypot(x2 - x1, y2 - y1) < 1e-6:
        return []
    rx, ry = abs(rx), abs(ry)
    if rx < 1e-6 or ry < 1e-6:
        return [p1]
    phi = math.radians(rot_deg % 360.0)
    cp, sp = math.cos(phi), math.sin(phi)
    dx2, dy2 = (x1 - x2) / 2.0, (y1 - y2) / 2.0
    x1p = cp * dx2 + sp * dy2
    y1p = -sp * dx2 + cp * dy2
    lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lam > 1.0:
        s = math.sqrt(lam)
        rx *= s
        ry *= s
    num = max(0.0, rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p)
    den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
    coef = math.sqrt(num / den) if den > 1e-12 else 0.0
    if large_arc == sweep:
        coef = -coef
    cxp = coef * (rx * y1p / ry)
    cyp = coef * (-ry * x1p / rx)
    cx = cp * cxp - sp * cyp + (x1 + x2) / 2.0
    cy = sp * cxp + cp * cyp + (y1 + y2) / 2.0

    def vec_angle(ux, uy, vx, vy):
        dot = ux * vx + uy * vy
        mag = math.hypot(ux, uy) * math.hypot(vx, vy)
        c = max(-1.0, min(1.0, dot / mag)) if mag > 1e-12 else 1.0
        ang = math.acos(c)
        return -ang if (ux * vy - uy * vx) < 0 else ang

    vx, vy = (x1p - cxp) / rx, (y1p - cyp) / ry
    wx, wy = (-x1p - cxp) / rx, (-y1p - cyp) / ry
    t1 = vec_angle(1.0, 0.0, vx, vy)
    dt = vec_angle(vx, vy, wx, wy)
    if not sweep and dt > 0:
        dt -= 2.0 * math.pi
    elif sweep and dt < 0:
        dt += 2.0 * math.pi
    steps = max(4, int(math.ceil(abs(dt) / (math.pi / 12.0))))
    pts = []
    for i in range(1, steps + 1):
        th = t1 + dt * (i / steps)
        ct, st = math.cos(th), math.sin(th)
        x = cp * rx * ct - sp * ry * st + cx
        y = sp * rx * ct + cp * ry * st + cy
        pts.append((x, y))
    return pts


def parse_path(d):
    tokens = TOKEN_RE.findall(d)
    i = 0
    n = len(tokens)
    cur = (0.0, 0.0)
    start = (0.0, 0.0)
    last_c = None
    last_q = None
    cmd = None
    subpaths = []
    pts = []

    def num():
        nonlocal i
        v = float(tokens[i])
        i += 1
        return v

    def is_num():
        return i < n and not tokens[i][0].isalpha()

    def flush(closed=False):
        nonlocal pts
        if len(pts) >= 2:
            subpaths.append((pts, closed))
        pts = []

    while i < n:
        if tokens[i][0].isalpha():
            cmd = tokens[i]
            i += 1
        if cmd in ("M", "m"):
            flush(False)
            x, y = num(), num()
            if cmd == "m":
                x, y = cur[0] + x, cur[1] + y
            cur = start = (x, y)
            pts = [cur]
            last_c = last_q = None
            cmd = "L" if cmd == "M" else "l"
            while is_num():
                x, y = num(), num()
                if cmd == "l":
                    x, y = cur[0] + x, cur[1] + y
                cur = (x, y)
                pts.append(cur)
        elif cmd in ("L", "l"):
            while is_num():
                x, y = num(), num()
                if cmd == "l":
                    x, y = cur[0] + x, cur[1] + y
                cur = (x, y)
                pts.append(cur)
                last_c = last_q = None
        elif cmd in ("H", "h"):
            while is_num():
                x = num()
                if cmd == "h":
                    x += cur[0]
                cur = (x, cur[1])
                pts.append(cur)
                last_c = last_q = None
        elif cmd in ("V", "v"):
            while is_num():
                y = num()
                if cmd == "v":
                    y += cur[1]
                cur = (cur[0], y)
                pts.append(cur)
                last_c = last_q = None
        elif cmd in ("C", "c"):
            while is_num():
                x1, y1, x2, y2, x, y = num(), num(), num(), num(), num(), num()
                if cmd == "c":
                    x1, y1 = cur[0] + x1, cur[1] + y1
                    x2, y2 = cur[0] + x2, cur[1] + y2
                    x, y = cur[0] + x, cur[1] + y
                pts.extend(cubic(cur, (x1, y1), (x2, y2), (x, y)))
                last_c = (x2, y2)
                last_q = None
                cur = (x, y)
        elif cmd in ("S", "s"):
            while is_num():
                x2, y2, x, y = num(), num(), num(), num()
                if cmd == "s":
                    x2, y2 = cur[0] + x2, cur[1] + y2
                    x, y = cur[0] + x, cur[1] + y
                c1 = (2 * cur[0] - last_c[0], 2 * cur[1] - last_c[1]) if last_c else cur
                pts.extend(cubic(cur, c1, (x2, y2), (x, y)))
                last_c = (x2, y2)
                last_q = None
                cur = (x, y)
        elif cmd in ("Q", "q"):
            while is_num():
                x1, y1, x, y = num(), num(), num(), num()
                if cmd == "q":
                    x1, y1 = cur[0] + x1, cur[1] + y1
                    x, y = cur[0] + x, cur[1] + y
                pts.extend(quad(cur, (x1, y1), (x, y)))
                last_q = (x1, y1)
                last_c = None
                cur = (x, y)
        elif cmd in ("T", "t"):
            while is_num():
                x, y = num(), num()
                if cmd == "t":
                    x, y = cur[0] + x, cur[1] + y
                q1 = (2 * cur[0] - last_q[0], 2 * cur[1] - last_q[1]) if last_q else cur
                pts.extend(quad(cur, q1, (x, y)))
                last_q = q1
                last_c = None
                cur = (x, y)
        elif cmd in ("A", "a"):
            while is_num():
                rx, ry, rot = num(), num(), num()
                la, sw = int(num()), int(num())
                x, y = num(), num()
                if cmd == "a":
                    x, y = cur[0] + x, cur[1] + y
                pts.extend(arc_points(cur, rx, ry, rot, la != 0, sw != 0, (x, y)))
                last_c = last_q = None
                cur = (x, y)
        elif cmd in ("Z", "z"):
            if pts and math.hypot(pts[-1][0] - start[0], pts[-1][1] - start[1]) < 1e-3 and len(pts) > 2:
                pts.pop()
            flush(True)
            cur = start
            last_c = last_q = None
        else:
            break
    flush(False)
    return subpaths


def rect_to_subpath(x, y, w, h, rx, ry):
    rx = min(rx, w / 2.0)
    ry = min(ry, h / 2.0)
    if rx <= 1e-3 and ry <= 1e-3:
        return [((x, y), (x + w, y), (x + w, y + h), (x, y + h))], True
    d = (
        f"M {x+rx} {y} H {x+w-rx} A {rx} {ry} 0 0 1 {x+w} {y+ry} "
        f"V {y+h-ry} A {rx} {ry} 0 0 1 {x+w-rx} {y+h} "
        f"H {x+rx} A {rx} {ry} 0 0 1 {x} {y+h-ry} "
        f"V {y+ry} A {rx} {ry} 0 0 1 {x+rx} {y} Z"
    )
    return parse_path(d)


def circle_pts(cx, cy, r, steps=24):
    return [(cx + r * math.cos(2 * math.pi * k / steps), cy + r * math.sin(2 * math.pi * k / steps)) for k in range(steps)]


def extract_shapes(svg_text):
    """Returns list of (kind, data) where kind is 'line' (pts, closed) or 'dot' (cx, cy, r)."""
    root = ET.fromstring(svg_text)
    out = []

    def strip_ns(tag):
        return tag.split("}", 1)[-1]

    def walk(node):
        tag = strip_ns(node.tag)
        if tag in ("defs", "clipPath", "mask", "title", "desc"):
            return
        if node.attrib.get("opacity") == "0" or node.attrib.get("fill-opacity") == "0" and node.attrib.get("stroke") == "none":
            return
        style = node.attrib.get("style", "")
        if "opacity:0" in style.replace(" ", ""):
            return

        if tag in ("svg", "g"):
            for child in node:
                walk(child)
            return

        stroke = node.attrib.get("stroke")
        fill = node.attrib.get("fill")
        if tag == "path":
            # Skip solid liquid waves that have stroke="none"
            if stroke == "none":
                return
            for pts, closed in parse_path(node.attrib.get("d", "")):
                out.append(("line", pts, closed))
        elif tag == "line":
            x1, y1 = float(node.attrib["x1"]), float(node.attrib["y1"])
            x2, y2 = float(node.attrib["x2"]), float(node.attrib["y2"])
            if math.hypot(x2 - x1, y2 - y1) < 0.25:
                out.append(("dot", x1, y1, 0.95))
            else:
                out.append(("line", [(x1, y1), (x2, y2)], False))
        elif tag == "circle":
            cx, cy, r = float(node.attrib["cx"]), float(node.attrib["cy"]), float(node.attrib["r"])
            if stroke == "none" or (r <= 1.3 and fill and fill != "none"):
                out.append(("dot", cx, cy, max(r, 0.95)))
            else:
                out.append(("line", circle_pts(cx, cy, r, max(16, int(r * 4))), True))
        elif tag == "rect":
            x = float(node.attrib.get("x", 0))
            y = float(node.attrib.get("y", 0))
            w = float(node.attrib["width"])
            h = float(node.attrib["height"])
            rx = float(node.attrib.get("rx", node.attrib.get("ry", 0)))
            ry = float(node.attrib.get("ry", rx))
            if stroke == "none":
                # Small solid dot-like indicator (e.g. calendar active tile)
                if w <= 4.5 and h <= 4.5:
                    out.append(("dot", x + w / 2.0, y + h / 2.0, min(w, h) * 0.42))
                return
            if rx <= 1e-3 and ry <= 1e-3:
                out.append(("line", [(x, y), (x + w, y), (x + w, y + h), (x, y + h)], True))
            else:
                for pts, closed in rect_to_subpath(x, y, w, h, rx, ry):
                    out.append(("line", pts, closed))
        elif tag in ("polyline", "polygon"):
            nums = [float(v) for v in re.findall(r"[+-]?(?:\d+\.\d*|\.\d+|\d+)", node.attrib.get("points", ""))]
            pts = [(nums[k], nums[k + 1]) for k in range(0, len(nums) - 1, 2)]
            if len(pts) >= 2:
                out.append(("line", pts, tag == "polygon"))

    walk(root)
    return out


# Clean 24x24 SnapIcon/Lucide-matched SVGs for icons not in SnapIcon's free 250 registry.
INLINE_SVGS = {
    "home": '<svg viewBox="0 0 24 24"><path d="M3 10a2 2 0 0 1 .71-1.53l7-6a2 2 0 0 1 2.58 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M9 21v-7a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v7"/></svg>',
    "bot": '<svg viewBox="0 0 24 24"><path d="M12 8V4H8"/><rect width="16" height="12" x="4" y="8" rx="2"/><path d="M2 14h2"/><path d="M20 14h2"/><path d="M15 13v2"/><path d="M9 13v2"/></svg>',
    "bug": '<svg viewBox="0 0 24 24"><path d="m8 2 1.88 1.88"/><path d="M14.12 3.88 16 2"/><path d="M9 7.13v-1a3.003 3.003 0 1 1 6 0v1"/><path d="M12 20c-3.3 0-6-2.7-6-6v-3a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v3c0 3.3-2.7 6-6 6"/><path d="M12 20v-9"/><path d="M6.53 9C4.6 8.8 3 7.1 3 5"/><path d="M6 13H2"/><path d="M3 21c0-2.1 1.7-3.9 3.8-4"/><path d="M20.97 5c0 2.1-1.6 3.8-3.5 4"/><path d="M22 13h-4"/><path d="M17.2 17c2.1.1 3.8 1.9 3.8 4"/></svg>',
    "git_branch": '<svg viewBox="0 0 24 24"><line x1="6" x2="6" y1="3" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>',
    "git_pr": '<svg viewBox="0 0 24 24"><circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><line x1="6" x2="6" y1="9" y2="21"/></svg>',
    "panel_left": '<svg viewBox="0 0 24 24"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/></svg>',
    "more_horiz": '<svg viewBox="0 0 24 24"><circle cx="5" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.4" fill="currentColor" stroke="none"/></svg>',
    "book_open": '<svg viewBox="0 0 24 24"><path d="M12 7v14"/><path d="M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"/></svg>',
    "wrench": '<svg viewBox="0 0 24 24"><path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/></svg>',
    "monitor": '<svg viewBox="0 0 24 24"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>',
    "slash_box": '<svg viewBox="0 0 24 24"><rect width="18" height="18" x="3" y="3" rx="4"/><line x1="14.5" x2="9.5" y1="7.5" y2="16.5"/></svg>',
    "win_max": '<svg viewBox="0 0 24 24"><rect width="16" height="16" x="4" y="4" rx="1.5"/></svg>',
    "win_restore": '<svg viewBox="0 0 24 24"><rect width="13" height="13" x="4" y="7" rx="1.5"/><path d="M7 7V5.5A1.5 1.5 0 0 1 8.5 4H18.5A1.5 1.5 0 0 1 20 5.5V15.5A1.5 1.5 0 0 1 18.5 17H17"/></svg>',
    "shield_off": '<svg viewBox="0 0 24 24"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9.5 9.5 5 5"/><path d="m14.5 9.5-5 5"/></svg>',
}

# (Rust Enum Variant, SnapIcon json stem OR inline key, Motion enum variant, part mapping fn)
# part mapping assigns shape index -> part u8 for multi-part SnapIcon micro-interactions!
ICONS = [
    ("Bell", "bell-icon", "Bell", lambda i: 1 if i == 1 else 0),
    ("Plus", "plus-icon", "Spin90", lambda i: 0),
    ("Close", "close-icon", "Spin90", lambda i: 0),
    ("More", "more_horiz", "Pulse", lambda i: i),
    ("Settings", "settings-icon", "Spin90", lambda i: 0),
    ("Mic", "mic-icon", "Tilt", lambda i: 0),
    ("MicOff", "mic-off-icon", "Tilt", lambda i: 0),
    ("Search", "search-icon", "Tilt", lambda i: 0),
    ("Refresh", "refresh-icon", "Spin360", lambda i: 0),
    ("Share", "share-icon", "Pulse", lambda i: 0),
    ("Check", "check-icon", "Pop", lambda i: 0),
    ("CircleCheck", "circle-check-icon", "Pop", lambda i: 0),
    ("Trash", "trash-icon", "LidLift", lambda i: 1 if i < 2 else 0),
    ("Volume", "volume-2-icon", "NudgeRight", lambda i: 1 if i > 0 else 0),
    ("VolumeOff", "volume-x-icon", "Tilt", lambda i: 0),
    ("Cloud", "cloud-icon", "Float", lambda i: 0),
    ("Globe", "globe-icon", "Pulse", lambda i: 0),
    ("Phone", "phone-call-icon", "Tilt", lambda i: 0),
    ("User", "user-icon", "Bounce", lambda i: 0),
    ("Users", "users-icon", "Pulse", lambda i: 0),
    ("Calendar", "calendar-icon", "Bounce", lambda i: 0),
    ("Undo", "undo-icon", "Rewind", lambda i: 0),
    ("Edit", "edit-icon", "Tilt", lambda i: 1 if i > 0 else 0),
    ("Home", "home", "Bounce", lambda i: 0),
    ("History", "history-icon", "Rewind", lambda i: 0),
    ("Clock", "clock-icon", "ClockSweep", lambda i: 1 if i == 1 else 0),
    ("Repeat", "repeat-icon", "Spin360", lambda i: 0),
    ("HelpCircle", "help-circle-icon", "Tilt", lambda i: 1 if i > 0 else 0),
    ("Eye", "eye-icon", "Blink", lambda i: i),
    ("ExternalLink", "external-link-icon", "LaunchUpRight", lambda i: 1 if i > 0 else 0),
    ("Folder", "folder-icon", "Tilt", lambda i: 0),
    ("MessageCircle", "message-circle-icon", "Bounce", lambda i: 0),
    ("Copy", "copy-icon", "SplitCards", lambda i: i),
    ("BookOpen", "book_open", "Bounce", lambda i: 0),
    ("Minus", "minus-icon", "None", lambda i: 0),
    ("WinMax", "win_max", "None", lambda i: 0),
    ("WinRestore", "win_restore", "None", lambda i: 0),
    ("Code", "code-icon", "ExpandBrackets", lambda i: i),
    ("Bot", "bot", "Bounce", lambda i: 0),
    ("ShieldCheck", "shield-check-icon", "Pulse", lambda i: 0),
    ("Bug", "bug", "Tilt", lambda i: 0),
    ("Link", "link-icon", "Tilt", lambda i: 0),
    ("Paperclip", "paperclip-icon", "Tilt", lambda i: 0),
    ("ArrowLeft", "arrow-left-back", "NudgeLeft", lambda i: 0),
    ("Terminal", "terminal-icon", "NudgeRight", lambda i: 1 if i == 0 else 0),
    ("Monitor", "monitor", "Pulse", lambda i: 0),
    ("FileText", "file-text-icon", "Float", lambda i: 0),
    ("Wrench", "wrench", "Tilt", lambda i: 0),
    ("Zap", "zap-icon", "Jolt", lambda i: 0),
    ("GitBranch", "git_branch", "Pulse", lambda i: 0),
    ("GitPr", "git_pr", "Pulse", lambda i: 0),
    ("PanelLeft", "panel_left", "NudgeLeft", lambda i: 1 if i == 1 else 0),
    ("Inbox", "inbox-icon", "Bounce", lambda i: 0),
    ("Gauge", "gauge-icon", "GaugeSweep", lambda i: 1 if i == 1 else 0),
    ("SlashBox", "slash_box", "Tilt", lambda i: 1 if i == 1 else 0),
    ("Waveform", "audio-waveform-icon", "Wave", lambda i: 0),
    ("Pin", "pin-icon", "Bounce", lambda i: 0),
    ("Signpost", "signpost-split", "Tilt", lambda i: 0),
    ("Sliders", "sliders-icon", "Pulse", lambda i: 0),
    ("Sparkles", "sparkles-icon", "Spin90", lambda i: 0),
    ("ShieldOff", "shield_off", "Tilt", lambda i: 0),
]


def main():
    src_dir = Path(sys.argv[1])
    lines = [
        "// Auto-generated from SnapIcon (https://snapicon.dev) by scripts/generate_snapicons.py.",
        "// 24x24 outline contours and dots rendered natively by egui::Painter.",
        "",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]",
        "pub enum Motion {",
        "    None,",
        "    Bell,",
        "    Spin90,",
        "    Spin360,",
        "    Rewind,",
        "    Blink,",
        "    Jolt,",
        "    LidLift,",
        "    SplitCards,",
        "    ExpandBrackets,",
        "    NudgeRight,",
        "    NudgeLeft,",
        "    LaunchUpRight,",
        "    GaugeSweep,",
        "    ClockSweep,",
        "    Tilt,",
        "    Bounce,",
        "    Float,",
        "    Pulse,",
        "    Pop,",
        "    Wave,",
        "}",
        "",
        "pub struct StrokePath {",
        "    pub pts: &'static [[f32; 2]],",
        "    pub closed: bool,",
        "    pub part: u8,",
        "}",
        "",
        "pub struct Dot {",
        "    pub pos: [f32; 2],",
        "    pub r: f32,",
        "    pub part: u8,",
        "}",
        "",
        "pub struct IconDef {",
        "    pub paths: &'static [StrokePath],",
        "    pub dots: &'static [Dot],",
        "    pub motion: Motion,",
        "}",
        "",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]",
        "pub enum Icon {",
    ]
    for variant, _, _, _ in ICONS:
        lines.append(f"    {variant},")
    lines.append("}")
    lines.append("")

    for variant, source, motion, part_fn in ICONS:
        if source in INLINE_SVGS:
            svg = INLINE_SVGS[source]
        else:
            j = json.loads((src_dir / f"{source}.json").read_text("utf-8"))
            svg = j["meta"]["svg"]
        shapes = extract_shapes(svg)
        # Filter hover-only sparks on zap-icon (keep the lightning bolt contour).
        if source == "zap-icon":
            shapes = [shapes[0]]
        assert shapes, f"No shapes extracted for {variant} ({source})"

        const_name = variant.upper()
        path_entries = []
        dot_entries = []
        for idx, sh in enumerate(shapes):
            part = part_fn(idx)
            if sh[0] == "line":
                _, pts, closed = sh
                pts_s = ", ".join(f"[{x:.2f}, {y:.2f}]" for x, y in pts)
                path_entries.append(
                    f"    StrokePath {{ pts: &[{pts_s}], closed: {'true' if closed else 'false'}, part: {part} }},"
                )
            else:
                _, cx, cy, r = sh
                dot_entries.append(
                    f"    Dot {{ pos: [{cx:.2f}, {cy:.2f}], r: {r:.2f}, part: {part} }},"
                )

        lines.append(f"const {const_name}: IconDef = IconDef {{")
        lines.append("    paths: &[")
        lines.extend(path_entries)
        lines.append("    ],")
        lines.append("    dots: &[")
        lines.extend(dot_entries)
        lines.append("    ],")
        lines.append(f"    motion: Motion::{motion},")
        lines.append("};")
        lines.append("")

    lines.append("pub fn icon_def(icon: Icon) -> &'static IconDef {")
    lines.append("    match icon {")
    for variant, _, _, _ in ICONS:
        lines.append(f"        Icon::{variant} => &{variant.upper()},")
    lines.append("    }")
    lines.append("}")
    lines.append("")

    OUT.write_text("\n".join(lines), encoding="utf-8")
    print(f"Generated {OUT} with {len(ICONS)} icons ({OUT.stat().st_size} bytes)")


if __name__ == "__main__":
    main()

