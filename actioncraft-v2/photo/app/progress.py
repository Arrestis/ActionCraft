# ActionCraft V2. Copyright (C) 2026-2027 Arrestis and contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Turns the status lines of a job into a fraction from 0 to 1 for the progress bar."""
import re


def inner(t):
    """How far through one sculpt, from its own status line."""
    t = t.lower()
    if m := re.search(r"step (\d+) of (\d+)", t):
        return .05 + .65 * int(m[1]) / int(m[2])
    if m := re.search(r"measuring the shape, (\d+)%", t):
        return .70 + .10 * int(m[1]) / 100
    if m := re.search(r"fine detail, (\d+)%", t):
        return .80 + .15 * int(m[1]) / 100
    if m := re.search(r"carving, (\d+)%", t):
        return int(m[1]) / 100
    return .96 if "lining it up" in t or "choosing" in t or "cleaning" in t else None


ENDS = (("Joining the sections", .90), ("Thinning", .94), ("Saving", .98), ("Done", 1))


def fraction(text, before=0.0):
    """None means: busy, but it cannot be measured."""
    if m := re.search(r"([\d.]+) of ([\d.]+) GB", text):
        return float(m[1]) / max(float(m[2]), .01)          # a download has a bar of its own
    for start, at in ENDS:
        if text.startswith(start):
            return max(before, at)
    if m := re.search(r"\(section (\d+) of (\d+)\)(?:, try (\d+) of (\d+))?", text):
        part, parts, go, goes = int(m[1]), int(m[2]), int(m[3] or 1), int(m[4] or 1)
        return max(before, .9 * min(1, (part - 1 + (go - 1 + (inner(text) or 0)) / goes) / max(parts, part)))
    at = inner(text)
    return max(before, .9 * at) if at is not None else before or None
