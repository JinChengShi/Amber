#!/usr/bin/env python3
"""Generate Android VectorDrawable resources for the sound-effect icons.

The icons are copied from the desktop renderer (ui/icons.js, FX_P) so Android's
音效 picker / 音效 page show the same gold effect glyphs as Windows / macOS.
Run from the repository root:  python scripts/gen_fx_vectors.py
"""

import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "ui", "icons.js")
OUT_DIR = os.path.join(
    ROOT, "android", "app", "src", "main", "res", "drawable"
)

# Linear gradient used by the desktop #fxGold paint (index.html).
GOLD = ("#FFE2AA", "#E3A552", "#B5742E")

ATTR_RE = re.compile(r'([\w-]+)="([^"]*)"')
EL_RE = re.compile(r"<(\w+)([^>]*?)/?>")
TRANSFORM_RE = re.compile(
    r"rotate\(\s*(-?[\d.]+)(?:[\s,]+(-?[\d.]+)[\s,]+(-?[\d.]+))?\s*\)"
)


def num(text: str) -> float:
    return float(text)


def fmt(value: float) -> str:
    text = f"{value:.3f}".rstrip("0").rstrip(".")
    return "0" if text in ("", "-0") else text


def shape_to_path(tag: str, a: dict) -> str:
    if tag == "path":
        return a["d"]
    if tag == "circle":
        cx, cy, r = num(a.get("cx", 0)), num(a.get("cy", 0)), num(a["r"])
        return (
            f"M{fmt(cx - r)},{fmt(cy)} "
            f"a{fmt(r)},{fmt(r)} 0 1,0 {fmt(2 * r)},0 "
            f"a{fmt(r)},{fmt(r)} 0 1,0 {fmt(-2 * r)},0 Z"
        )
    if tag == "ellipse":
        cx, cy = num(a.get("cx", 0)), num(a.get("cy", 0))
        rx, ry = num(a["rx"]), num(a["ry"])
        return (
            f"M{fmt(cx - rx)},{fmt(cy)} "
            f"a{fmt(rx)},{fmt(ry)} 0 1,0 {fmt(2 * rx)},0 "
            f"a{fmt(rx)},{fmt(ry)} 0 1,0 {fmt(-2 * rx)},0 Z"
        )
    if tag == "rect":
        x, y = num(a.get("x", 0)), num(a.get("y", 0))
        w, h = num(a["width"]), num(a["height"])
        rx = num(a.get("rx", a.get("ry", 0)))
        if rx <= 0:
            return (
                f"M{fmt(x)},{fmt(y)} H{fmt(x + w)} V{fmt(y + h)} "
                f"H{fmt(x)} Z"
            )
        rx = min(rx, w / 2, h / 2)
        r = fmt(rx)
        return (
            f"M{fmt(x + rx)},{fmt(y)} H{fmt(x + w - rx)} "
            f"A{r},{r} 0 0 1 {fmt(x + w)},{fmt(y + rx)} "
            f"V{fmt(y + h - rx)} "
            f"A{r},{r} 0 0 1 {fmt(x + w - rx)},{fmt(y + h)} "
            f"H{fmt(x + rx)} "
            f"A{r},{r} 0 0 1 {fmt(x)},{fmt(y + h - rx)} "
            f"V{fmt(y + rx)} "
            f"A{r},{r} 0 0 1 {fmt(x + rx)},{fmt(y)} Z"
        )
    raise ValueError(f"unsupported element <{tag}>")


def paint_attr(kind: str, value: str) -> tuple:
    """Returns (solid_color, is_gold)."""
    if value.startswith("url("):
        return None, True
    if value == "currentColor":
        return "#FFFFFFFF", False
    return value, False


def gradient_block(kind: str, indent: str) -> str:
    start, center, end = GOLD
    inner = indent + "    "
    return (
        f'{indent}<aapt:attr name="android:{kind}">\n'
        f'{inner}<gradient android:type="linear"\n'
        f'{inner}    android:startX="0" android:startY="0"\n'
        f'{inner}    android:endX="21.6" android:endY="24"\n'
        f'{inner}    android:startColor="{start}"\n'
        f'{inner}    android:centerColor="{center}"\n'
        f'{inner}    android:endColor="{end}" />\n'
        f"{indent}</aapt:attr>"
    )


