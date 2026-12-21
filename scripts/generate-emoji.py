#!/usr/bin/env python3
"""Generate the pinned Unicode Emoji 18.0 base catalog and tone variants."""

import argparse
import hashlib
import sys
import urllib.request
from pathlib import Path

SOURCE_URL = "https://www.unicode.org/Public/18.0.0/emoji/emoji-test.txt"
SOURCE_SHA256 = "8f3735cda1f92a779d78af67cf86066bb1f07143dc22f2ac29394d9bc57ab21a"
EXPECTED_BASES = 1923
EXPECTED_VARIANTS = 2040
TONES = set(range(0x1F3FB, 0x1F400))
GROUPS = {
    "Smileys & Emotion", "People & Body", "Animals & Nature", "Food & Drink",
    "Travel & Places", "Activities", "Objects", "Symbols", "Flags",
}
ALIASES = {
    "🫱‍🫲": "🤝", "🧑‍🐰‍🧑": "👯", "👨‍🐰‍👨": "👯‍♂️",
    "👩‍🐰‍👩": "👯‍♀️", "🧑‍🫯‍🧑": "🤼", "👨‍🫯‍👨": "🤼‍♂️",
    "👩‍🫯‍👩": "🤼‍♀️", "👩‍🤝‍👩": "👭", "👩‍🤝‍👨": "👫",
    "👨‍🤝‍👨": "👬", "🧑‍❤‍💋‍🧑": "💏", "🧑‍❤‍🧑": "💑",
}


def normalize(sequence):
    return "".join(c for c in sequence if ord(c) not in TONES and ord(c) != 0xFE0F)


def parse(data):
    groups = []
    bases = []
    variants = []
    seen = set()
    group = None
    for line in data.decode("utf-8").splitlines():
        if line.startswith("# group:"):
            group = line[len("# group:"):].strip()
            if group not in GROUPS and group != "Component":
                raise ValueError(f"unexpected category: {group}")
            if group in GROUPS and group not in groups:
                groups.append(group)
            continue
        if line.startswith("#"):
            continue
        if ";" not in line:
            continue
        sequence, rest = (part.strip() for part in line.split(";", 1))
        status = rest.split("#", 1)[0].strip()
        if status != "fully-qualified":
            continue
        if group == "Component":
            raise ValueError(f"unexpected fully-qualified Component record: {line}")
        emoji = "".join(chr(int(value, 16)) for value in sequence.split())
        if emoji in seen:
            raise ValueError(f"duplicate sequence: {emoji}")
        seen.add(emoji)
        entry = (group, emoji)
        (variants if any(ord(c) in TONES for c in emoji) else bases).append(entry)
    if set(groups) != GROUPS or len(groups) != 9:
        raise ValueError(f"unexpected categories/order: {groups}")
    if len(bases) != EXPECTED_BASES or len(variants) != EXPECTED_VARIANTS:
        raise ValueError(f"wrong counts: {len(bases)} bases, {len(variants)} variants")
    return groups, bases, variants, seen


def generate(data):
    groups, bases, variants, qualified = parse(data)
    lookup = {}
    for group, base in bases:
        key = normalize(base)
        if key in lookup:
            raise ValueError(f"non-unique base key: {key}")
        lookup[key] = (group, base)
    aliases = {normalize(k): normalize(v) for k, v in ALIASES.items()}
    assigned = {base: [] for _, base in bases}
    used_aliases = set()
    for _, variant in variants:
        key = normalize(variant)
        target = key
        if target not in lookup and key in aliases:
            target = aliases[key]
            used_aliases.add(key)
        if target not in lookup:
            raise ValueError(f"unresolved variant: {variant}")
        assigned[lookup[target][1]].append(variant)
    if used_aliases != set(aliases):
        raise ValueError(f"missing or unused aliases: {set(aliases) - used_aliases}")
    lines = [f"# Unicode Emoji 18.0", f"# Source: {SOURCE_URL}",
             "# Copyright © 2026 Unicode, Inc.",
             "# https://www.unicode.org/terms_of_use.html", ""]
    for group in groups:
        lines.append(f"# {group}")
        lines.append(" ".join(base for category, base in bases if category == group))
        lines.append("")
    catalog = "\n".join(lines).rstrip() + "\n"
    tsv_lines = [f"# Unicode Emoji 18.0", f"# Source: {SOURCE_URL}",
                 "# Copyright © 2026 Unicode, Inc.",
                 "# https://www.unicode.org/terms_of_use.html"]
    for _, base in bases:
        if assigned[base]:
            tsv_lines.append("\t".join([base, *assigned[base]]))
    tsv = "\n".join(tsv_lines) + "\n"
    union = set(assigned)
    union.update(v for values in assigned.values() for v in values)
    if union != qualified:
        raise ValueError("generated union differs from fully-qualified source")
    return catalog, tsv


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    try:
        data = args.input.read_bytes() if args.input else urllib.request.urlopen(SOURCE_URL, timeout=15).read()
        digest = hashlib.sha256(data).hexdigest()
        if digest != SOURCE_SHA256:
            raise ValueError(f"source checksum mismatch: {digest}")
        catalog, tsv = generate(data)
        outputs = [(root / "ui/emoji/emoji.txt", catalog),
                   (root / "ui/emoji/emoji-variants.tsv", tsv)]
        if args.check:
            failed = False
            for path, expected in outputs:
                if not path.exists() or path.read_bytes() != expected.encode("utf-8"):
                    print(f"mismatch: {path}", file=sys.stderr)
                    failed = True
            return int(failed)
        for path, content in outputs:
            path.write_bytes(content.encode("utf-8"))
        return 0
    except (OSError, UnicodeError, ValueError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
