"""Checks run by the git hooks in this folder. Turn them on once per clone:

    git config core.hooksPath .githooks

A commit or push is stopped only by:
  * a secret (gitleaks, when it is installed: https://github.com/gitleaks/gitleaks)
  * a file that never belongs in this repository (local settings, data, keys)
  * a value from an optional private list kept outside the repository

Everything else on the private list only prints a warning. `git commit --no-verify` skips the checks.

    python .githooks/guard.py staged           what is about to be committed
    python .githooks/guard.py message <file>   a commit message
    python .githooks/guard.py push             what is about to be pushed (refs on stdin)
    python .githooks/guard.py list             tests the private list against every tracked file

The private list is named by `git config hooks.privateWords <file>`. One entry per line, matched without
regard to case: `text` stops a commit, `warn: text` warns, `regex:` before the text makes it a pattern,
`#` starts a comment.
"""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

ZERO = "0" * 40
SHOWN = 12

# Local settings, data and keys. Notes and planning files are kept outside the repository.
PRIVATE_FILES = re.compile(
    r"""(^|/)\.env(\.(?!example$)[^/]*)?$
      | ^(settings|repos|users|settings-link|repos-link)\.json$
      | ^(data|private|logs|devnotes)/
      | (^|/)(devnotes|backlog)/
      | \.(key|pem|p12|pfx|keystore)$
      | (^|/)[^/]*(project-memory|session-log|chat-logs|done-log|handoff|backlog)[^/]*\.md$
    """, re.VERBOSE | re.IGNORECASE)


def git(*args: str) -> str:
    out = subprocess.run(["git", *args], capture_output=True)
    return out.stdout.decode("utf-8", "replace")


class Report:
    def __init__(self) -> None:
        self.stops: list[str] = []
        self.warnings: list[str] = []

    def finish(self, what: str) -> int:
        # The reason comes first: git front ends often show only the first line.
        if self.stops:
            print(f"{what} stopped: {self.stops[0]}", file=sys.stderr)
            for line in self.stops[1:SHOWN]:
                print(f"  also: {line}", file=sys.stderr)
            if len(self.stops) > SHOWN:
                print(f"  and {len(self.stops) - SHOWN} more", file=sys.stderr)
            print("Nothing was changed. If this is a false alarm, --no-verify skips the check.", file=sys.stderr)
        for line in self.warnings[:SHOWN]:
            print(f"warning: {line}", file=sys.stderr)
        if len(self.warnings) > SHOWN:
            print(f"warning: and {len(self.warnings) - SHOWN} more", file=sys.stderr)
        return 1 if self.stops else 0


class Words:
    """The private list: (entry as written, pattern, stops a commit)."""

    def __init__(self) -> None:
        self.entries: list[tuple[str, re.Pattern, bool]] = []
        path = git("config", "--get", "hooks.privateWords").strip()
        if not path:
            return
        if not os.path.isfile(path):
            print(f"warning: the private list {path} is missing, so it isn't checked", file=sys.stderr)
            return
        with open(path, encoding="utf-8") as fh:
            for raw in fh:
                text = raw.strip()
                if not text or text.startswith("#"):
                    continue
                stops = not text.startswith("warn:")
                text = text.removeprefix("warn:").strip()
                pattern = text[6:] if text.startswith("regex:") else re.escape(text)
                self.entries.append((text, re.compile(pattern, re.IGNORECASE), stops))

    def scan(self, line: str, where: str, report: Report) -> None:
        for _, pattern, stops in self.entries:
            if hit := pattern.search(line):
                (report.stops if stops else report.warnings).append(f'"{hit.group()}" in {where}: {line.strip()[:100]}')


def added_lines(diff: str):
    """(file, line number, text) for every added line of a diff made with -U0."""
    path, number = None, 0
    for line in diff.split("\n"):
        if line.startswith("+++ "):
            path = line[6:].strip() if line.startswith("+++ b/") else None
        elif line.startswith("@@"):
            number = int(re.search(r"\+(\d+)", line).group(1))
        elif line.startswith("+") and path is not None:
            yield path, number, line[1:]
            number += 1


