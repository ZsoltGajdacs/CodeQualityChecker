#!/bin/bash
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$repo"

run() {
    local label="$1"
    shift
    printf '\n== %s ==\n' "$label"
    "$@"
}

with_dotnet10() {
    local sdk_root="${CQC_ACCEPTANCE_DOTNET10_ROOT:-}"
    if [[ -n "$sdk_root" ]]; then
        env PATH="$sdk_root:$PATH" DOTNET_ROOT="$sdk_root" DOTNET_ROOT_ARM64="$sdk_root" "$@"
    else
        "$@"
    fi
}

verify_checksum() (
    cd "$1"
    shasum -a 256 -c cqc-osx-arm64.tar.gz.sha256
)

copy_checkout() {
    local original="$1" workspace="$2"
    git clone --quiet --shared --no-checkout -- "$original" "$workspace"
    git -C "$workspace" reset --quiet --mixed HEAD
    python3 - "$original" "$workspace" <<'PY'
from pathlib import Path
import os
import shutil
import subprocess
import sys

original, workspace = map(Path, sys.argv[1:])
paths = subprocess.check_output(
    ['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard'], cwd=original)
for path in dict.fromkeys(paths.split(b'\0')):
    if not path:
        continue
    relative = Path(os.fsdecode(path))
    source = original / relative
    if any((original / parent).is_symlink() for parent in relative.parents):
        continue
    if source.is_symlink() or source.is_file():
        target = workspace / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target, follow_symlinks=False)
PY
}

run 'Check patch whitespace' git diff --check HEAD
scratch="$(mktemp -d /tmp/cqc-acceptance.XXXXXX)"
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
scratch="$(cd "$scratch" && pwd -P)"
workspace="$scratch/checkout"
run 'Copy the current working tree into a disposable checkout' copy_checkout "$repo" "$workspace"
mkdir -- "$scratch/tmp"
export TMPDIR="$scratch/tmp"
export CARGO_TARGET_DIR="$workspace/target"
export PYTHONDONTWRITEBYTECODE=1
export npm_config_logs_dir="$scratch/tmp/npm-logs"
cd "$workspace"

rust_dist="$workspace/dist/rust-candidate"
dotnet_dist="$workspace/dist/dotnet-candidate"
rust_package="$rust_dist/cqc-osx-arm64"
dotnet_package="$dotnet_dist/cqc-osx-arm64"

run 'Check Rust formatting' cargo fmt --all -- --check
run 'Lint the Rust workspace' cargo clippy --workspace --all-targets --locked -- -D warnings
run 'Run Rust tests and architecture checks' cargo test --workspace --locked
run 'Test plugin packaging' python3 scripts/test-package-plugins.py

# Each build runs the package smoke test before publishing its local archive.
run 'Build and smoke-test the .NET reference' \
    env CQC_PACKAGE_HOST=dotnet CQC_PACKAGE_CANDIDATE=1 ./scripts/package-macos.sh
run 'Build and smoke-test the Rust candidate' \
    env CQC_PACKAGE_HOST=rust CQC_PACKAGE_CANDIDATE=1 ./scripts/package-macos.sh
run 'Verify the .NET archive checksum' verify_checksum "$dotnet_dist"
run 'Verify the Rust archive checksum' verify_checksum "$rust_dist"
run 'Smoke-test the Rust package with network access blocked' \
    /usr/bin/sandbox-exec -p '(version 1)(allow default)(deny network*)' \
    python3 scripts/smoke-package.py "$rust_package"

run 'Run Java worker tests' python3 java-worker/test_worker.py
run 'Restore TypeScript worker dependencies' \
    npm ci --prefix typescript-worker --ignore-scripts --no-audit --no-fund
run 'Run TypeScript worker tests' npm test --prefix typescript-worker
# The .NET 10 Source Link task rejects SHA-256 Git commit IDs.
run 'Run the .NET reference suite' \
    with_dotnet10 env CQC_TEST_SERVER="$dotnet_package/cqc" CQC_JAVA_WORKER="$dotnet_package/java-worker.jar" \
    dotnet test CodeQualityChecker.sln -p:EnableSourceLink=false
run 'Test the bundled workers and language execution' \
    with_dotnet10 env CQC_TEST_PACKAGE="$rust_package" \
    cargo test --locked -p cqc-adapters --test workers -- --ignored
run 'Compare source-only MCP tool and report behavior' \
    python3 scripts/parity-mcp.py "$dotnet_package" "$rust_package"
run 'Compare C# and Maven execution and evidence' \
    with_dotnet10 python3 scripts/parity-evidence.py "$dotnet_package" "$rust_package"

run 'Test installers with the Rust release archive' \
    env CQC_TEST_RELEASE_DIR="$rust_dist" python3 scripts/test-install-plugin.py
plugins="$workspace/dist/acceptance-plugins"
run 'Generate both plugin marketplaces' \
    python3 scripts/package-plugins.py --cqc-executable "$rust_package/cqc" --output "$plugins"
run 'Smoke-test both MCP plugin configurations' python3 scripts/smoke-plugins.py "$plugins"
run 'Validate the Claude plugin' \
    env CLAUDE_CONFIG_DIR="$scratch/claude-validation" claude plugin validate --strict "$plugins/claude/plugins/cqc"
run 'Validate the Claude marketplace' \
    env CLAUDE_CONFIG_DIR="$scratch/claude-validation" claude plugin validate --strict "$plugins/claude"
run 'Verify installed plugin discovery with both client CLIs' \
    python3 scripts/verify-plugin-clients.py "$plugins"

printf '\nLocal acceptance passed.\n'
