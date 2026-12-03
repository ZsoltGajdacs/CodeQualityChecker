"""Stage runtime notices and record the contents of a CQC distribution."""

import hashlib
import json
from pathlib import Path
import shutil
import sys
import zipfile


def java_release(output, platform):
    release = (output / 'runtime/release').read_text()
    modules = next(line.removeprefix('MODULES=').strip('"').split()
                   for line in release.splitlines() if line.startswith('MODULES='))
    if set(modules) != set(platform['modules']):
        raise SystemExit('Linked Java module set does not match upstream.lock.json')
    return release


def stage_dotnet_notices(output, rid, package_folders, frameworks):
    for framework in frameworks:
        package = f"{framework['name'].lower()}.runtime.{rid}"
        version = framework['version']
        source = next((folder / package / version for folder in package_folders
                       if (folder / package / version).is_dir()), None)
        if source is None:
            raise SystemExit('Cannot find bundled .NET runtime license source: ' + package)
        destination = output / 'legal/dotnet' / f'{package}-{version}'
        destination.mkdir(parents=True, exist_ok=True)
        for name in ('LICENSE.TXT', 'THIRD-PARTY-NOTICES.TXT'):
            shutil.copy2(source / name, destination / name)


def copy_nuget_notices(source, destination):
    prefixes = ('license', 'notice', 'third-party', 'thirdpartynotice')
    for path in source.rglob('*'):
        if not path.is_file():
            continue
        if path.suffix == '.nuspec' or path.name.lower().startswith(prefixes):
            target = destination / path.relative_to(source)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)


def stage_nuget_notices(output, package_folders, libraries):
    for name, item in libraries.items():
        if item['type'] != 'package':
            continue
        source = next((folder / item['path'] for folder in package_folders
                       if (folder / item['path']).is_dir()), None)
        if source is not None:
            copy_nuget_notices(source, output / 'legal/nuget' / name.replace('/', '-'))


def is_java_notice(path):
    if path.is_absolute() or '..' in path.parts:
        return False
    return (path.name.lower().startswith(('license', 'notice', 'copying'))
            or path.name in ('about.html', 'pom.xml'))


def stage_java_notices(output):
    dependencies = Path('java-worker/target/dependency')
    notice_root = output / 'legal/java'
    for jar in sorted(dependencies.glob('*.jar')):
        with zipfile.ZipFile(jar) as archive:
            for name in archive.namelist():
                path = Path(name)
                if is_java_notice(path):
                    target = notice_root / jar.stem / path
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(archive.read(name))
    for pom in sorted(dependencies.glob('*.pom')):
        destination = notice_root / pom.stem
        destination.mkdir(parents=True, exist_ok=True)
        shutil.copy2(pom, destination / 'pom.xml')


def stage_notices(output, rid, project, runtime_config):
    assets = json.loads((project / 'obj/project.assets.json').read_text())
    runtime = json.loads(runtime_config.read_text())['runtimeOptions']
    package_folders = tuple(map(Path, assets['packageFolders']))
    stage_dotnet_notices(output, rid, package_folders, runtime['includedFrameworks'])
    stage_nuget_notices(output, package_folders, assets['libraries'])
    stage_java_notices(output)


def write_manifest(output, build):
    typescript = output / 'typescript-worker/node_modules/typescript/package.json'
    manifest = {
        'schemaVersion': '1',
        **build,
        'typescript': json.loads(typescript.read_text())['version'],
        'files': {str(path.relative_to(output)): hashlib.sha256(path.read_bytes()).hexdigest()
                  for path in sorted(output.rglob('*')) if path.is_file()},
    }
    (output / 'build-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')


if __name__ == '__main__':
    directory, rid, dotnet_sdk, host, project, runtime_config = sys.argv[1:]
    output = Path(directory)
    lock = json.loads(Path('upstream.lock.json').read_text())
    release = java_release(output, lock['analyzerRuntime']['platforms'][rid])
    stage_notices(output, rid, Path(project), Path(runtime_config))
    write_manifest(output, {
        'architecture': rid,
        'dotnetSdk': dotnet_sdk,
        'host': host,
        'javaRuntime': release,
        'nodeRuntime': lock['nodeRuntime']['version'],
    })
