"""Raises voidframe's version, which is what makes GitHub build and publish a release.

    python -P tools/bump.py          # 0.1.1 -> 0.1.2
    python -P tools/bump.py minor    # 0.1.1 -> 0.2.0
    python -P tools/bump.py 1.0.0    # exactly this

Commit and push afterwards. Copies already installed then find the new version under
Settings > About > Check for updates.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION = re.compile(r'(name = "voidframe"\nversion = ")(\d+)\.(\d+)\.(\d+)(")')


def main() -> None:
    how = sys.argv[1] if len(sys.argv) > 1 else "patch"
    files = {p: (ROOT / p).read_text(encoding="utf-8") for p in ("Cargo.toml", "Cargo.lock")}
    old = tuple(int(n) for n in VERSION.search(files["Cargo.toml"]).group(2, 3, 4))
    if how == "patch":
        new = (old[0], old[1], old[2] + 1)
    elif how == "minor":
        new = (old[0], old[1] + 1, 0)
    elif re.fullmatch(r"\d+\.\d+\.\d+", how):
        new = tuple(int(n) for n in how.split("."))
    else:
        sys.exit(__doc__)
    if new <= old:
        sys.exit("The new version has to be higher than {}.{}.{}.".format(*old))
    text = "{}.{}.{}".format(*new)
    for path, content in files.items():
        content, count = VERSION.subn(rf"\g<1>{text}\g<5>", content)
        if count != 1:
            sys.exit(f"Couldn't find voidframe's version in {path}.")
        (ROOT / path).write_text(content, encoding="utf-8", newline="\n")
    print(f"voidframe is now {text}. Commit and push to release it.")


if __name__ == "__main__":
    main()
