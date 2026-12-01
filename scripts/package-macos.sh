#!/bin/bash
set -euo pipefail

task_archive=true
case "$#:${1:-}" in
  0:) ;;
  1:--directory-only) task_archive=false ;;
  *) echo 'Usage: package-macos.sh [--directory-only]' >&2; exit 1 ;;
esac
task_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$task_root"
if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
  echo 'Packaging requires macOS Apple Silicon.' >&2
  exit 1
fi
if [[ -z "${JAVA_HOME:-}" || ! -x "$JAVA_HOME/bin/jlink" ]]; then
  echo 'Set JAVA_HOME to the pinned JBR 25.0.2+10-b300.57 JDK; see docs/distribution.md.' >&2
  exit 1
fi
if ! task_dotnet_sdk="$(cd "$task_root/scripts" && dotnet --version)"; then
  echo 'Packaging requires .NET SDK 11.0.100 or a later patch in that feature band. See scripts/global.json.' >&2
  exit 1
fi
python3 - "$JAVA_HOME" <<'PY'
import hashlib, json, sys
from pathlib import Path
jdk = Path(sys.argv[1])
lock = json.loads(Path('upstream.lock.json').read_text())['analyzerRuntime']
expected = {'release': lock['releaseSha256']}
expected.update({f'jmods/{module}.jmod': sha for module, sha in lock['modules'].items()})
for relative, sha in expected.items():
    actual = hashlib.sha256((jdk / relative).read_bytes()).hexdigest()
    if actual != sha:
        raise SystemExit(f'Runtime input {relative} does not match upstream.lock.json')
PY

task_host="${CQC_PACKAGE_HOST:-rust}"
case "$task_host" in
  dotnet|rust) ;;
  *) echo 'CQC_PACKAGE_HOST must be dotnet or rust.' >&2; exit 1 ;;
esac
task_dist="$task_root/dist"
if [[ "${CQC_PACKAGE_CANDIDATE:-0}" == 1 ]]; then
  task_dist="$task_root/dist/$task_host-candidate"
