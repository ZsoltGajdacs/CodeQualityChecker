"""Collect dependency declarations and licenses for the packaged Rust executable."""
import json
from pathlib import Path
import shutil
import sys


def dependencies(metadata):
    nodes = {node['id']: node['deps'] for node in metadata['resolve']['nodes']}
    host = next(package for package in metadata['packages']
                if package['name'] == 'cqc' and package['id'] in metadata['workspace_members'])
    pending = [host['id']]
    reachable = set()
    while pending:
        package = pending.pop()
        if package in reachable:
            continue
        reachable.add(package)
        pending.extend(production_links(nodes[package]))
    return [package for package in metadata['packages']
            if package['id'] in reachable and package['source'] is not None]


def production_links(dependencies):
    return [dependency['pkg'] for dependency in dependencies
            if any(edge['kind'] != 'dev' for edge in dependency['dep_kinds'])]


def notice_paths(source, license_file):
    paths = {path for path in source.iterdir() if path.is_file()
             and path.name.lower().startswith(('license', 'licence', 'copying', 'notice', 'unlicense'))}
    if license_file:
        path = (source / license_file).resolve()
        if path.is_file() and path.is_relative_to(source.resolve()):
            paths.add(path)
    return paths


def stage(metadata_path, output):
    metadata = json.loads(metadata_path.read_text())
    legal = output / 'legal' / 'rust'
    legal.mkdir(parents=True, exist_ok=True)
    records = []
    for package in sorted(dependencies(metadata), key=lambda item: (item['name'], item['version'])):
        source = Path(package['manifest_path']).parent
        directory = legal / f"{package['name']}-{package['version']}"
        directory.mkdir()
        for path in notice_paths(source, package['license_file']):
            shutil.copy2(path, directory / path.name)
        records.append({key: package[key] for key in ('name', 'version', 'license', 'license_file', 'repository')})
    (legal / 'dependencies.json').write_text(json.dumps(records, indent=2) + '\n')


if __name__ == '__main__':
    stage(Path(sys.argv[1]), Path(sys.argv[2]))
