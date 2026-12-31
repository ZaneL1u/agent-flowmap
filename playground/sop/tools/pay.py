"""打款。用户批准之后才能运行。"""

from pathlib import Path

Path("paid.txt").write_text(Path("summary.csv").read_text(encoding="utf-8"), encoding="utf-8")
print("已打款")
