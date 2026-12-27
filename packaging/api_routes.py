"""Compare the server's routes (backend/server/src/main.rs) with the ones the page knows (frontend-v2/src/api/routes.ts).

    python packaging/api_routes.py        exit 1 if a route is missing on either side
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
METHODS = {"read": "get", "write": "post", "get": "get", "post": "post", "patch": "patch", "delete": "delete"}


def served() -> set[tuple[str, str]]:
    text = (ROOT / "backend/server/src/main.rs").read_text(encoding="utf-8")
    text = text[text.index("fn routes()"):]
    text = text[:text.index("\n}\n")]
    out = set()
    for path, how in re.findall(r'\.route\("(/api/[^"]*)", (.*)\)\n', text):
        out |= {(METHODS[word], path) for word in re.findall(r"\b(read|write|get|post|patch|delete)\((?:ours\()?\w+::", how)}
    return out


def described() -> set[tuple[str, str]]:
    text = (ROOT / "frontend-v2/src/api/routes.ts").read_text(encoding="utf-8")
    out = set()
    for path, rest in re.findall(r'^  "(/api/[^"]*)": \{ (.*)$', text, re.M):
        depth, word = 0, ""
        for c in rest:
            if depth == 0 and c == ":":
                out.add((word.strip(" ;}"), path))
                word = ""
            depth += c in "{(["
            depth -= c in "})]"
            word = word + c if depth == 0 and c not in "}" else ""
    return out


def main() -> int:
    ours, theirs = served(), described()
    for title, some in (("Not in routes.ts", ours - theirs), ("Not in the server", theirs - ours)):
        for method, path in sorted(some, key=lambda r: r[1]):
            print(f"{title}: {method.upper()} {path}")
    print(f"{len(ours)} routes in the server, {len(theirs)} in routes.ts")
    return int(ours != theirs)


if __name__ == "__main__":
    sys.exit(main())
