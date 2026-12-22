"""Writes src/toolicon_data.rs: Lucide paths as used by lucide-animated.com, as plain lines.

The paths come from github.com/pqoqubbw/icons (MIT) at c7324af, which takes them from Lucide (ISC).
How each part moves is in src/toolicon.rs.
"""
import math
import pathlib
import re

ICONS = {
    "TERMINAL": ["M4 17 10 11 4 5", "M12 19H20"],
    "FILE": [
        "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z",
        "M14 2v4a2 2 0 0 0 2 2h4",
        "M10 9H8",
        "M16 13H8",
        "M16 17H8",
    ],
    "PEN": [
        "M12 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7",
        "M18.375 2.625a1 1 0 0 1 3 3l-9.013 9.014a2 2 0 0 1-.853.505l-2.873.84a.5.5 0 0 1-.62-.62l.84-2.873a2 2 0 0 1 .506-.852z",
    ],
    "SEARCH": ["O11 11 8", "m21 21-4.3-4.3"],
    "EARTH": [
        "M21.54 15H17a2 2 0 0 0-2 2v4.54",
        "M7 3.34V5a3 3 0 0 0 3 3a2 2 0 0 1 2 2c0 1.1.9 2 2 2a2 2 0 0 0 2-2c0-1.1.9-2 2-2h3.17",
        "M11 21.95V18a2 2 0 0 0-2-2a2 2 0 0 1-2-2v-1a2 2 0 0 0-2-2H2.05",
        "O12 12 10",
    ],
    "TRASH": [
        "M3 6h18",
        "M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2",
        "M19 8v12c0 1-1 2-2 2H7c-1 0-2-1-2-2V8",
        "M10 11V17",
        "M14 11V17",
    ],
    "WRENCH": [
        "M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.106-3.105c.32-.322.863-.22.983.218a6 6 0 0 1-8.259 7.057l-7.91 7.91a1 1 0 0 1-2.999-3l7.91-7.91a6 6 0 0 1 7.057-8.259c.438.12.54.662.219.984z"
    ],
    "BRAIN": [
        "M12 18V5",
        "M15 13a4.17 4.17 0 0 1-3-4 4.17 4.17 0 0 1-3 4",
        "M12 5A3 3 0 1 1 17.598 6.5",
        "M12 5A3 3 0 1 0 6.402 6.5",
        "M17.997 5.125a4 4 0 0 1 2.526 5.77",
        "M18 18a4 4 0 0 0 2-7.464",
        "M19.967 17.483A4 4 0 1 1 12 18a4 4 0 1 1-7.967-.517",
        "M6 18a4 4 0 0 1-2-7.464",
        "M6.003 5.125a4 4 0 0 0-2.526 5.77",
    ],
    "BRANCH": ["O18 6 3", "M6 3V15", "O6 18 3", "M18 9a9 9 0 0 1-9 9"],
}


def arc(p, rx, ry, turn, large, sweep, q):
    """Points of an SVG arc from p to q (W3C notes, F.6.5)."""
    if p == q or not rx or not ry:
        return [q]
    c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
    dx, dy = (p[0] - q[0]) / 2, (p[1] - q[1]) / 2
    x, y = c * dx + s * dy, -s * dx + c * dy
    grow = math.sqrt(max(1, x * x / rx**2 + y * y / ry**2))
    rx, ry = rx * grow, ry * grow
    root = (rx * ry) ** 2 - (rx * y) ** 2 - (ry * x) ** 2
    k = math.sqrt(max(0, root / ((rx * y) ** 2 + (ry * x) ** 2)))
    k = -k if large == sweep else k
    cx, cy = k * rx * y / ry, -k * ry * x / rx
    mx, my = c * cx - s * cy + (p[0] + q[0]) / 2, s * cx + c * cy + (p[1] + q[1]) / 2
    a = math.atan2((y - cy) / ry, (x - cx) / rx)
    b = math.atan2((-y - cy) / ry, (-x - cx) / rx)
    if sweep and b < a:
        b += 2 * math.pi
    if not sweep and b > a:
        b -= 2 * math.pi
    n = max(2, math.ceil(abs(b - a) / 0.3))
    out = []
    for i in range(1, n + 1):
        t = a + (b - a) * i / n
        u, v = rx * math.cos(t), ry * math.sin(t)
        out.append((c * u - s * v + mx, s * u + c * v + my))
    return out


def flatten(d):
    if d[0] == "O":
        x, y, r = map(float, d[1:].split())
        turns = [2 * math.pi * i / 28 for i in range(29)]
        return [(x + r * math.cos(t), y + r * math.sin(t)) for t in turns]
    tokens = re.findall(r"[A-Za-z]|[-+]?(?:\d*\.\d+|\d+)", d)
    at, out, i, op = (0.0, 0.0), [], 0, ""
    sizes = {"M": 2, "L": 2, "H": 1, "V": 1, "C": 6, "A": 7, "Z": 0}
    while i < len(tokens):
        if tokens[i].isalpha():
            op = tokens[i]
            i += 1
        n = sizes[op.upper()]
        v = [float(t) for t in tokens[i : i + n]]
        i += n
        ox, oy = at if op.islower() else (0.0, 0.0)
        kind = op.upper()
        if kind == "Z":
            out.append(out[0])
            continue
        if kind == "H":
            new = [(ox + v[0], at[1])]
        elif kind == "V":
            new = [(at[0], oy + v[0])]
        elif kind == "A":
            new = arc(at, v[0], v[1], v[2], bool(v[3]), bool(v[4]), (ox + v[5], oy + v[6]))
        elif kind == "C":
            p = [at] + [(ox + v[k], oy + v[k + 1]) for k in (0, 2, 4)]
            new = []
            for k in range(1, 7):
                t = k / 6
                w = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t**3]
                new.append(tuple(sum(a * q[axis] for a, q in zip(w, p)) for axis in (0, 1)))
        else:
            new = [(ox + v[0], oy + v[1])]
        out += new
        at = new[-1]
        if kind == "M":
            op = "l" if op == "m" else "L"
    return out


lines = [
    "// Written by scripts/generate_toolicons.py from lucide-animated (MIT) and Lucide (ISC).",
    "// See assets/LUCIDE-ANIMATED-LICENSE.",
    "",
    "/// The lines of one icon on a 24 unit grid.",
    "pub type Lines = &'static [&'static [[f32; 2]]];",
]
for name, paths in ICONS.items():
    lines += ["", f"pub const {name}: Lines = &["]
    for d in paths:
        points = ", ".join(f"[{x:.2f}, {y:.2f}]" for x, y in flatten(d))
        lines.append(f"    &[{points}],")
    lines.append("];")
target = pathlib.Path(__file__).parent.parent / "src" / "toolicon_data.rs"
target.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
