"""Verify the staged Sonar packages carry LGPL terms and retain their notices."""

import json
from pathlib import Path
import shutil
import sys
from xml.etree import ElementTree


LGPL = 'LGPL-3.0-only'


def stage(output, worker):
    csharp, nuspec = csharp_package()
    sonarjs = output / 'typescript-worker/node_modules/eslint-plugin-sonarjs'
    package = json.loads((sonarjs / 'package.json').read_text())
    if package['license'] != LGPL:
        raise SystemExit('The packaged SonarJS package.json must declare LGPL.')
    if (sonarjs / 'LICENSE').read_bytes() != Path('docs/licenses/LGPL-3.0.txt').read_bytes():
        raise SystemExit('The packaged SonarJS LICENSE must contain the LGPL terms.')
    if not (worker / 'sonar-csharp/SonarAnalyzer.CSharp.dll').is_file():
        raise SystemExit('The package is missing the replaceable C# Sonar analyzer.')

    notices = output / 'legal/sonar'
    notices.mkdir(parents=True, exist_ok=True)
    shutil.copy2(sonarjs / 'LICENSE', notices / 'SonarJS-LICENSE')
    shutil.copy2(nuspec, notices / nuspec.name)
    shutil.copy2(csharp / 'license/THIRD-PARTY-NOTICES.txt', notices / 'SonarAnalyzer.CSharp-THIRD-PARTY-NOTICES.txt')


def csharp_package():
    assets = json.loads(Path('src/Cqc.CSharp/obj/project.assets.json').read_text())
    name = 'sonaranalyzer.csharp'
    item = next(item for package, item in assets['libraries'].items() if package.lower().startswith(f'{name}/'))
    package = next(Path(folder) / item['path'] for folder in assets['packageFolders']
                   if (Path(folder) / item['path']).is_dir())
    nuspec = package / f'{name}.nuspec'
    license_expression = ElementTree.parse(nuspec).findtext('.//{*}license[@type="expression"]')
    if license_expression != LGPL:
        raise SystemExit('The packaged C# Sonar analyzer must declare LGPL in its NuGet manifest.')
    return package, nuspec


if __name__ == '__main__':
    output = Path(sys.argv[1])
    stage(output, Path(sys.argv[2]) if len(sys.argv) > 2 else output)
