#!/usr/bin/env python3
"""Write home.txt from a device profile dump, minus rules that libraries already ship.

See "Release build" in docs/mobile-development.md for how to record the dump.
"""
import re
import sys
from pathlib import Path

app = Path(__file__).resolve().parent.parent / "composeApp"
library_rules = app / (
    "build/intermediates/r8_art_profile/release/"
    "expandReleaseArtProfileWildcards/baseline-prof.txt"
)


def parse(path: Path) -> dict[str, set[str]]:
    """Map each class or method to its hot (H), startup (S) and post-startup (P) flags."""
    rules: dict[str, set[str]] = {}
    for line in path.read_text().splitlines():
        if match := re.match(r"([HSP]*)(L.*)", line):
            rules.setdefault(match[2], set()).update(match[1])
    return rules


shipped = parse(library_rules)
rules = [
    "".join(flag for flag in "HSP" if flag in flags) + name
    for name, flags in sorted(parse(Path(sys.argv[1])).items())
    # R8 never sees the synthetic classes that D8 generates for unminified builds.
    if "$$ExternalSynthetic" not in name
    and not (name in shipped and flags <= shipped[name])
]
output = app / "src/androidMain/baselineProfiles/home.txt"
output.write_text("\n".join(rules) + "\n")
print(f"{len(rules)} rules written to {output}")
