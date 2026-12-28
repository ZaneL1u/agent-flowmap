"""检查。self 给执行者自查和交卷时用，只看一个页面；gate / visual / adapt 是环节里的三道把关，按页面打回。"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

import common
from friday_fe_tools import devices, shots, style_gate
from friday_fe_tools.nodes.adapt import grid
from friday_fe_tools.probe import PROBE_JS, issue_lines
from friday_fe_tools.verify import init_script, open_url, shoot

# friday-fe-tools 的探测只看整页有没有横向滚动、标了记号的区块有没有出界。固定底栏不会撑宽页面，
# 底栏里的按钮也不是区块，这两种都看不见。这里在它后面补两条：内容伸出屏幕、文字被挤成竖条。
CONTENT_JS = r"""
() => {
  const out = (__PROBE__)();
  const W = innerWidth;
  const name = e => (typeof e.className === 'string' && e.className.trim().split(/\s+/)[0]) || e.tagName.toLowerCase();
  const box = b => [b.x, b.y, b.width, b.height].map(Math.round);
  const scrolls = e => {
    for (let p = e.parentElement; p && p !== document.body; p = p.parentElement)
      if (/auto|scroll/.test(getComputedStyle(p).overflowX) && p.scrollWidth > p.clientWidth + 1) return true;
    return false;
  };
  const seen = [];
  for (const e of document.body.querySelectorAll('*')) {
    const s = getComputedStyle(e), b = e.getBoundingClientRect();
    if (s.visibility === 'hidden' || !b.width || !b.height) continue;
    const texts = [...e.childNodes].filter(t => t.nodeType === 3 && t.textContent.trim());
    if (!texts.length && !e.matches('button, a, input, img')) continue;
    // 整个在屏幕外的是收起来的抽屉；能横向滑动的本来就会伸出去；父元素报过的不重复报
    const cut = (b.right > W + 2 || b.left < -2) && b.left < W && b.right > 0;
    if (cut && !scrolls(e) && !seen.some(x => x.contains(e))) {
      seen.push(e);
      out.issues.push({ kind: '内容伸出屏幕', el: name(e), detail: `左 ${Math.round(b.left)} 右 ${Math.round(b.right)}，屏宽 ${W}`, box: box(b) });
    }
    if (s.writingMode !== 'horizontal-tb') continue;
    for (const t of texts) {
      const g = document.createRange();
      g.selectNodeContents(t);
      const lines = [...g.getClientRects()].filter(q => q.width > 0);
      if (lines.length > 1 && lines.every(q => q.width < parseFloat(s.fontSize) * 1.6))
        out.issues.push({ kind: '文字挤成竖条', el: name(e), detail: `「${t.textContent.trim().slice(0, 12)}」排成了 ${lines.length} 行`, box: box(b) });
    }
  }
  return out;
}
""".replace("__PROBE__", PROBE_JS)


def round_dir(name: str) -> Path:
    n = len(list(common.OUT.glob(f"{name}-*"))) + 1
    return common.OUT / f"{name}-{n}"


def line(r: dict) -> str:
    mark = "✓" if r["ok"] else "✗"
    d = r.get("dom_diff") or {}
    return f"{mark} {r['key']}  还原度 {r['restore']}  文字 {d.get('texts_found', 0)}/{d.get('texts_total', 0)}"


def self_check(page: str) -> int:
    out = common.OUT / "self" / page
    shutil.rmtree(out, ignore_errors=True)
    rows = common.score([page], out)
    note = out / "说明.md"
    note.write_text("\n\n".join(f"## {r['key']}\n\n{common.explain(r)}" for r in rows), encoding="utf-8")
    bad = [r for r in rows if not r["ok"]]
    print(f"合格线 {common.threshold():g}，设计稿上的文字要都能找到。" + ("" if bad else "全部合格。"))
    print("\n".join(line(r) for r in rows))
    print(f"逐处差异和对比图：{note}")
    return 1 if bad else 0


def visual_check() -> None:
    out = round_dir("visual")
    rows = common.score(None, out)
    (out / "scores.json").write_text(json.dumps(rows, ensure_ascii=False, indent=1), encoding="utf-8")
    issues = [
        {"title": f"{r['key']} 不像设计稿（{r['restore']}）", "item": r["page"], "detail": common.explain(r)}
        for r in rows
        if not r["ok"]
    ]
    common.tell("rework" if issues else "pass", "；".join(line(r) for r in rows), issues)


def adapt_check() -> None:
    s, out = common.spec(), round_dir("adapt")
    out.mkdir(parents=True)
    shots.PROBE_JS = CONTENT_JS  # 截图函数没留口子，只能换掉它用的那段脚本
    devs = devices.for_task(s)
    states = list(s.iter_states())
    with common.server() as url:
        jobs = [
            shots.ShotJob(
                id=f"{p.id}.{st.id}@{d.key}",
                url=open_url(s, url, p.id, st.id),
                width=d.width,
                height=d.height,
                viewport_png=out / f"{p.id}.{st.id}.{d.key}.png",
                init=init_script(s, p.id, st.id, None),
                collect=True,
                wait_ms=400,
                device_scale_factor=1.0,
            )
            for p, st in states
            for d in devs
        ]
        got = {r.id: r for r in shoot(jobs)}
    issues = []
    for p, st in states:
        lines = []
        marks = 0
        for d in devs:
            r = got[f"{p.id}.{st.id}@{d.key}"]
            marks += ((r.dom or {}).get("counts") or {}).get("block", 0)
            lines += issue_lines(r.dom, prefix=f"{d.name} {d.width}×{d.height}：")
            lines += [f"{d.name} {d.width}×{d.height}：{e}" for e in r.errors[:2]]
        if not marks:
            lines.append("页面没有 data-restore-block 标记，重叠和遮挡没法检查，给主要区块加上")
        g = grid(
            [(f"{d.name} {d.width}×{d.height}", out / f"{p.id}.{st.id}.{d.key}.png") for d in devs],
            out / f"{p.id}.{st.id}.grid.png",
        )
        if lines:
            issues.append(
                {
                    "title": f"{p.title}（{st.title}）换个屏幕就有问题",
                    "item": p.id,
                    "detail": "\n".join(lines[:12]) + f"\n各尺寸拼图：{g}",
                }
            )
    common.tell(
        "rework" if issues else "pass",
        f"{len(states)} 个状态 × {len(devs)} 种屏幕，{len(issues)} 个状态有问题",
        issues,
    )


def gate_check() -> None:
    base = (common.OUT / "base").read_text().strip()
    files = style_gate.changed_style_files(common.WORK, base, "src")
    g = style_gate.gate(common.WORK, files, base=base)
    pages = [p.id for p in common.spec().pages]
    found: dict[str, list[str]] = {}
    for rel, probs in g.problems.items():
        m = re.match(r"src/pages/([^/]+)/", rel)
        # 共用组件里的问题交给第一个页面改：没有归属的问题也得有人处理
        found.setdefault(m[1] if m and m[1] in pages else pages[0], []).extend(probs)
    build = subprocess.run(["node_modules/.bin/vite", "build", "--logLevel", "error"], cwd=common.WORK, capture_output=True, text=True)
    if build.returncode:
        found.setdefault(pages[0], []).append("构建失败：" + (build.stderr or build.stdout)[-800:])
    issues = [
        {"title": f"{k} 的样式有 {len(v)} 处不合规范", "item": k, "detail": "\n".join(v[:20])} for k, v in found.items()
    ]
    common.tell("rework" if issues else "pass", f"查了 {len(files)} 个样式文件，{g.violations} 处不合规范；构建{'失败' if build.returncode else '通过'}", issues)


if __name__ == "__main__":
    mode = sys.argv[1]
    if mode == "self":
        if len(sys.argv) < 3 or sys.argv[2] not in [p.id for p in common.spec().pages]:
            raise SystemExit(f"用法：check <页面>，页面有：{'、'.join(p.id for p in common.spec().pages)}")
        raise SystemExit(self_check(sys.argv[2]))
    {"visual": visual_check, "adapt": adapt_check, "gate": gate_check}[mode]()
