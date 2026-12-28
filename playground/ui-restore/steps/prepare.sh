#!/usr/bin/env bash
# 工作目录是空的就放一份应用骨架，装依赖，记下开工前的提交
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ ! -f package.json ]]; then
  tar -C "$here/../app" --exclude node_modules --exclude dist -cf - . | tar xf -
fi
[[ -d .git ]] || git init -q -b main
bun install --frozen-lockfile
git add -A
git diff --cached --quiet || git -c user.name=playground -c user.email=playground@localhost commit -qm "开工前"
mkdir -p .restore
git rev-parse HEAD > .restore/base
bash "$here/run.sh" design.py --probe
