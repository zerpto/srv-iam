#!/usr/bin/env python3
"""The one version of the repository: the extension, the service, the frontend and the image.

    python3 scripts/version.py                  print it
    python3 scripts/version.py set 0.2.0        write it everywhere
    python3 scripts/version.py check            fail unless every file has the same one
    python3 scripts/version.py check 0.2.0      fail unless every file has this one

manifest.yaml is the source; the other files follow it. The backend serves it at /manifest.yaml.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Each place the version is written: a file and a pattern whose second group is the version.
PLACES = [
    ("manifest.yaml", r'^(version: ")([^"]+)'),
    ("service/Cargo.toml", r'^(\[package\]\nname = "zerpto-iam"\nversion = ")([^"]+)'),
    ("service/migration/Cargo.toml", r'^(\[package\]\nname = "zerpto-iam-migration"\nversion = ")([^"]+)'),
    # The lockfile records the version of the repository's own crates; `--locked` builds need it.
    ("service/Cargo.lock", r'^(name = "zerpto-iam"\nversion = ")([^"]+)'),
    ("service/Cargo.lock", r'^(name = "zerpto-iam-migration"\nversion = ")([^"]+)'),
    ("federation/package.json", r'^(  "version": ")([^"]+)'),
]

# https://semver.org: MAJOR.MINOR.PATCH with an optional pre-release.
VERSION = re.compile(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?")


def find(path: str, pattern: str) -> re.Match:
    matches = list(re.finditer(pattern, (ROOT / path).read_text(encoding="utf-8"), re.M))
    if len(matches) != 1:
        sys.exit(f"{path}: expected one match of {pattern!r}, found {len(matches)}")
    return matches[0]


def check(expected: str) -> None:
    wrong = [
        f"{path}: {found}"
        for path, pattern in PLACES
        if (found := find(path, pattern).group(2)) != expected
    ]
    if wrong:
        sys.exit(f"Expected version {expected}, but:\n  " + "\n  ".join(wrong))
    print(expected)


def write(version: str) -> None:
    if not VERSION.fullmatch(version):
        sys.exit(f"{version!r} is not a version, such as 1.2.3 or 1.2.3-rc.1")
    # Every place is found before any file changes.
    for path, pattern in PLACES:
        find(path, pattern)
    for path, pattern in PLACES:
        match = find(path, pattern)
        text = match.string
        (ROOT / path).write_text(
            text[: match.start(2)] + version + text[match.end(2) :], encoding="utf-8"
        )
    check(version)


def main(args: list[str]) -> None:
    source = find(*PLACES[0]).group(2)
    match args:
        case []:
            print(source)
        case ["check"]:
            check(source)
        case ["check", expected]:
            check(expected)
        case ["set", version]:
            write(version)
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
