#!/usr/bin/env python3
"""Files a claim under "In progress" in TASKS.md on main, in one step.

    tools/claim.py "what you will do. Files: crates/a/src/{b.rs,c.rs (one call)}"
    tools/claim.py --drop "words of your own claim"

Your working tree, index and branch are not touched: the commit is made on
the newest main and pushed, and tried again if somebody was faster. It stops
first, with nothing pushed, if main has claims your copy of TASKS.md does not
(read them: one may be the same job) or claims that hold the same files.
Repeat with --anyway once you have read them.

The worker's name is its folder's (lw17), or --as NAME. --trailer adds a line
to the end of the commit message.
"""

import argparse
import datetime
import os
import re
import subprocess
import sys
import tempfile

HEAD = "## In progress"


def git(*args, text=None, env=None, check=True):
    r = subprocess.run(["git", *args], input=text, capture_output=True, text=True, timeout=90, env={**os.environ, **(env or {})})
    if check and r.returncode:
        sys.exit(f"git {args[0]}: {r.stderr.strip()}")
    return r if not check else r.stdout


def split(s):
    """`s` at its commas, but not at those inside braces."""
    out, depth, part = [], 0, ""
    for c in s:
        depth += (c == "{") - (c == "}")
        if c == "," and depth == 0:
            out.append(part)
            part = ""
        else:
            part += c
    return [p.strip() for p in [*out, part] if p.strip()]


def expand(path):
    """`a/{b,c/{d,e}}.rs` as the paths it stands for."""
    start = path.find("{")
    if start < 0:
        return [path]
    depth = 0
    for end in range(start, len(path)):
        depth += (path[end] == "{") - (path[end] == "}")
        if depth == 0:
            break
    else:
        return []  # cut short: no guess
    return [p for mid in split(path[start + 1:end]) for p in expand(path[:start] + mid + path[end + 1:])]


def files(claim):
    """Paths a claim names after "Files:"."""
    parts = re.split(r"\bfiles:", claim, maxsplit=1, flags=re.I)
    if len(parts) < 2:
        return set()
    text, before = parts[1], None
    while text != before:  # notes in brackets, the innermost first
        before, text = text, re.sub(r"\([^()]*\)", "", text)
    paths = (p.strip().rstrip(".") for part in split(text) for p in expand(part))
    return {re.sub(r"\s+", "", p) for p in paths if "/" in p or "." in p}


def claims(tasks):
    """Lines of the In progress section that claim something."""
    section = tasks.split(HEAD + "\n", 1)[1].split("\n## ", 1)[0]
    return [line for line in section.splitlines() if re.match(r"\s*- .*\d\d:\d\d UTC", line)]


def add(tasks, line):
    before, after = tasks.split(HEAD + "\n", 1)
    return f"{before}{HEAD}\n{line}\n{after}"


def drop(tasks, who, words):
    mine = [c for c in claims(tasks) if f"({who})" in c and words in c]
    if len(mine) != 1:
        sys.exit(f"{len(mine)} claims of {who} have these words; nothing changed")
    return tasks.replace(mine[0] + "\n", "", 1)


def warnings(now, seen, who, text):
    """Claims on main to read first: new ones, and those on the same files."""
    out, wanted = [], files(text)
    for c in claims(now):
        if f"({who})" in c:
            continue
        shared = sorted(wanted & files(c))
        if c not in seen:
            out.append("NEW   " + c.strip())
        if shared:
            out.append(f"FILES {', '.join(shared)}\n      " + c.strip())
    return out


def push(tasks, parent, message):
    """Whether main now is `parent` plus this TASKS.md."""
    blob = git("hash-object", "-w", "--stdin", text=tasks).strip()
    with tempfile.TemporaryDirectory() as tmp:
        env = {"GIT_INDEX_FILE": os.path.join(tmp, "index")}
        git("read-tree", parent, env=env)
        git("update-index", "--cacheinfo", f"100644,{blob},TASKS.md", env=env)
        tree = git("write-tree", env=env).strip()
    commit = git("commit-tree", tree, "-p", parent, text=message).strip()
    return git("push", "-q", "origin", f"{commit}:refs/heads/main", check=False)


def self_test():
    tasks = f"# T\n\n{HEAD}\n- Claude worker 2 (lw2) 20:30 UTC: A. Files: a/{{b.rs (x, y),c/{{d,e}}.rs}}, f.md (one (two) note)\n- **Rule**, no claim\n## Done\n- old (lw9) 10:00 UTC: z\n"
    two = claims(tasks)
    assert len(two) == 1
    assert files(two[0]) == {"a/b.rs", "a/c/d.rs", "a/c/e.rs", "f.md"}
    assert files("no list") == set() and files("Files: a/{b.rs,c") == set()
    assert warnings(tasks, two, "lw1", "B. Files: x/y.rs") == []
    assert len(warnings(tasks, [], "lw1", "B")) == 1
    assert warnings(tasks, two, "lw1", "B. Files: a/c/e.rs")[0].startswith("FILES a/c/e.rs")
    assert warnings(tasks, [], "lw2", "B. Files: a/c/e.rs") == []
    more = add(tasks, "- Claude worker 1 (lw1) 20:31 UTC: B")
    assert [c[2:17] for c in claims(more)] == ["Claude worker 1", "Claude worker 2"]
    assert drop(more, "lw1", "B") == tasks
    print("claim self-test ok")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("text", nargs="?")
    ap.add_argument("--drop", action="store_true")
    ap.add_argument("--anyway", action="store_true")
    ap.add_argument("--as", dest="who")
    ap.add_argument("--trailer", action="append", default=[])
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    if not a.text or "\n" in a.text:
        ap.error("one line of text, please")
    who = a.who or os.path.basename(git("rev-parse", "--show-toplevel").strip())
    number = re.fullmatch(r"lw(\d+)", who)
    name = f"Claude worker {number[1]} ({who})" if number else f"{who} ({who})"
    seen = claims(git("show", "HEAD:TASKS.md"))
    for attempt in range(6):
        git("fetch", "-q", "origin", "main")
        parent = git("rev-parse", "FETCH_HEAD").strip()
        now = git("show", f"{parent}:TASKS.md")
        if a.drop:
            tasks, title = drop(now, who, a.text), f"{who} gives up a claim"
        else:
            found = [] if a.anyway else warnings(now, seen, who, a.text)
            if found:
                print("\n".join(found))
                sys.exit("\nNot claimed. Read these; then repeat with --anyway if it is still yours to do.")
            at = datetime.datetime.now(datetime.timezone.utc)
            tasks = add(now, f"- {name} {at:%H:%M} UTC: {a.text}")
            title = f"Claim for {who}: " + re.split(r"[:.(]", a.text)[0].strip()[:60]
        if a.dry_run:
            return print(title)
        message = "\n\n".join([title, *(["\n".join(a.trailer)] if a.trailer else [])]) + "\n"
        r = push(tasks, parent, message)
        if r.returncode == 0:
            return print(f"on main: {title}")
        if not re.search(r"rejected|fetch first|cannot lock ref", r.stderr):
            sys.exit(r.stderr.strip())
    sys.exit("main moved six times; try again")


if __name__ == "__main__":
    main()
