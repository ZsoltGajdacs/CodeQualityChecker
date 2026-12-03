#!/bin/bash
set -euo pipefail

if [[ "$(uname -sm)" != 'Darwin arm64' ]]; then
  echo 'This entry point requires macOS Apple Silicon. Use scripts/package.sh for Linux x86-64.' >&2
  exit 1
fi

exec "$(dirname "$0")/package.sh" "$@"
