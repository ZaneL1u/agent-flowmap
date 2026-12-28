#!/usr/bin/env bash
# 用装了 friday-fe-tools 的 Python 跑同目录下的一个步骤：run.sh design.py [参数…]
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
env_file="$here/../../.env"
if [[ -z "${FE_PYTHON:-}" && -f "$env_file" ]]; then
  # shellcheck disable=SC1090
  source "$env_file"
fi
if [[ -z "${FE_PYTHON:-}" ]]; then
  echo "不知道用哪个 Python：在 playground/.env 里写 FE_PYTHON=…，参考 .env.example" >&2
  exit 1
fi
PYTHONDONTWRITEBYTECODE=1 exec "$FE_PYTHON" "$here/$1" "${@:2}"
