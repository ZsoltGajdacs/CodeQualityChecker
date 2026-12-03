#!/bin/bash
set -euo pipefail

task_archive=true
case "$#:${1:-}" in
  0:) ;;
  1:--directory-only) task_archive=false ;;
  *) echo 'Usage: package.sh [--directory-only]' >&2; exit 1 ;;
esac
task_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$task_root"
case "$(uname -sm)" in
  'Darwin arm64')
    task_rid=osx-arm64
    task_rust_target=aarch64-apple-darwin
    task_checksum=(shasum -a 256)
    ;;
  'Linux x86_64')
    task_rid=linux-x64
    task_rust_target=x86_64-unknown-linux-gnu
    task_checksum=(sha256sum)
    ;;
  *) echo 'Packaging supports macOS arm64 and Linux x86-64.' >&2; exit 1 ;;
esac
task_name="cqc-$task_rid"
task_archive_name="$task_name.tar.gz"
if [[ -z "${JAVA_HOME:-}" || ! -x "$JAVA_HOME/bin/jlink" ]]; then
  echo 'Set JAVA_HOME to the pinned JBR 25.0.2+10-b300.57 JDK; see docs/distribution.md.' >&2
  exit 1
fi
if ! task_dotnet_sdk="$(cd "$task_root/scripts" && dotnet --version)"; then
  echo 'Packaging requires .NET SDK 11.0.100 or a later patch in that feature band. See scripts/global.json.' >&2
  exit 1
fi
task_java_modules="$(python3 - "$JAVA_HOME" "$task_rid" <<'PY'
import hashlib, json, sys
from pathlib import Path
jdk = Path(sys.argv[1])
runtime = json.loads(Path('upstream.lock.json').read_text())['analyzerRuntime']
lock = runtime['platforms'][sys.argv[2]]
expected = {'release': lock['releaseSha256']}
expected.update({f'jmods/{module}.jmod': sha for module, sha in lock['modules'].items()})
for relative, sha in expected.items():
    actual = hashlib.sha256((jdk / relative).read_bytes()).hexdigest()
    if actual != sha:
        raise SystemExit(f'Runtime input {relative} does not match upstream.lock.json')
print(','.join(runtime['rootModules']))
PY
)"

task_host="${CQC_PACKAGE_HOST:-rust}"
case "$task_host" in
  dotnet|rust) ;;
  *) echo 'CQC_PACKAGE_HOST must be dotnet or rust.' >&2; exit 1 ;;
esac
task_dist="$task_root/dist"
if [[ "${CQC_PACKAGE_CANDIDATE:-0}" == 1 ]]; then
  task_dist="$task_root/dist/$task_host-candidate"
fi
task_destination="$task_dist/$task_name"
if [[ -L "$task_root/dist" || -L "$task_dist" || -L "$task_destination" ]]; then
  echo 'Refusing symlinked distribution paths.' >&2
  exit 1
fi
if [[ -e "$task_destination" && ! -d "$task_destination" ]]; then
  echo "Expected a package directory at $task_destination." >&2
  exit 1
fi
if "$task_archive"; then
  for path in "$task_dist/$task_archive_name" "$task_dist/$task_archive_name.sha256"; do
    if [[ -L "$path" || ( -e "$path" && ! -f "$path" ) ]]; then
      echo "Expected a regular release file at $path." >&2
      exit 1
    fi
  done
