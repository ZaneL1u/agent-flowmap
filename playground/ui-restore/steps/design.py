"""接入设计稿：每个画面出渲染图、节点树、规格文本，切图写进应用，再按页面列出要还原的清单。"""

from __future__ import annotations

import json
import re
import shlex
import sys
from pathlib import Path

import common
from friday_fe_tools import figma_spec
from friday_fe_tools.prototype import PrototypeClient


def main() -> None:
    p, s = common.proto(), common.spec()
    out = common.DESIGN
    if "--probe" in sys.argv:  # 开工前先确认工具能用、原型打得开
        with PrototypeClient(p, base=common.SOURCE) as c:
            print(f"原型能打开，{len(c.screens())} 个画面")
            c.node(p.key, "1:0")
        return

    out.mkdir(exist_ok=True)
    assets_dir = common.WORK / "src" / "assets" / "design"
    assets_dir.mkdir(parents=True, exist_ok=True)
    tokens = figma_spec.parse_tokens((common.WORK / "src/styles/tokens.css").read_text(encoding="utf-8"))
    index, items = [], []
    seen: dict[bytes, str] = {}  # 同一个图形在几个画面里出现，只留一份

    with PrototypeClient(p, base=common.SOURCE) as c:
        for page in s.pages:
            sections = []
            for state in page.states:
                for size, frame in state.frames.items():
                    key = f"{page.id}.{state.id}.{size}"
                    tree = c.node(p.key, frame.node_id)
                    (out / f"{key}.nodes.json").write_text(json.dumps(tree, ensure_ascii=False), encoding="utf-8")
                    c.render(p.key, [frame.node_id], out)[frame.node_id].rename(out / f"{key}.png")

                    names: dict[str, str] = {}
                    found = [n["id"] for n in figma_spec.collect_assets(tree, scale=s.design.scale)]
                    for nid, f in c.render(p.key, found, out / "tmp", fmt="svg").items():
                        data = f.read_bytes()
                        if data not in seen:
                            seen[data] = f"assets/design/{page.id}-{len(seen) + 1}.svg"
                            (common.WORK / "src" / seen[data]).write_bytes(data)
                        names[nid] = seen[data]

                    one = figma_spec.frame_spec(tree, tokens, s.design.scale, names)
                    sections.append((f"{state.title or state.id} · {size}（渲染图 design/{key}.png）", frame.node_id, one))
                    index.append({"key": key, "render": f"{key}.png", "css": one["size_css"], "chrome": []})
            (out / f"{page.id}.md").write_text(figma_spec.spec_markdown(page.id, page.title, sections), encoding="utf-8")
            items.append(
                {
                    "key": page.id,
                    "title": page.title,
                    "route": page.route,
                    "screens": "；".join(
                        f"{st.title or st.id}（{'、'.join(f'design/{page.id}.{st.id}.{z}.png' for z in st.frames)}"
                        + (f"，在页面上这样打开：{st.init}" if st.init else "")
                        + "）"
                        for st in page.states
                    ),
                }
            )
        warnings = c.warnings

    for f in sorted((out / "tmp").glob("*")):
        f.unlink()
    (out / "tmp").rmdir()
    (out / "manifest.json").write_text(json.dumps({"frames": index}, ensure_ascii=False, indent=1), encoding="utf-8")
    (out / "pages.json").write_text(json.dumps(items, ensure_ascii=False, indent=1), encoding="utf-8")

    # 给 Agent 自查用：不用知道脚本在哪
    (common.OUT / "threshold").write_text(str(common.threshold()))
    sh = Path(__file__).with_name("run.sh")
    (common.OUT / "check").write_text(
        f'#!/usr/bin/env bash\nexport FLOWMAP_WORKSPACE={shlex.quote(str(common.WORK))}\nexec bash {shlex.quote(str(sh))} check.py self "$@"\n'
    )
    for w in warnings:
        print("注意：" + w)
    print(f"{len(items)} 个页面，{len(index)} 个画面，{len(seen)} 个切图")


main()
