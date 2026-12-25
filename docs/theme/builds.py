import json
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
TAG = re.compile(r"(\d+(?:\.\d+)*)-build\.(\d+)")


def git(*args):
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, check=True, encoding="utf-8").stdout


# Lists every tagged build with its commits since the build before it.
def builds():
    versions = {}
    for match in map(TAG.fullmatch, git("tag", "-l").splitlines()):
        if match:
            versions.setdefault(match[1], []).append(int(match[2]))
    for version, numbers in versions.items():
        older = None
        for number in sorted(numbers):
            tag = f"{version}-build.{number}"
            span = [f"{older}..{tag}"] if older else ["-1", tag]
            commit, date = git("log", "-1", "--format=%H %cI", tag).split()
            changes = git("log", "--no-merges", "--format=%s", *span).splitlines()
            yield {"tag": tag, "commit": commit, "date": date, "changes": changes}
            older = tag


found = list(builds())
if not found:
    sys.exit("there are no build tags, fetch them first")
Path(sys.argv[1]).write_text(json.dumps(found), encoding="utf-8")
print(f"{len(found)} builds in the history")