fi
task_destination="$task_dist/cqc-osx-arm64"
if [[ -L "$task_root/dist" || -L "$task_dist" || -L "$task_destination" ]]; then
  echo 'Refusing symlinked distribution paths.' >&2
  exit 1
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
task_output="$task_scratch/cqc-osx-arm64"
python3 scripts/stage-node-runtime.py "$task_output" "$task_scratch"
mkdir -p "$task_output/typescript-worker"
cp typescript-worker/*.mjs typescript-worker/package*.json "$task_output/typescript-worker/"
npm ci --prefix "$task_output/typescript-worker" --ignore-scripts --omit=dev --no-audit --no-fund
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
  cargo build --locked --release --target aarch64-apple-darwin -p cqc
  cargo metadata --locked --format-version 1 --filter-platform aarch64-apple-darwin > "$task_scratch/cargo-metadata.json"
  cp target/aarch64-apple-darwin/release/cqc "$task_output/cqc"
  python3 scripts/stage-rust-notices.py "$task_scratch/cargo-metadata.json" "$task_output"
  task_net_project=src/Cqc.CSharp.Worker
  task_net_binary=cqc-csharp-worker
  task_net_output="$task_output/csharp-worker"
fi
task_net_project_file="$task_root/$task_net_project/$(basename "$task_net_project").csproj"
(cd "$task_root/scripts" && dotnet publish "$task_net_project_file" \
  -c Release -r osx-arm64 --self-contained true -o "$task_net_output" -p:PublishSingleFile=false)
python3 scripts/stage-sonar-notices.py "$task_output" "$task_net_output"
cp java-worker/target/java-worker.jar "$task_output/java-worker.jar"
cp maven-metadata/target/maven-metadata.jar "$task_output/maven-metadata.jar"
"$JAVA_HOME/bin/jlink" --module-path "$JAVA_HOME/jmods" \
  --add-modules java.se,jdk.compiler,jdk.unsupported \
  --strip-debug --no-header-files --no-man-pages --output "$task_output/runtime"
cp README.md THIRD_PARTY.md upstream.lock.json "$task_output/"
cp -R docs "$task_output/docs"
python3 - "$task_output" "$task_dotnet_sdk" "$task_net_project" "$task_net_output/$task_net_binary.runtimeconfig.json" "$task_host" <<'PY'
import hashlib, json, shutil, sys, zipfile
from pathlib import Path
output = Path(sys.argv[1])
assets = json.loads(Path(sys.argv[3], 'obj/project.assets.json').read_text())
runtime = json.loads(Path(sys.argv[4]).read_text())['runtimeOptions']
java_modules = next(line.split('=', 1)[1].strip('"').split() for line in (output / 'runtime/release').read_text().splitlines()
                    if line.startswith('MODULES='))
locked_modules = json.loads(Path('upstream.lock.json').read_text())['analyzerRuntime']['modules']
if set(java_modules) != set(locked_modules):
    raise SystemExit('Linked Java module set does not match upstream.lock.json')
for framework in runtime['includedFrameworks']:
    package = framework['name'].lower() + '.runtime.osx-arm64'
    source = next((Path(folder) / package / framework['version'] for folder in assets['packageFolders']
                   if (Path(folder) / package / framework['version']).is_dir()), None)
    if source is None:
        raise SystemExit('Cannot find bundled .NET runtime license source: ' + package)
    destination = output / 'legal' / 'dotnet' / (package + '-' + framework['version'])
    destination.mkdir(parents=True, exist_ok=True)
    for name in ('LICENSE.TXT', 'THIRD-PARTY-NOTICES.TXT'):
        shutil.copy2(source / name, destination / name)
notice_root = output / 'legal' / 'nuget'
for name, item in assets['libraries'].items():
    if item['type'] != 'package':
        continue
    for folder in assets['packageFolders']:
        source = Path(folder) / item['path']
        if not source.exists():
            continue
        destination = notice_root / name.replace('/', '-')
        destination.mkdir(parents=True, exist_ok=True)
        for path in source.rglob('*'):
            if path.is_file() and (path.suffix == '.nuspec' or path.name.lower().startswith(('license', 'notice', 'third-party', 'thirdpartynotice'))):
                target = destination / path.relative_to(source)
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(path, target)
        break
for jar in sorted(Path('java-worker/target/dependency').glob('*.jar')):
    destination = output / 'legal' / 'java' / jar.stem
    with zipfile.ZipFile(jar) as archive:
        for name in archive.namelist():
            path = Path(name)
            if path.is_absolute() or '..' in path.parts:
                continue
            if path.name.lower().startswith(('license', 'notice', 'copying')) or path.name in ('about.html', 'pom.xml'):
                target = destination / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(archive.read(name))
for pom in sorted(Path('java-worker/target/dependency').glob('*.pom')):
    destination = output / 'legal' / 'java' / pom.stem
    destination.mkdir(parents=True, exist_ok=True)
    shutil.copy2(pom, destination / 'pom.xml')
manifest = {
    'schemaVersion': '1',
    'architecture': 'osx-arm64',
    'dotnetSdk': sys.argv[2],
    'host': sys.argv[5],
    'javaRuntime': (output / 'runtime/release').read_text(),
    'nodeRuntime': json.loads(Path('upstream.lock.json').read_text())['nodeRuntime']['version'],
    'typescript': json.loads((output / 'typescript-worker/node_modules/typescript/package.json').read_text())['version'],
    'files': {str(p.relative_to(output)): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in sorted(output.rglob('*')) if p.is_file()}
}
(output / 'build-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
PY
python3 scripts/smoke-package.py "$task_output"
if "$task_archive"; then
  tar -czf "$task_scratch/cqc-osx-arm64.tar.gz" -C "$task_scratch" cqc-osx-arm64
fi
if [[ -e "$task_destination" ]]; then
  mv "$task_destination" "$task_scratch/previous"
fi
mv "$task_output" "$task_destination"
if "$task_archive"; then
  mv "$task_scratch/cqc-osx-arm64.tar.gz" "$task_dist/cqc-osx-arm64.tar.gz"
  (cd "$task_dist" && shasum -a 256 cqc-osx-arm64.tar.gz > cqc-osx-arm64.tar.gz.sha256)
  echo "Package verified: $task_dist/cqc-osx-arm64.tar.gz"
else
  echo "Package verified: $task_destination"
fi
