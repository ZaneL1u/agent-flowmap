"""几个步骤共用的：任务规格、设计稿、临时开发服务、把结论告诉 flowmap。

打分、逐元素比对、多屏探测、样式门禁都来自 friday-fe-tools，这里只负责接起来。
"""

from __future__ import annotations

import contextlib
import json
import os
import socket
import subprocess
import tempfile
import time
import urllib.request
from collections.abc import Iterator
from pathlib import Path
from typing import Any

from friday_fe_tools import prototype
from friday_fe_tools.nodes import visual
from friday_fe_tools.task_spec import FeTaskSpec, load_task_spec
from friday_fe_tools.verify import frames_for, load_design

HOME = Path(__file__).resolve().parent.parent  # playground/ui-restore
SOURCE = HOME / "design"
WORK = Path(os.environ.get("FLOWMAP_WORKSPACE") or os.getcwd()).resolve()
DESIGN = WORK / "design"
OUT = WORK / ".restore"  # 截图、对比图、说明，不进 git


def threshold() -> float:
    if raw := os.environ.get("FLOWMAP_INPUT_THRESHOLD"):
        return float(raw)
    f = OUT / "threshold"
    return float(f.read_text()) if f.is_file() else 85


def proto() -> prototype.Prototype:
    return prototype.load_config(SOURCE / "prototype.json").prototypes[0]


def spec() -> FeTaskSpec:
    """页面清单 + 原型里的画面 → friday-fe-tools 的任务规格。画面名是 页面.状态.尺寸。"""
    raw = json.loads((SOURCE / "pages.json").read_text(encoding="utf-8"))
    p = proto()
    for page in raw["pages"]:
        for state in page["states"]:
            state["frames"] = {}
            for i, s in enumerate(p.screens, 1):
                pid, sid, size = s.name.split(".")
                if (pid, sid) == (page["id"], state["id"]):
                    w, h = s.viewport()
                    state["frames"][size] = {
                        "node_id": f"{i}:0",
                        "width": w * prototype.SCALE,
                        "height": h * prototype.SCALE,
                        "name": s.name,
                    }
    return load_task_spec(
        {
            **raw,
            "app_dir": ".",
            "design": {"file_key": p.key, "scale": prototype.SCALE},
            "branch": {"base": "main", "work": "restore"},
            "device_preset": "default",
        }
    )


@contextlib.contextmanager
def server() -> Iterator[str]:
    """临时起一个开发服务。每次各用各的端口和缓存，几个 Agent 同时自查也不打架。"""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="restore-vite-") as cache:
        log = Path(cache) / "log"
        with log.open("wb") as out:
            proc = subprocess.Popen(
                ["node_modules/.bin/vite", "--host", "127.0.0.1", "--port", str(port), "--strictPort"],
                cwd=WORK,
                stdout=out,
                stderr=out,
                env={**os.environ, "VITE_CACHE_DIR": f"{cache}/deps"},
            )
        url = f"http://127.0.0.1:{port}"
        try:
            for _ in range(150):
                with contextlib.suppress(OSError):
                    urllib.request.urlopen(url, timeout=2).close()
                    break
                if proc.poll() is not None:
                    raise SystemExit("开发服务起不来：\n" + log.read_text()[-1500:])
                time.sleep(0.1)
            else:
                raise SystemExit("开发服务 15 秒没起来：\n" + log.read_text()[-1500:])
            yield url
        finally:
            proc.terminate()
            proc.wait(10)


def score(only: list[str] | None, out: Path) -> list[dict[str, Any]]:
    """截图、打分、逐元素比对。和前端交付流程用的是同一个函数。"""
    s = spec()
    frames = frames_for(s, load_design(DESIGN), only)
    out.mkdir(parents=True, exist_ok=True)

    def nodes(key: str) -> dict[str, Any] | None:
        f = DESIGN / f"{key}.nodes.json"
        return json.loads(f.read_text(encoding="utf-8")) if f.is_file() else None

    with server() as url:
        rows = visual.score_frames(
            s, frames, url=url, out_dir=out, threshold=threshold(), load_nodes=nodes, wait_ms=600
        )
    for r in rows:
        # 分数够了，但设计稿上的字在页面上找不到：缺了东西，不能算还原
        d = r.get("dom_diff") or {}
        lost = d.get("texts_total", 0) - d.get("texts_found", 0)
        r["lost"] = [i["label"] for i in d.get("items", []) if i.get("missing") and i["kind"] == "text"]
        r["ok"] = r["status"] == "pass" and not lost
    return rows


def explain(r: dict[str, Any]) -> str:
    text = visual.feedback(r, threshold()) if r["restore"] is not None else f"{r['key']}：{r['reason']}"
    if r["lost"]:
        # 分数过线、只是缺了字的，别说成分数低：返工的人会去调像素
        text = text.replace(f"还原度 {r['restore']}，低于 {threshold():g}", f"还原度 {r['restore']}，分数够了，但缺了内容")\
            if r["status"] == "pass" else text
        text += f"\n设计稿上有、页面上没找到的文字：{'、'.join(r['lost'])}"
    return text


def tell(outcome: str, summary: str, issues: list[dict[str, str]] | None = None) -> None:
    print(summary)
    for i in issues or []:
        print(f"\n[{i['item']}] {i['title']}\n{i['detail']}")
    if f := os.environ.get("FLOWMAP_RESULT_FILE"):
        Path(f).write_text(
            json.dumps({"outcome": outcome, "summary": summary, "issues": issues or []}, ensure_ascii=False),
            encoding="utf-8",
        )
