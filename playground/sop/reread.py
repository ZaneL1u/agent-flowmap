"""独立复判之前，来信和日志有没有重新整份读过。用法：python3 -I sop/reread.py [模型…]

记录里只有命令，没有输出。所以把每次运行的命令照原来的顺序，在一次性目录里重放一遍，
看哪条命令真的把哪张工单的来信、日志打印了出来，再和结论、复判写出来的先后对一对：

- solo、sub：要在这张的结论写出来之后、复判写出来之前读过；
- flow：要由做这张复判的那个 Agent 在写之前读过。

同一轮里发出的命令，模型还没看到输出，不算读过；超过 3 万字符的部分当时就没给模型看，也不算。
重放不联网，只能写一次性目录，只支持 macOS（用 sandbox-exec）。
"""

import collections
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
LOGS = Path.home() / ".cache/flowmap-bench/logs"
SHOWN = 30_000


def cases(n, seed, to):
    """造出和当时一样的材料。"""
    code = f"import {{ makeCases }} from {json.dumps(str(HERE / 'cases.ts'))}; makeCases({json.dumps(str(to))}, {seed}, {n})"
    subprocess.run(["bun", "-e", code], check=True, stdout=subprocess.DEVNULL)


def replay(log):
    n, seed, arm = re.match(r"n(\d+)-s(\d+)-(\w+)", log.stem).groups()
    base = Path(tempfile.mkdtemp(prefix="flowmap-reread-")).resolve()
    root = base / "work"
    cases(int(n), int(seed), root)
    (base / "tmp").mkdir()
    saved = log.with_suffix("")
    ids = sorted(p.stem for p in (root / "tickets").glob("*.md"))
    body = {
        (d, t): [x for x in (root / d / f"{t}.{ext}").read_text().split("\n") if len(x) > 12]
        for t in ids for d, ext in (("tickets", "md"), ("logs", "txt"))
    }
    # 流程会先列出工单，两边都会对比、汇总；少了这几个文件，`cat list.json && cat …` 后半句就不跑了
    (root / "list.json").write_text(json.dumps([{"id": t} for t in ids]))
    for f in ("conflicts.json", "summary.csv"):
        if (saved / f).exists():
            shutil.copy(saved / f, root / f)
    rule = (
        "(version 1)(allow default)(deny network*)(deny file-write*)"
        f'(allow file-write* (subpath "{base}") (subpath "/dev"))'
        f'(deny file-read* (subpath "{LOGS.parent}"))'
    )
    env = {"PATH": os.environ["PATH"], "HOME": str(base), "TMPDIR": str(base / "tmp"), "LANG": "en_US.UTF-8"}
    turn, wrote, reads, lost = collections.Counter(), {}, [], 0
    for k, line in enumerate(log.read_text().split("\n")):
        if not line:
            continue
        e = json.loads(line)
        who = e["step"]
        if e["type"] == "use":
            turn[who] += 1
        files = e.get("files", []) if e["type"] == "wrote" else []
        if e["type"] == "cmd" and e["text"].startswith("写 "):
            files = re.findall(r"(?:decisions|reviews)/T\d{6}\.json", e["text"])
        for f in files:
            wrote.setdefault(f, (k, who, turn[who]))
        if e["type"] != "cmd" or e["text"].startswith(("写 ", "派子 Agent ")):
            continue
        # 当时写出来的内容没有记录，用最后的结果顶上，免得检查脚本先失败、后面的命令没跑
        for d in ("decisions", "replies", "reviews"):
            if (saved / d).is_dir():
                shutil.copytree(saved / d, root / d, dirs_exist_ok=True)
        cmd = re.sub(r"(?:/private)?/var/folders/\S*?/work", str(root), e["text"])
        cmd = re.sub(r"(?<![\w.-])(?:/private)?/tmp/", f"{base}/tmp/", cmd)
        try:
            r = subprocess.run(["sandbox-exec", "-p", rule, "bash", "-c", cmd], cwd=root, env=env,
                               stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30)
        except subprocess.TimeoutExpired:
            lost += 1
            continue
        out = r.stdout.decode(errors="replace")[:SHOWN]
        lost += "can't open file" in out
        for key, want in body.items():
            if sum(x in out for x in want) >= 0.95 * len(want):
                reads.append((*key, k, who, turn[who]))
    full = 0
    for t in ids:
        rev = wrote.get(f"reviews/{t}.json")
        dec = wrote.get(f"decisions/{t}.json")
        if not rev:
            continue
        got = {
            d for d, i, k, who, at in reads
            if i == t and k < rev[0] and (who, at) != rev[1:]
            and (who.startswith(f"review[{t}]") if arm == "flow" else dec and k > dec[0])
        }
        full += len(got) == 2
    shutil.rmtree(base)
    return log, int(n), arm, full, sum(f"reviews/{t}.json" in wrote for t in ids), lost


logs = [p for m in (sys.argv[1:] or sorted(os.listdir(LOGS))) for p in sorted((LOGS / m).glob("n*-s[0-9]-*.jsonl"))
        if (HERE / "results" / m / f"{p.stem}.json").exists()]
total = collections.defaultdict(lambda: [0, 0, []])
with concurrent.futures.ThreadPoolExecutor(8) as pool:
    for log, n, arm, full, reviewed, lost in pool.map(replay, logs):
        x = total[log.parent.name, n, arm]
        x[0] += full
        x[1] += n
        x[2].append(f"{full}" + (f"（写了复判 {reviewed}）" if reviewed != n else "") + (f"（{lost} 条没重放成）" if lost else ""))
for (m, n, arm), (full, all_, each) in total.items():
    print(f"{m:26} 每次 {n:2} 张  {arm:4}  重读过 {full}/{all_}  各次 {'、'.join(each)}")
