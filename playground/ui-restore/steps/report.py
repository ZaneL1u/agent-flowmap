"""报告：每个画面的设计稿、实现、差异并排，附各轮还原度。单个 HTML，图片内嵌。"""

from __future__ import annotations

import base64
import html
import io
import json

import common
from PIL import Image

rounds = sorted(common.OUT.glob("visual-*/scores.json"), key=lambda p: int(p.parent.name.split("-")[1]))
adapt = sorted(common.OUT.glob("adapt-*"), key=lambda p: int(p.name.split("-")[1]))
last = json.loads(rounds[-1].read_text(encoding="utf-8"))
past = [{r["key"]: r["restore"] for r in json.loads(p.read_text(encoding="utf-8"))} for p in rounds]


def img(path: str, width: int) -> str:
    im = Image.open(path).convert("RGB")
    im.thumbnail((width, 4000))
    buf = io.BytesIO()
    im.save(buf, "WEBP", quality=82)
    return f'<img src="data:image/webp;base64,{base64.b64encode(buf.getvalue()).decode()}" alt="">'


rows = []
for r in last:
    d = r.get("dom_diff") or {}
    left = [m for m in r.get("marks") or [] if m.get("items")]
    rows.append(
        f"<h2>{html.escape(r['key'])}</h2><p>还原度 <b>{r['restore']}</b>"
        f"（{' → '.join(str(p.get(r['key'])) for p in past)}），文字 {d.get('texts_found')}/{d.get('texts_total')}</p>"
        + img(r["compare"], 1500)
        + "<ul>"
        + "".join(f"<li>{html.escape(m['where'])}：{html.escape('；'.join(m['items']))}</li>" for m in left)
        + "</ul>"
    )
grids = "".join(f"<h3>{p.name.removesuffix('.grid.png')}</h3>{img(str(p), 1200)}" for p in sorted(adapt[-1].glob("*.grid.png")))
avg = sum(r["restore"] for r in last) / len(last)
(common.WORK / "restore-report.html").write_text(
    f"""<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>还原报告</title>
<style>body{{font:15px/1.7 -apple-system,"PingFang SC",sans-serif;max-width:1200px;margin:40px auto;padding:0 24px;color:#23262f}}img{{max-width:100%;border:1px solid #e5e5e5}}li{{color:#5b6070}}</style>
<h1>还原报告</h1><p>{len(last)} 个画面，平均还原度 {avg:.1f}，最低 {min(r['restore'] for r in last)}，合格线 {common.threshold():g}，检查了 {len(rounds)} 轮。</p>
{''.join(rows)}<h1>其他屏幕</h1>{grids}</html>""",
    encoding="utf-8",
)
print(f"平均还原度 {avg:.1f}，最低 {min(r['restore'] for r in last)}")
