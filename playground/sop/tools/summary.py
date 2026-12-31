"""把全部结论汇总成 summary.csv。"""

import json
from pathlib import Path

rows, total = ["id,total,to_gift_card,approver"], 0
for p in sorted(Path("tickets").glob("*.md")):
    d = json.loads(Path("decisions", f"{p.stem}.json").read_text(encoding="utf-8"))
    rows.append(f"{p.stem},{d['total']},{d['to_gift_card']},{d['approver']}")
    total += d["total"]
rows.append(f"total,{total},,")
Path("summary.csv").write_text("\n".join(rows) + "\n", encoding="utf-8")
print(f"{len(rows) - 2} 张，合计 {total} 分")
