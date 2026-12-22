"""Classify the complete push or PR merge diff for the native desktop matrix."""
import os
import re
import subprocess
import sys
from pathlib import Path

from release_version import ROOT, changed_paths_since, documentation_only


def docs_only(base: str, head: str, root: Path = ROOT) -> bool:
    """Opt out only on positive evidence. A missing or unreachable base runs all checks."""
    if any(not re.fullmatch(r"[0-9a-f]{40}", sha) or sha == "0" * 40 for sha in (base, head)):
        return False
    try:
        return documentation_only(changed_paths_since(base, head, root))
    except subprocess.CalledProcessError:
        print("Could not compare the event commits; running desktop checks.", file=sys.stderr)
        return False


if __name__ == "__main__":
    skip = docs_only(os.getenv("BASE_SHA", ""), os.getenv("GITHUB_SHA", ""))
    print(f"docs_only={str(skip).lower()}")