def element_to_xml(tag: str, attrs: str, indent: str) -> str:
    a = dict(ATTR_RE.findall(attrs))
    d = shape_to_path(tag, a)
    opacity = float(a.get("opacity", 1))

    # fxIcon() renders every glyph under <svg fill="none">, so an omitted fill means no fill.
    fill = a.get("fill", "none")
    stroke = a.get("stroke")
    fill_alpha = float(a.get("fill-opacity", 1)) * opacity
    stroke_alpha = float(a.get("stroke-opacity", 1)) * opacity

    lines = [f'{indent}<path', f'{indent}    android:pathData="{d}"']
    aapt_blocks = []

    if fill != "none":
        color, gold = paint_attr("fillColor", fill)
        if gold:
            aapt_blocks.append(gradient_block("fillColor", indent + "    "))
        else:
            lines.append(f'{indent}    android:fillColor="{color}"')
        if fill_alpha < 0.999:
            lines.append(f'{indent}    android:fillAlpha="{fmt(fill_alpha)}"')

    if stroke and stroke != "none":
        color, gold = paint_attr("strokeColor", stroke)
        if gold:
            aapt_blocks.append(gradient_block("strokeColor", indent + "    "))
        else:
            lines.append(f'{indent}    android:strokeColor="{color}"')
        lines.append(
            f'{indent}    android:strokeWidth="{fmt(num(a.get("stroke-width", 1)))}"'
        )
        cap = a.get("stroke-linecap", "butt")
        lines.append(f'{indent}    android:strokeLineCap="{cap}"')
        join = a.get("stroke-linejoin", "miter")
        lines.append(f'{indent}    android:strokeLineJoin="{join}"')
        if stroke_alpha < 0.999:
            lines.append(
                f'{indent}    android:strokeAlpha="{fmt(stroke_alpha)}"'
            )

    if not aapt_blocks:
        lines[-1] += " />"
        return "\n".join(lines)

    lines.append(f"{indent}>")
    lines.extend(aapt_blocks)
    lines.append(f"{indent}</path>")
    return "\n".join(lines)


def convert(name: str, body: str) -> str:
    out = [
        '<?xml version="1.0" encoding="utf-8"?>',
        "<!-- Generated by scripts/gen_fx_vectors.py from ui/icons.js (FX_P); do not edit by hand. -->",
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"',
        '    xmlns:aapt="http://schemas.android.com/aapt"',
        '    android:width="24dp"',
        '    android:height="24dp"',
        '    android:viewportWidth="24"',
        '    android:viewportHeight="24">',
    ]
    for tag, attrs in EL_RE.findall(body):
        a = dict(ATTR_RE.findall(attrs))
        transform = a.get("transform")
        if transform:
            m = TRANSFORM_RE.search(transform)
            angle = m.group(1)
            cx = m.group(2) or "12"
            cy = m.group(3) or "12"
            out.append(
                f'    <group android:rotation="{angle}" '
                f'android:pivotX="{cx}" android:pivotY="{cy}">'
            )
            out.append(element_to_xml(tag, attrs, "        "))
            out.append("    </group>")
        else:
            out.append(element_to_xml(tag, attrs, "    "))
    out.append("</vector>")
    return "\n".join(out) + "\n"


def main() -> None:
    src = open(SRC, encoding="utf-8").read()
    start = src.index("const FX_P = {")
    end = src.index("\n};", start)
    block = src[start:end]

    entries = re.findall(r"(?:'([\w]+)'|([\w]+)):\s*'([^']*)'", block)
    os.makedirs(OUT_DIR, exist_ok=True)
    names = []
    for quoted, bare, body in entries:
        name = quoted or bare
        xml = convert(name, body)
        res_name = "fx_off" if name == "fx_off" else f"fx_{name}"
        path = os.path.join(OUT_DIR, f"{res_name}.xml")
        with open(path, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(xml)
        names.append(name)
    print(f"wrote {len(names)} drawables: {', '.join(names)}")


if __name__ == "__main__":
    main()
