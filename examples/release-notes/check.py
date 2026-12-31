"""发布说明这条流程用的脚本：取提交、核对归类、核对成稿。没通过就把哪里不对打印出来，退出码 1。"""

import json
import re
import subprocess
import sys
from pathlib import Path

COMMITS = Path(".release/commits.json")
GROUPS = Path(".release/groups.json")
NOTES = Path("RELEASE_NOTES.md")


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True, check=False)


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def collect():
    """上一个 tag 之后的提交。一个 tag 都没有时，取全部提交。"""
    tag = git("describe", "--tags", "--abbrev=0")
    since = tag.stdout.strip() if tag.returncode == 0 else ""
    span = f"{since}..HEAD" if since else "HEAD"
    log = git("log", "--reverse", "--no-merges", "--format=%h%x1f%s%x1f%b%x1e", span)
    rows = [r.strip("\n").split("\x1f") for r in log.stdout.split("\x1e") if r.strip()]
    if not rows:
        return [f"{since or '仓库'} 之后没有新的提交"]
    commits = [{"hash": h, "subject": s, "body": b.strip()} for h, s, b in rows]
    COMMITS.parent.mkdir(exist_ok=True)
    COMMITS.write_text(json.dumps(commits, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"{since or '没有 tag，从头'}开始，共 {len(commits)} 个提交")
    return []


def groups():
    """每个提交正好归一次类。"""
    want = [c["hash"] for c in load(COMMITS)]
    got = [g["hash"] for g in load(GROUPS)]
    return (
        [f"{h} 没有归类" for h in want if h not in got]
        + [f"{h} 不在这次的提交里" for h in got if h not in want]
        + [f"{h} 归了不止一次" for h in sorted(set(got)) if got.count(h) > 1]
    )


def entries():
    """成稿里的每一条：以「- 」开头的一行，连同后面缩进的行。"""
    return re.findall(r"^- .*(?:\n[ \t]+\S.*)*", NOTES.read_text(encoding="utf-8"), re.M)


def refs():
    """该写的都写了，不该写的没写，每条都带真实的提交号。"""
    kind = {g["hash"]: g["group"] for g in load(GROUPS)}
    bad, seen = [], set()
    for e in entries():
        found = re.findall(r"\b[0-9a-f]{7,40}\b", e)
        first = e.splitlines()[0]
        if not found:
            bad.append(f"没带提交号：{first}")
        for h in found:
            seen.add(h)
            if h not in kind:
                bad.append(f"{h} 不是这次的提交：{first}")
            elif kind[h] == "不写":
                bad.append(f"{h} 归在「不写」，不该出现：{first}")
    return bad + [f"{h}（{k}）没有写进去" for h, k in kind.items() if k != "不写" and h not in seen]


def migrate():
    """每个不兼容的提交，至少有一条写了怎么迁移。它顺带加了别的功能时，那一条不用写。"""
    done = {
        h
        for e in entries()
        if re.search(r"迁移：\s*\S", e)
        for h in re.findall(r"\b[0-9a-f]{7,40}\b", e)
    }
    return [f"没写怎么迁移：{g['hash']}" for g in load(GROUPS) if g["group"] == "不兼容" and g["hash"] not in done]


problems = {"collect": collect, "groups": groups, "refs": refs, "migrate": migrate}[sys.argv[1]]()
for p in problems:
    print(p)
sys.exit(1 if problems else 0)