def check_changes(diff: str, new_files: list[str], words: Words, report: Report) -> None:
    for path in new_files:
        if PRIVATE_FILES.search(path):
            report.stops.append(f"{path} is a private file")
        words.scan(path, "a file name", report)
    if words.entries:
        for path, number, text in added_lines(diff):
            words.scan(text, f"{path}:{number}", report)


def check_secrets(args: list[str], report: Report) -> None:
    exe = shutil.which("gitleaks")
    if not exe:
        links = os.path.join(os.environ.get("LOCALAPPDATA", ""), "Microsoft", "WinGet", "Links", "gitleaks.exe")
        exe = links if os.path.isfile(links) else None
    if not exe:
        print("warning: gitleaks isn't installed, so secrets aren't checked", file=sys.stderr)
        return
    handle, out = tempfile.mkstemp(suffix=".json")
    os.close(handle)
    try:
        run = subprocess.run([exe, "git", *args, "--no-banner", "--redact", "--report-format", "json", "--report-path", out],
                             capture_output=True, text=True, encoding="utf-8", errors="replace")
        with open(out, encoding="utf-8") as fh:
            found = json.loads(fh.read() or "[]")
    except (OSError, ValueError):
        found, run = [], None
    finally:
        os.remove(out)
    for leak in found:
        report.stops.append(f"possible secret ({leak['RuleID']}) in {leak['File']}:{leak['StartLine']}")
    if not found and (run is None or run.returncode):
        print("warning: gitleaks couldn't run, so secrets weren't checked", file=sys.stderr)


def names(text: str) -> list[str]:
    return [n for n in text.split("\0") if n]


def staged() -> int:
    report = Report()
    new = names(git("diff", "--cached", "--name-only", "-z", "--diff-filter=ACR"))
    check_changes(git("diff", "--cached", "-U0", "--no-color", "--no-ext-diff"), new, Words(), report)
    check_secrets(["--pre-commit", "--staged"], report)
    return report.finish("Commit")


def message(path: str) -> int:
    report, words = Report(), Words()
    with open(path, encoding="utf-8", errors="replace") as fh:
        for line in fh:
            if not line.startswith("#"):
                words.scan(line, "the commit message", report)
    return report.finish("Commit")


def push() -> int:
    report, words = Report(), Words()
    for ref in sys.stdin.read().splitlines():
        parts = ref.split()
        if len(parts) != 4 or parts[1] == ZERO:
            continue
        # Commits GitHub doesn't have yet, whichever branch they arrive on.
        commits = git("rev-list", parts[1], "--not", "--remotes").split()
        for sha in commits:
            for line in git("log", "-1", "--format=%B", sha).splitlines():
                words.scan(line, f"the message of {sha[:7]}", report)
            new = names(git("show", "--format=", "--name-only", "-z", "--diff-filter=ACR", sha))
            check_changes(git("show", "-U0", "--no-color", "--no-ext-diff", "--format=", sha), new, words, report)
        if commits:
            check_secrets([f"--log-opts={parts[1]} --not --remotes"], report)
    report.warnings.clear()     # already shown when the commit was made
    return report.finish("Push")


def list_check() -> int:
    """Which entries match today's files. One that stops commits should match nothing."""
    words = Words()
    counts = {text: 0 for text, _, _ in words.entries}
    first: dict[str, str] = {}
    for path in names(git("ls-files", "-z")):
        if PRIVATE_FILES.search(path):
            print(f"tracked file looks private: {path}")
        try:
            with open(path, encoding="utf-8") as fh:
                lines = fh.read().split("\n")
        except (OSError, UnicodeDecodeError):
            continue
        for number, line in enumerate(lines, 1):
            for text, pattern, _ in words.entries:
                if pattern.search(line):
                    counts[text] += 1
                    first.setdefault(text, f"{path}:{number}")
    for text, _, stops in words.entries:
        print(f"{'stops' if stops else 'warns'}  {counts[text]:4} matches  {text}" + (f"  ({first[text]})" if text in first else ""))
    return 1 if any(stops and counts[text] for text, _, stops in words.entries) else 0


def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")
    args = sys.argv[1:]
    if args == ["staged"]:
        return staged()
    if len(args) == 2 and args[0] == "message":
        return message(args[1])
    if args == ["push"]:
        return push()
    if args == ["list"]:
        return list_check()
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main())
