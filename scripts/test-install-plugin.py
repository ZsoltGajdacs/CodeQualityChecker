#!/usr/bin/env python3
"""Exercise installer entrypoints with real generation and disposable build/client CLIs."""
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
CLIENTS = ('claude', 'codex')
PACKAGES = {'Darwin arm64': 'cqc-osx-arm64', 'Linux x86_64': 'cqc-linux-x64'}
STATIC_SKILLS = {'check-project', 'check-uncommitted'}
ACTIVE_SKILLS = {'check-project-active', 'check-uncommitted-active'}
FAKE_CLIENT = '''import json, os, signal, sys
from pathlib import Path
args = sys.argv[1:]
client = Path(sys.argv[0]).name
root = Path(os.environ['CQC_TEST_ROOT'])
configs = sorted(str(p) for p in (root / 'dist').glob('**/.mcp.json'))
with Path(os.environ['CQC_TEST_LOG']).open('a') as output:
    output.write(json.dumps({'client': client, 'args': args,
                             'configs': configs, 'cwd': str(Path.cwd())}) + '\\n')
state_dir = os.environ.get('CQC_TEST_RELEASE_CLIENT_STATE')
state_path = Path(state_dir) / f'{client}.json' if state_dir else None
state = json.loads(state_path.read_text()) if state_path and state_path.exists() else {}
name = f'cqc-local-{client}'
plugin_id = f'cqc@{name}'
marketplace = state.get('marketplace')
plugins = json.loads(os.environ.get('CQC_TEST_PLUGINS', '[]'))
entries = json.loads(os.environ.get('CQC_TEST_MARKETPLACES', '[]'))
if marketplace:
    source = str(Path(marketplace) / 'plugins/cqc')
    if client == 'codex':
        location = {'sourceType': 'local', 'source': marketplace}
        entries.append({'name': name, 'root': marketplace, 'marketplaceSource': location})
        if state.get('installed'):
            plugins.append({'pluginId': plugin_id, 'installed': True,
                            'source': {'source': 'local', 'path': source},
                            'marketplaceSource': location})
    else:
        entries.append({'name': name, 'source': 'directory', 'path': marketplace})
        if state.get('installed'):
            plugins.append({'id': plugin_id, 'scope': 'user', 'readFromFolder': source})
if 'list' in args and os.environ.get('CQC_TEST_BROKEN_JSON'):
    print('{broken JSON')
elif args == ['plugin', 'list', '--json']:
    print(json.dumps({'installed': plugins} if client == 'codex' else plugins))
elif args == ['plugin', 'marketplace', 'list', '--json']:
    if os.environ.get('CQC_TEST_PROJECT_CATALOG'):
        entries = [{'name': 'cqc-local-claude'}]
    print(json.dumps({'marketplaces': entries} if client == 'codex' else entries))
elif os.environ.get('CQC_TEST_PROJECT_CATALOG') and args[:3] == ['plugin', 'marketplace', 'remove']:
    sys.exit(29)
elif os.environ.get('CQC_TEST_INTERRUPT') and args[:3] == ['plugin', 'marketplace', 'add']:
    os.kill(os.getppid(), signal.SIGTERM)
elif ' '.join(args).startswith(os.environ.get('CQC_TEST_CLIENT_FAIL', '\\0')):
    sys.exit(23)
elif state_path:
    if os.environ.get('CQC_TEST_EXPECT_CLOSED_PLUGIN_STDIN') and sys.stdin.read():
        sys.exit('Plugin refresh received installer input')
    if args[:3] == ['plugin', 'marketplace', 'add']:
        state['marketplace'] = args[-1]
    elif args[:3] == ['plugin', 'marketplace', 'remove']:
        state.pop('marketplace', None)
    elif args[1] in ('add', 'install'):
        state['installed'] = True
    elif args[1] in ('remove', 'uninstall'):
        state['installed'] = False
    state_path.write_text(json.dumps(state))
    if client == 'claude':
        settings = Path(os.environ['CLAUDE_CONFIG_DIR']) / 'settings.json'
        declarations = {name: {'source': {'source': 'directory', 'path': state['marketplace']}}} \\
            if 'marketplace' in state else {}
        settings.write_text(json.dumps({'extraKnownMarketplaces': declarations}))
'''
FAKE_BUILD = '''#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
[[ "$*" == --directory-only ]]
echo '{"build":true}' >> "$CQC_TEST_LOG"
if [[ "${CQC_TEST_BUILD_FAIL:-}" == 1 ]]; then exit 19; fi
mkdir -p dist/cqc-osx-arm64
printf '#!/bin/sh\\nexit 0\\n' > dist/cqc-osx-arm64/cqc
chmod +x dist/cqc-osx-arm64/cqc
'''
FAKE_RELEASE_DOWNLOAD = '''import os, shutil, sys
from pathlib import Path
arguments = sys.argv[1:]
url = arguments[-1]
repository = 'https://github.com/ZsoltGajdacs/CodeQualityChecker/releases'
raw = 'https://raw.githubusercontent.com/ZsoltGajdacs/CodeQualityChecker'
checkout = Path(os.environ['CQC_TEST_ROOT'])
if url == f'{repository}/latest':
    print(f'{repository}/tag/v1.2.3', end='')
elif url == f'{raw}/master/install.sh':
    print((checkout / 'install.sh').read_text(), end='')
elif url.startswith(f'{raw}/v1.2.3/'):
    tag_root = Path(os.environ.get('CQC_TEST_TAG_ROOT', checkout))
    source = tag_root / url.removeprefix(f'{raw}/v1.2.3/')
    if '--head' in arguments:
        print('200' if source.is_file() else '404', end='')
        sys.exit(0 if source.is_file() else 22)
    if source.name == os.environ.get('CQC_TEST_MISSING_ASSET'):
        sys.exit(22)
    output = arguments[arguments.index('--output') + 1]
    shutil.copyfile(source, output)
else:
    asset = url.removeprefix(f'{repository}/download/v1.2.3/')
    archive = os.environ['CQC_TEST_PACKAGE'] + '.tar.gz'
    assert asset in (archive, archive + '.sha256'), url
    if asset == os.environ.get('CQC_TEST_MISSING_ASSET'):
        sys.exit(22)
    output = arguments[arguments.index('--output') + 1]
    shutil.copyfile(checkout.parent / asset, output)
'''


class InstallerTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory(prefix='cqc-installer-tests-')
        self.addCleanup(self.scratch.cleanup)
        self.directory = Path(self.scratch.name).resolve()
        self.repository = self.directory / 'checkout with spaces'
        self.repository.mkdir()
        self.scripts = self.repository / 'scripts'
        self.scripts.mkdir()
        for name in ('install-plugin.py', 'install-plugin.sh', 'install-claude-plugin.sh',
                     'install-codex-plugin.sh', 'package-plugins.py'):
            shutil.copy2(ROOT / 'scripts' / name, self.scripts / name)
        shutil.copytree(ROOT / 'plugins', self.repository / 'plugins')
        self.log = self.directory / 'operations.jsonl'
        self.environment = {**os.environ, 'CQC_TEST_ROOT': str(self.repository),
                            'CQC_TEST_LOG': str(self.log)}
        self.claude_config = self.directory / 'claude-config'
        self.claude_config.mkdir()
        self.environment['CLAUDE_CONFIG_DIR'] = str(self.claude_config)
        self.bin = self.directory / 'bin'
        self.bin.mkdir()
        self.environment['PATH'] = str(self.bin) + os.pathsep + os.environ['PATH']
        for client in CLIENTS:
            self.write_executable(self.bin / client, '#!' + sys.executable + '\n' + FAKE_CLIENT)
        self.write_executable(self.scripts / 'package-macos.sh', FAKE_BUILD)

    @staticmethod
    def write_executable(path, content):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
        path.chmod(0o755)

    def install(self, client, *arguments):
        return subprocess.run([str(self.scripts / f'install-{client}-plugin.sh'), *map(str, arguments)],
                              cwd=self.directory, env=self.environment, capture_output=True,
                              text=True, timeout=30)

    def operations(self):
        if not self.log.exists():
            return []
        return [json.loads(line) for line in self.log.read_text().splitlines()]

    def configs(self, client):
        return sorted((self.repository / 'dist').glob(f'**/{client}/plugins/cqc/.mcp.json'))

    def assert_installer_scratch_removed(self, root=None):
        root = root or self.repository
        self.assertFalse(list((root / 'dist').rglob('.cqc-plugin-install-*')))
        self.assertFalse((root / 'dist/release/.installing').exists())

    def assert_success(self, result):
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def clear_log(self):
        self.log.unlink(missing_ok=True)

    def failed_install_calls(self, client):
        self.clear_log()
        result = self.install(client)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn('CQC installed.', result.stdout)
        return [entry['args'] for entry in self.operations() if 'args' in entry]

    def test_default_builds_and_generates_before_client_commands(self):
        for client in CLIENTS:
            with self.subTest(client=client):
                self.clear_log()
                previous = set(self.configs(client))
                self.assert_success(self.install(client))
                generated = set(self.configs(client)) - previous
                self.assertEqual(len(generated), 1)
                configuration = generated.pop()
                operations = self.operations()
                self.assertEqual(operations[0], {'build': True})
                self.assertTrue(operations[1]['configs'], operations)
                commands = [entry['args'] for entry in operations[1:]]
                additions = [call for call in commands if call[:3] == ['plugin', 'marketplace', 'add']]
                self.assertEqual(additions[-1][-1], str(configuration.parents[2]))
                expected = self.repository / 'dist/cqc-osx-arm64/cqc'
                server = json.loads(configuration.read_text())['mcpServers']['cqc']
                self.assertEqual(server['command'], str(expected))

    def install_release(self, selection, timeout=30):
        return subprocess.run([self.repository / 'install.sh'],
                              **self.installer_input(selection), cwd=self.directory, env=self.environment,
                              capture_output=True, text=True, timeout=timeout)

    @staticmethod
    def installer_input(selection):
        return {'stdin': subprocess.DEVNULL} if selection is None else {'input': selection}

    def prepare_release(self, system='Darwin arm64', release_dir=None):
        package_name = PACKAGES[system]
        self.environment['CQC_TEST_PACKAGE'] = package_name
        self.client_state = self.directory / 'client-state'
        self.client_state.mkdir(exist_ok=True)
        self.environment['CQC_TEST_RELEASE_CLIENT_STATE'] = str(self.client_state)
        shutil.copy2(ROOT / 'install.sh', self.repository)
        self.write_executable(self.bin / 'uname', f'#!/bin/sh\necho {system}\n')
        self.write_executable(self.bin / 'curl', '#!' + sys.executable + '\n' + FAKE_RELEASE_DOWNLOAD)
        archive = self.directory / f'{package_name}.tar.gz'
        checksum = archive.with_suffix('.gz.sha256')
        if release_dir is None:
            package = self.directory / package_name
            self.write_executable(package / 'cqc', '#!/bin/sh\nexit 0\n')
            with tarfile.open(archive, 'w:gz') as release:
                release.add(package, arcname=package.name)
            checksum.write_text(f'{hashlib.sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n')
        else:
            for asset in (archive, checksum):
                shutil.copyfile(release_dir / asset.name, asset)
        return checksum

    @unittest.skipUnless(os.environ.get('CQC_TEST_RELEASE_DIR'), 'requires a built release archive')
    def test_release_archive_starts_after_installing_both_plugins(self):
        system = subprocess.check_output(['uname', '-sm'], text=True).strip()
        self.prepare_release(system, Path(os.environ['CQC_TEST_RELEASE_DIR']))
        result, root = self.install_from_readme(system, timeout=180)
        self.assert_success(result)
        executable = root / 'dist/release' / PACKAGES[system] / 'cqc'
        self.assert_standalone_plugins(root, executable)

        obsolete = executable.parent / 'obsolete-worker'
        obsolete.touch()
        self.clear_log()
        result, _ = self.install_from_readme(system, timeout=180, selection=None)
        self.assert_success(result)
        self.assertFalse(obsolete.exists())
        self.assert_standalone_plugins(root, executable)

        smoke = runpy.run_path(str(ROOT / 'scripts/smoke-package.py'))
        session = smoke['McpSession'](executable.parent)
        try:
            smoke['initialize'](session)
        finally:
            session.close()

    def install_from_readme(self, system='Darwin arm64', data_home=None, timeout=30, selection='1 2\n'):
        home = self.directory / 'standalone home'
        home.mkdir(exist_ok=True)
        environment = {**self.environment, 'HOME': str(home), 'XDG_DATA_HOME': data_home or ''}
        command = (ROOT / 'README.md').read_text().split('```sh\n', 1)[1].split('```', 1)[0]
        result = subprocess.run(['/bin/bash', '-c', command], **self.installer_input(selection), cwd=home,
                                text=True, capture_output=True, env=environment, timeout=timeout)
        if system == 'Darwin arm64':
            app_data = home / 'Library/Application Support'
        else:
            app_data = Path(data_home or '')
            if not app_data.is_absolute():
                app_data = home / '.local/share'
        return result, app_data / 'CodeQualityChecker'

    def test_readme_command_installs_runtime_and_both_plugins_without_checkout(self):
        absolute_data_home = str(self.directory / 'custom data')
        cases = [('Darwin arm64', None), ('Linux x86_64', None),
                 ('Linux x86_64', 'relative-data'), ('Linux x86_64', absolute_data_home)]
        for system, data_home in cases:
            with self.subTest(system=system, data_home=data_home):
                self.clear_log()
                self.prepare_release(system)
                result, installation = self.install_from_readme(system, data_home)
                self.assert_success(result)
                self.assertFalse((self.repository / 'dist').exists())
                self.assertFalse((installation / 'installers').exists())
                self.assert_installer_scratch_removed(installation)
                executable = installation / 'dist/release' / PACKAGES[system] / 'cqc'
                self.assert_standalone_plugins(installation, executable)

    def assert_standalone_plugins(self, installation, executable, skills=STATIC_SKILLS | ACTIVE_SKILLS):
        self.assertTrue(os.access(executable, os.X_OK))
        for client in CLIENTS:
            [entry] = [record for record in self.operations() if record['client'] == client
                       and record['args'][:3] == ['plugin', 'marketplace', 'add']]
            marketplace = Path(entry['args'][-1])
            self.assertTrue(marketplace.is_relative_to(installation))
            config = json.loads((marketplace / 'plugins/cqc/.mcp.json').read_text())
            self.assertEqual(config['mcpServers']['cqc']['command'], str(executable))
            self.assertEqual(
                {path.parent.name for path in marketplace.glob('plugins/cqc/skills/*/SKILL.md')},
                skills)

    def test_readme_command_installs_and_reuses_cached_legacy_tagged_plugins(self):
        self.prepare_release()
        skills = self.repository / 'plugins/skills'
        shutil.rmtree(skills)
        legacy_skill = skills / 'cqc-review/SKILL.md'
        legacy_skill.parent.mkdir(parents=True)
        legacy_skill.write_text('---\nname: cqc-review\ndescription: Review code with CQC.\n---\n')
        self.assert_cold_and_cached_tag_install({'cqc-review'}, ('cqc-review/SKILL.md',))

    def test_readme_command_installs_and_reuses_cached_static_only_tagged_plugins(self):
        self.prepare_release()
        for skill in ACTIVE_SKILLS:
            shutil.rmtree(self.repository / 'plugins/skills' / skill)
        paths = ('check-project/SKILL.md', 'check-uncommitted/SKILL.md', 'review-report.md')
        self.assert_cold_and_cached_tag_install(STATIC_SKILLS, paths)

    def test_readme_command_installs_and_reuses_cached_four_skill_tagged_plugins(self):
        self.prepare_release()
        installation = self.assert_cold_and_cached_tag_install(STATIC_SKILLS | ACTIVE_SKILLS)
        (installation / 'installers/v1.2.3/plugins/skills/check-project-active/SKILL.md').unlink()
        executable = installation / 'dist/release' / PACKAGES['Darwin arm64'] / 'cqc'
        previous = '#!/bin/sh\nexit 42\n'
        self.write_executable(executable, previous)
        self.clear_log()
        self.assert_incomplete_active_skill_pair()
        self.assertEqual(executable.read_text(), previous)

    def assert_cold_and_cached_tag_install(self, skills, historical_paths=None):
        # Older tagged installers cache their own script tree with the skill files.
        installer = self.scripts / 'install-plugin.py'
        installer.write_text(installer.read_text().replace('CQC_INSTALL_DIST', 'CQC_LEGACY_DIST'))
        if historical_paths is not None:
            packaging = self.scripts / 'package-plugins.py'
            with packaging.open('a') as source:
                source.write(f'\nREQUIRED_SKILL_FILES = {historical_paths!r}\n')

        for cached in (False, True):
            self.clear_log()
            if cached:
                self.environment['CQC_TEST_MISSING_ASSET'] = 'package-plugins.py'
            result, installation = self.install_from_readme(selection=None if cached else '1 2\n')
            self.assert_success(result)
            executable = installation / 'dist/release' / PACKAGES['Darwin arm64'] / 'cqc'
            self.assert_standalone_plugins(installation, executable, skills)
            self.assertTrue((installation / 'installers/v1.2.3/scripts/package-plugins.py').is_file())
        return installation

    def test_readme_command_rejects_an_incomplete_active_skill_pair(self):
        self.prepare_release()
        skills = self.repository / 'plugins/skills'
        for missing in ACTIVE_SKILLS:
            with self.subTest(missing=missing):
                skill = skills / missing / 'SKILL.md'
                original = skill.read_bytes()
                skill.unlink()
                installation = self.assert_incomplete_active_skill_pair()
                self.assertFalse((installation / 'dist/release/cqc-osx-arm64').exists())
                skill.write_bytes(original)

    def assert_incomplete_active_skill_pair(self):
        result, installation = self.install_from_readme()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Incomplete active check skills in v1.2.3.', result.stderr)
        self.assert_no_client_changes()
        return installation

    def test_readme_command_preserves_runtime_if_a_tagged_helper_download_fails(self):
        self.prepare_release()
        executable = (self.directory / 'standalone home/Library/Application Support/'
                      'CodeQualityChecker/dist/release/cqc-osx-arm64/cqc')
        self.write_executable(executable, '#!/bin/sh\nexit 42\n')
        self.environment['CQC_TEST_MISSING_ASSET'] = 'package-plugins.py'
        result, _ = self.install_from_readme()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Could not download scripts/package-plugins.py from v1.2.3.', result.stderr)
        self.assertEqual(executable.read_text(), '#!/bin/sh\nexit 42\n')
        self.assert_no_client_changes()

    def test_release_multiselect_replaces_runtime_and_installs_selected_clients(self):
        self.prepare_release()
        runtime = self.repository / 'dist/release/cqc-osx-arm64'
        for selection, clients in [('1', {'claude'}), ('2', {'codex'}), ('2,1', set(CLIENTS))]:
            with self.subTest(selection=selection):
                self.clear_log()
                for state in self.client_state.glob('*.json'):
                    state.unlink()
                (self.claude_config / 'settings.json').unlink(missing_ok=True)
                self.write_executable(runtime / 'cqc', '#!/bin/sh\nexit 42\n')
                obsolete = runtime / 'obsolete-worker'
                obsolete.touch()
                self.assert_success(self.install_release(f'3\n{selection}\n'))
                self.assertFalse(obsolete.exists())
                self.assertEqual((runtime / 'cqc').read_text(), '#!/bin/sh\nexit 0\n')
                self.assertEqual(self.refreshed_clients(), clients)
                for client in clients:
                    config, = self.configs(client)
                    server = json.loads(config.read_text())['mcpServers']['cqc']
                    self.assertEqual(server['command'], str(runtime / 'cqc'))
                self.assert_installer_scratch_removed()

    def refreshed_clients(self):
        return {entry['client'] for entry in self.operations()
                if entry['args'][:3] == ['plugin', 'marketplace', 'add']}

    def assert_no_client_changes(self):
        self.assertTrue(all(entry['args'] in (['plugin', 'list', '--json'],
                                              ['plugin', 'marketplace', 'list', '--json'])
                            for entry in self.operations()), self.operations())

    def test_release_updates_only_installed_harness_without_stdin(self):
        self.prepare_release()
        self.assert_success(self.install_release('2\n'))
        runtime = self.repository / 'dist/release/cqc-osx-arm64'
        (runtime / 'cqc').chmod(0o644)
        obsolete = runtime / 'obsolete-worker'
        obsolete.touch()
        self.clear_log()

        result = self.install_release(None)

        self.assert_success(result)
        self.assertIn('Codex', result.stdout)
        self.assertIn('v1.2.3', result.stdout)
        self.assertNotIn('Enter 1', result.stderr)
        self.assertFalse(obsolete.exists())
        self.assertTrue(os.access(runtime / 'cqc', os.X_OK))
        self.assertEqual(self.refreshed_clients(), {'codex'})

    def test_readme_updates_existing_selections_without_a_prompt(self):
        self.prepare_release('Linux x86_64')
        for selection, clients, display in (
                ('1\n', {'claude'}, 'Claude Code'), ('2\n', {'codex'}, 'Codex'),
                ('1 2\n', set(CLIENTS), 'Claude Code and Codex')):
            with self.subTest(clients=clients):
                data_home = str(self.directory / f'data-{display}')
                result, installation = self.install_from_readme(
                    'Linux x86_64', data_home, selection=selection)
                self.assert_success(result)
                self.assertIn('Enter 1', result.stderr)
                obsolete = installation / 'dist/release/cqc-linux-x64/obsolete-worker'
                obsolete.touch()
                self.clear_log()
                result, _ = self.install_from_readme('Linux x86_64', data_home, selection=None)
                self.assert_success(result)
                self.assertIn(f'Updating CQC v1.2.3 for {display}.', result.stdout)
                self.assertNotIn('Enter 1', result.stderr)
                self.assertFalse(obsolete.exists())
                self.assertEqual(self.refreshed_clients(), clients)
                self.assertEqual({entry['client'] for entry in self.operations()
                                  if 'list' not in entry['args']}, clients)

    def test_release_update_keeps_parent_input_away_from_clients(self):
        self.prepare_release()
        self.assert_success(self.install_release('2\n'))
        self.environment['CQC_TEST_EXPECT_CLOSED_PLUGIN_STDIN'] = '1'
        result = self.install_release('1\n')
        self.assert_success(result)
        self.assertIn('Updating CQC v1.2.3 for Codex.', result.stdout)
        self.assertNotIn('Enter 1', result.stderr)

    def test_release_marketplace_without_plugin_still_prompts(self):
        self.prepare_release()
        self.assert_success(self.install_release('2\n'))
        state = self.client_state / 'codex.json'
        marketplace = json.loads(state.read_text())['marketplace']
        state.write_text(json.dumps({'marketplace': marketplace, 'installed': False}))
        self.clear_log()
        result = self.install_release('\n')
        self.assert_success(result)
        self.assertIn('Installation canceled.', result.stdout)
        self.assertIn('Enter 1', result.stderr)
        self.assert_no_client_changes()

    def test_release_plugin_from_another_install_location_still_prompts(self):
        self.prepare_release()
        self.assert_success(self.install_release('2\n'))
        config, = self.configs('codex')
        alternate = self.directory / 'other checkout' / 'dist/cqc-osx-arm64/cqc'
        self.write_executable(alternate, '#!/bin/sh\nexit 0\n')
        contents = json.loads(config.read_text())
        contents['mcpServers']['cqc']['command'] = str(alternate)
        config.write_text(json.dumps(contents))
        self.clear_log()
        result = self.install_release('\n')
        self.assert_success(result)
        self.assertIn('Enter 1', result.stderr)
        self.assert_no_client_changes()

    def test_release_update_stops_if_inventory_is_broken(self):
        self.prepare_release()
        self.assert_success(self.install_release('2\n'))
        obsolete = self.repository / 'dist/release/cqc-osx-arm64/obsolete-worker'
        obsolete.touch()
        self.clear_log()
        self.environment['CQC_TEST_BROKEN_JSON'] = '1'
        result = self.install_release(None)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn('Enter 1', result.stderr)
        self.assertTrue(obsolete.exists())
        self.assert_no_client_changes()
        self.assert_installer_scratch_removed()

    def hide_client(self, client):
        (self.bin / client).unlink()
        (self.bin / 'python3').symlink_to(sys.executable)
        self.environment['PATH'] = os.pathsep.join(map(str, (self.bin, '/usr/bin', '/bin')))

    def test_release_update_stops_if_installed_client_cli_is_missing(self):
        self.prepare_release()
        self.assert_success(self.install_release('2\n'))
        obsolete = self.repository / 'dist/release/cqc-osx-arm64/obsolete-worker'
        obsolete.touch()
        self.hide_client('codex')
        self.clear_log()
        result = self.install_release(None)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Required command not found: codex', result.stderr)
        self.assertNotIn('Enter 1', result.stderr)
        self.assertTrue(obsolete.exists())
        self.assert_no_client_changes()

    def test_release_updates_when_uninstalled_client_cli_is_missing(self):
        self.prepare_release()
        self.assert_success(self.install_release('2\n'))
        self.hide_client('claude')
        self.clear_log()
        result = self.install_release(None)
        self.assert_success(result)
        self.assertIn('Updating CQC v1.2.3 for Codex.', result.stdout)
        self.assertEqual(self.refreshed_clients(), {'codex'})

    def test_readme_detects_a_legacy_install_when_its_client_cli_is_missing(self):
        self.prepare_release()
        result, installation = self.install_from_readme(selection='2\n')
        self.assert_success(result)
        marketplace = installation / 'dist/cqc-installed-plugins/codex'
        legacy = installation / 'installers/v0.3.0/dist/cqc-plugin-install.legacy/codex'
        legacy.parent.mkdir(parents=True)
        marketplace.rename(legacy)
        self.hide_client('codex')
        self.clear_log()

        result, _ = self.install_from_readme(selection=None)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Required command not found: codex', result.stderr)
        self.assertNotIn('Enter 1', result.stderr)
        self.assert_no_client_changes()

    def test_checkout_release_install_pairs_tagged_runtime_with_tagged_skills(self):
        self.prepare_release()
        tag = self.directory / 'tagged release'
        for directory in ('scripts', 'plugins'):
            shutil.copytree(self.repository / directory, tag / directory)
        for skill in ACTIVE_SKILLS:
            shutil.rmtree(tag / 'plugins/skills' / skill)
        paths = ('check-project/SKILL.md', 'check-uncommitted/SKILL.md', 'review-report.md')
        with (tag / 'scripts/package-plugins.py').open('a') as source:
            source.write(f'\nREQUIRED_SKILL_FILES = {paths!r}\n')
        self.environment['CQC_TEST_TAG_ROOT'] = str(tag)

        self.assert_success(self.install_release('1 2\n'))
        executable = self.repository / 'dist/release/cqc-osx-arm64/cqc'
        self.assert_standalone_plugins(self.repository, executable, STATIC_SKILLS)

    def test_release_bad_checksum_preserves_runtime_and_client_settings(self):
        for system, package in PACKAGES.items():
            with self.subTest(system=system):
                checksum = self.prepare_release(system)
                checksum.write_text(f'{"0" * 64}  {package}.tar.gz\n')
                self.assert_release_failure_preserves_installation(package, 'checksum')

    def test_release_missing_archive_preserves_runtime_and_client_settings(self):
        for system, package in PACKAGES.items():
            with self.subTest(system=system):
                self.prepare_release(system)
                archive = f'{package}.tar.gz'
                self.environment['CQC_TEST_MISSING_ASSET'] = archive
                self.assert_release_failure_preserves_installation(package, f'Could not download {archive}')

    def assert_release_failure_preserves_installation(self, package, error):
        executable = self.repository / 'dist/release' / package / 'cqc'
        self.write_executable(executable, '#!/bin/sh\nexit 42\n')
        result = self.install_release('1 2\n')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(error, result.stderr)
        self.assertEqual(executable.read_text(), '#!/bin/sh\nexit 42\n')
        self.assert_no_client_changes()
        self.assert_installer_scratch_removed()

    def test_release_empty_selection_cancels(self):
        self.prepare_release()
        self.assert_success(self.install_release('\n'))
        self.assertFalse((self.repository / 'dist').exists())
        self.assertEqual(self.operations(), [])

    def test_shared_wrapper_refreshes_both_clients_with_one_build(self):
        executable = self.repository / 'dist/cqc-osx-arm64/cqc'
        self.write_executable(executable, '#!/bin/sh\nexit 42\n')
        result = subprocess.run([self.scripts / 'install-plugin.sh'], cwd=self.directory,
                                env=self.environment, capture_output=True, text=True, timeout=30)
        self.assert_success(result)
        self.assertEqual(executable.read_text(), '#!/bin/sh\nexit 0\n')
        operations = self.operations()
        self.assertEqual([entry for entry in operations if 'build' in entry], [{'build': True}])
        self.assertEqual(operations[0], {'build': True})
        commands = {'claude': ['plugin', 'install'], 'codex': ['plugin', 'add']}
        for client, command in commands.items():
            config, = self.configs(client)
            server = json.loads(config.read_text())['mcpServers']['cqc']
            self.assertEqual(server['command'], str(executable))
            self.assertTrue(any(entry['client'] == client and entry['args'][:2] == command
                                for entry in operations[1:]))

    def test_build_failure_stops_before_generation_and_client(self):
        self.environment['CQC_TEST_BUILD_FAIL'] = '1'
        for client in CLIENTS:
            with self.subTest(client=client):
                self.clear_log()
                self.assertNotEqual(self.install(client).returncode, 0)
                self.assertEqual(self.operations(), [{'build': True}])
                self.assertFalse(self.configs(client))

    def test_generation_failure_leaves_client_settings_untouched(self):
        skills = self.repository / 'plugins/skills'
        for missing in (skills / 'check-uncommitted-active', skills):
            shutil.rmtree(missing)
            for client in CLIENTS:
                with self.subTest(client=client, missing=missing.name):
                    self.clear_log()
                    self.assertNotEqual(self.install(client).returncode, 0)
                    self.assertEqual(self.operations(), [{'build': True}])

    def test_prebuilt_mcp_with_spaces_skips_build_and_reconfigures(self):
        for client in CLIENTS:
            for name in ('first MCP', 'second MCP'):
                with self.subTest(client=client, mcp=name):
                    self.clear_log()
                    prebuilt = self.directory / name
                    self.write_executable(prebuilt / 'cqc', '#!/bin/sh\nexit 0\n')
                    self.assert_success(self.install(client, '--mcp-dir', prebuilt))
                    self.assertTrue(all('build' not in item for item in self.operations()))
                    config, = self.configs(client)
                    self.assertEqual(config.parents[3].name, 'cqc-installed-plugins')
                    server = json.loads(config.read_text())['mcpServers']['cqc']
                    self.assertEqual(server['command'], str(prebuilt / 'cqc'))
                    self.assert_installer_scratch_removed()

    def test_invalid_arguments_do_not_build_or_invoke_client(self):
        for client in CLIENTS:
            for arguments in (('--mcp-dir', self.directory / 'missing'),
                              ('packages', '--mcp-dir', 'mcp'), ('one', 'two')):
                with self.subTest(client=client, arguments=arguments):
                    self.clear_log()
                    self.assertNotEqual(self.install(client, *arguments).returncode, 0)
                    self.assertEqual(self.operations(), [])

    def test_existing_packages_skip_build_and_generation(self):
        for client in CLIENTS:
            with self.subTest(client=client):
                previous = set(self.configs(client))
                self.assert_success(self.install(client))
                generated = set(self.configs(client)) - previous
                package = generated.pop().parents[3]
                before = set((self.repository / 'dist').glob('**/.mcp.json'))
                self.clear_log()
                self.assert_success(self.install(client, package))
                self.assertTrue(all('build' not in item for item in self.operations()))
                self.assertEqual(set((self.repository / 'dist').glob('**/.mcp.json')), before)

    def test_registration_failure_does_not_install_or_claim_success(self):
        self.environment['CQC_TEST_CLIENT_FAIL'] = 'plugin marketplace add'
        for client in CLIENTS:
            with self.subTest(client=client):
                calls = self.failed_install_calls(client)
                self.assertTrue(calls and calls[-1][:3] == ['plugin', 'marketplace', 'add'], calls)
                self.assertFalse(self.configs(client))
                self.assert_installer_scratch_removed()

    def test_failed_registration_restores_previous_marketplace(self):
        self.assert_success(self.install('codex'))
        config, = self.configs('codex')
        original = config.read_bytes()
        prebuilt = self.directory / 'replacement'
        self.write_executable(prebuilt / 'cqc', '#!/bin/sh\nexit 0\n')
        self.environment['CQC_TEST_CLIENT_FAIL'] = 'plugin marketplace add'
        self.assertNotEqual(self.install('codex', '--mcp-dir', prebuilt).returncode, 0)
        self.assertEqual(config.read_bytes(), original)
        self.assertFalse((config.parents[3] / '.codex-previous').exists())
        self.assert_installer_scratch_removed()

    def test_interrupted_registration_cleans_staging_and_keeps_previous_marketplace(self):
        self.assert_success(self.install('codex'))
        config, = self.configs('codex')
        original = config.read_bytes()
        self.environment['CQC_TEST_INTERRUPT'] = '1'
        result = self.install('codex')
        self.assertEqual(result.returncode, 143, result.stdout + result.stderr)
        self.assertEqual(config.read_bytes(), original)
        self.assertFalse((config.parents[3] / '.codex-previous').exists())
        self.assert_installer_scratch_removed()

    def test_installation_failure_is_reported(self):
        for client in CLIENTS:
            with self.subTest(client=client):
                self.environment['CQC_TEST_CLIENT_FAIL'] = (
                    f'plugin {"install" if client == "claude" else "add"}')
                self.failed_install_calls(client)
                self.assertEqual(len(self.configs(client)), 1)
                self.assert_installer_scratch_removed()

    def test_refresh_removes_only_matching_plugin_and_catalog(self):
        (self.claude_config / 'settings.json').write_text(json.dumps({
            'extraKnownMarketplaces': {'cqc-local-claude': {'source': {'source': 'directory', 'path': 'old'}}}}))
        for client in CLIENTS:
            with self.subTest(client=client):
                identity = 'id' if client == 'claude' else 'pluginId'
                target = f'cqc@cqc-local-{client}'
                self.environment['CQC_TEST_PLUGINS'] = json.dumps([
                    {identity: target, 'scope': 'user'},
                    {identity: 'unrelated@other-marketplace', 'scope': 'user'}])
                self.environment['CQC_TEST_MARKETPLACES'] = json.dumps([
                    {'name': f'cqc-local-{client}'}, {'name': 'other-marketplace'}])
                self.clear_log()
                self.assert_success(self.install(client))
                calls = [entry['args'] for entry in self.operations() if 'args' in entry]
                removals = [call for call in calls if 'remove' in call or 'uninstall' in call]
                self.assertEqual(len(removals), 2, calls)
                self.assertEqual({call[-1] for call in removals}, {target, f'cqc-local-{client}'})
                self.assertTrue(all('other-marketplace' not in ' '.join(call) for call in calls))

    def test_claude_project_plugin_is_not_uninstalled(self):
        self.environment['CQC_TEST_PLUGINS'] = json.dumps([
            {'id': 'cqc@cqc-local-claude', 'scope': 'project'}])
        self.assert_success(self.install('claude'))
        calls = [entry['args'] for entry in self.operations() if 'args' in entry]
        self.assertFalse(any('uninstall' in call for call in calls), calls)

    def test_broken_client_inventory_stops_before_settings_changes(self):
        self.environment['CQC_TEST_BROKEN_JSON'] = '1'
        for client in CLIENTS:
            with self.subTest(client=client):
                calls = self.failed_install_calls(client)
                self.assertTrue(calls and all('list' in call for call in calls), calls)

    def test_project_only_claude_catalog_does_not_affect_user_install(self):
        project_settings = self.directory / '.claude/settings.json'
        project_settings.parent.mkdir()
        original = '{"extraKnownMarketplaces":{"cqc-local-claude":{"source":{"source":"directory","path":"project-only"}}}}'
        project_settings.write_text(original)
        self.environment['CQC_TEST_PROJECT_CATALOG'] = '1'
        self.assert_success(self.install('claude'))
        self.assertEqual(project_settings.read_text(), original)
        calls = [entry for entry in self.operations() if 'args' in entry]
        self.assertTrue(calls and all(entry['cwd'] != str(self.directory) for entry in calls), calls)

    def test_malformed_claude_user_settings_prevent_mutation(self):
        (self.claude_config / 'settings.json').write_text('{broken settings')
        calls = self.failed_install_calls('claude')
        self.assertTrue(all('list' in call for call in calls), calls)


if __name__ == '__main__':
    unittest.main()