fi
mkdir -p "$task_dist"
task_scratch="$(mktemp -d "$task_dist/.cqc-package.XXXXXX")"
cleanup() {
  if [[ -d "$task_scratch/previous" && ! -e "$task_destination" ]]; then
    if ! mv "$task_scratch/previous" "$task_destination"; then
      echo "Previous package retained at $task_scratch/previous" >&2
      return 1
    fi
  fi
  rm -rf "$task_scratch"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
task_output="$task_scratch/$task_name"
python3 scripts/stage-node-runtime.py "$task_rid" "$task_output" "$task_scratch"
mkdir -p "$task_output/typescript-worker"
cp typescript-worker/*.mjs typescript-worker/package*.json "$task_output/typescript-worker/"
(cd "$task_output/typescript-worker" && npm ci --ignore-scripts --omit=dev --no-audit --no-fund)
mkdir -p "$task_output/legal/typescript"
cp "$task_output/typescript-worker/node_modules/typescript/"{LICENSE.txt,ThirdPartyNoticeText.txt} "$task_output/legal/typescript/"
cat > "$task_scratch/settings.xml" <<'XML'
<settings xmlns="http://maven.apache.org/SETTINGS/1.0.0"><mirrors><mirror><id>central</id><mirrorOf>*</mirrorOf><url>https://repo.maven.apache.org/maven2</url></mirror></mirrors></settings>
XML
mvn -B -s "$task_scratch/settings.xml" -f maven-metadata/pom.xml clean package
mvn -B -s "$task_scratch/settings.xml" -f java-worker/pom.xml clean package
mvn -B -s "$task_scratch/settings.xml" -f java-worker/pom.xml org.apache.maven.plugins:maven-dependency-plugin:3.9.0:copy-dependencies \
  -DincludeScope=runtime -Dmdep.copyPom=true "-DoutputDirectory=$task_root/java-worker/target/dependency"
task_net_project=src/Cqc.Server
task_net_binary=cqc
task_net_output="$task_output"
if [[ "$task_host" == rust ]]; then
  cargo build --locked --release --target "$task_rust_target" -p cqc
  cargo metadata --locked --format-version 1 --filter-platform "$task_rust_target" > "$task_scratch/cargo-metadata.json"
  cp "${CARGO_TARGET_DIR:-target}/$task_rust_target/release/cqc" "$task_output/cqc"
  python3 scripts/stage-rust-notices.py "$task_scratch/cargo-metadata.json" "$task_output"
  task_net_project=src/Cqc.CSharp.Worker
  task_net_binary=cqc-csharp-worker
  task_net_output="$task_output/csharp-worker"
fi
task_net_project_file="$task_root/$task_net_project/$(basename "$task_net_project").csproj"
(cd "$task_root/scripts" && dotnet publish "$task_net_project_file" \
  -c Release -r "$task_rid" --self-contained true -o "$task_net_output" \
  -p:PublishSingleFile=false -p:RestoreLockedMode=true)
python3 scripts/stage-sonar-notices.py "$task_output" "$task_net_output"
cp java-worker/target/java-worker.jar "$task_output/java-worker.jar"
cp maven-metadata/target/maven-metadata.jar "$task_output/maven-metadata.jar"
"$JAVA_HOME/bin/jlink" --module-path "$JAVA_HOME/jmods" \
  --add-modules "$task_java_modules" \
  --strip-debug --no-header-files --no-man-pages --output "$task_output/runtime"
cp README.md THIRD_PARTY.md upstream.lock.json "$task_output/"
cp -R docs "$task_output/docs"
python3 scripts/package-metadata.py "$task_output" "$task_rid" "$task_dotnet_sdk" "$task_host" \
  "$task_net_project" "$task_net_output/$task_net_binary.runtimeconfig.json"
python3 scripts/smoke-package.py "$task_output"
if "$task_archive"; then
  tar -czf "$task_scratch/$task_archive_name" -C "$task_scratch" "$task_name"
  (cd "$task_scratch" && "${task_checksum[@]}" "$task_archive_name" > "$task_archive_name.sha256")
fi
if [[ -e "$task_destination" ]]; then
  mv "$task_destination" "$task_scratch/previous"
fi
mv "$task_output" "$task_destination"
if "$task_archive"; then
  mv "$task_scratch/$task_archive_name" "$task_dist/$task_archive_name"
  mv "$task_scratch/$task_archive_name.sha256" "$task_dist/$task_archive_name.sha256"
  echo "Package verified: $task_dist/$task_archive_name"
else
  echo "Package verified: $task_destination"
fi
