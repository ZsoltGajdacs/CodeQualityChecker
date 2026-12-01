#!/usr/bin/env python3
"""Build and install CQC for Claude Code, Codex, or both."""
import argparse
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import runpy
import shutil
import signal
import subprocess
import sys
import tempfile


REPOSITORY = Path(__file__).resolve().parent.parent


def run(arguments, capture=False, cwd=None):
    result = subprocess.run([str(argument) for argument in arguments], check=True,
                            text=True, stdout=subprocess.PIPE if capture else None, cwd=cwd)
    return result.stdout


def read_json(path):
    with path.open(encoding='utf-8') as source:
        return json.load(source)


def build_or_locate(arguments):
    if arguments.mcp_dir is None:
        run(['bash', REPOSITORY / 'scripts/package-macos.sh', '--directory-only'])
        return REPOSITORY / 'dist/cqc-osx-arm64'
    return arguments.mcp_dir.expanduser().absolute()


@contextmanager
def installation_directory(distribution):
    distribution.mkdir(parents=True, exist_ok=True)
    # Lock the directory itself so there is no lock file to remove or race to reopen.
    descriptor = os.open(distribution, os.O_RDONLY)
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX)
        yield
    finally:
        os.close(descriptor)


def install_generated(arguments, clients, packaging):
    distribution = Path(os.environ.get('CQC_INSTALL_DIST', REPOSITORY / 'dist')).absolute()
    managed = distribution / 'cqc-installed-plugins'
    packaging['reject_symlinks'](managed)
    with installation_directory(distribution):
        executable = packaging['executable_path'](str(build_or_locate(arguments) / 'cqc'))
        if managed.is_relative_to(executable.parent) or executable.parent.is_relative_to(managed):
            raise ValueError('Plugin marketplaces must not overlap the CQC installation')
        install_staged(managed, clients, packaging, executable)


def install_staged(managed, clients, packaging, executable):
    with tempfile.TemporaryDirectory(prefix='.cqc-plugin-install-', dir=managed.parent) as directory:
        staged = Path(directory)
        packaging['populate'](staged, executable)
        marketplaces = validated_marketplaces(staged, clients, packaging)
        for client in marketplaces:
            validate_destination(managed / client)
        for client, marketplace in marketplaces.items():
            install(client, marketplace, managed / client)


def validate_catalog(marketplace, client):
    marker = '.claude-plugin' if client == 'claude' else '.agents/plugins'
    catalog = read_json(marketplace / marker / 'marketplace.json')
    expected = f'cqc-local-{client}'
    if catalog['name'] != expected:
        raise ValueError(f'Expected marketplace {expected}')
    entry = next(item for item in catalog['plugins'] if item['name'] == 'cqc')
    validate_catalog_source(entry['source'], client)


def validate_mcp(plugin, packaging):
    configuration = read_json(plugin / '.mcp.json')['mcpServers']['cqc']
    command = configuration['command']
    if not isinstance(command, str) or not Path(command).is_absolute():
        raise ValueError('CQC MCP command must be an absolute executable path')
    packaging['executable_path'](command)


def validate_package(root, client, packaging):
    marketplace = root / client
    validate_catalog(marketplace, client)
    plugin = marketplace / 'plugins/cqc'
    manifest = read_json(plugin / f'.{client}-plugin/plugin.json')
    if manifest['name'] != 'cqc':
        raise ValueError('Expected plugin identity cqc')
    validate_mcp(plugin, packaging)
    for relative in ('check-project/SKILL.md', 'check-uncommitted/SKILL.md', 'review-report.md'):
        skill = plugin / 'skills' / relative
        if not skill.is_file():
            raise ValueError(f'Missing generated skill file: {skill}')
    return marketplace.resolve(strict=True)


def validate_catalog_source(source, client):
    expected = './plugins/cqc'
    if client == 'codex':
        source = source['path'] if source['source'] == 'local' else None
    if source != expected:
        raise ValueError('Expected marketplace source ./plugins/cqc')


def records(client, command, cwd, container=None):
    payload = json.loads(run([client, 'plugin', *command, '--json'], capture=True, cwd=cwd))
    if container is not None:
        payload = payload[container]
    if not isinstance(payload, list) or not all(isinstance(item, dict) for item in payload):
        raise ValueError(f'Unexpected JSON inventory from {client}')
    return payload


def existing_registration(client, cwd):
    name = f'cqc-local-{client}'
    plugin_id = f'cqc@{name}'
    if client == 'codex':
        plugins = records(client, ['list'], cwd, 'installed')
        marketplaces = records(client, ['marketplace', 'list'], cwd, 'marketplaces')
        installed = any(item['pluginId'] == plugin_id for item in plugins)
    else:
        plugins = records(client, ['list'], cwd)
        marketplaces = records(client, ['marketplace', 'list'], cwd)
        installed = any(item['id'] == plugin_id and item['scope'] == 'user' for item in plugins)
    registered = marketplace_registered(client, name, marketplaces)
    return installed, registered


def marketplace_registered(client, name, marketplaces):
    if client != 'claude':
        return any(item['name'] == name for item in marketplaces)
    directory = Path(os.environ.get('CLAUDE_CONFIG_DIR', str(Path.home() / '.claude')))
    settings = directory / 'settings.json'
    if not settings.exists():
        return False
    return name in user_marketplaces(read_json(settings))


def user_marketplaces(settings):
    if not isinstance(settings, dict):
        raise ValueError('Claude user settings must be a JSON object')
    declarations = settings.get('extraKnownMarketplaces', {})
    if not isinstance(declarations, dict):
        raise ValueError('Claude extraKnownMarketplaces must be a JSON object')
    return declarations


def installation_commands(client, marketplace):
    name = f'cqc-local-{client}'
    plugin_id = f'cqc@{name}'
    if client == 'claude':
        return (
            ['uninstall', '--scope', 'user', '--keep-data', plugin_id],
            ['marketplace', 'remove', '--scope', 'user', name],
            ['marketplace', 'add', '--scope', 'user', marketplace],
            ['install', '--scope', 'user', plugin_id]
        )
    return (
        ['remove', plugin_id],
        ['marketplace', 'remove', name],
        ['marketplace', 'add', marketplace],
        ['add', plugin_id]
    )


@contextmanager
def publish_marketplace(staged, destination):
    if destination is None:
        yield
        return
    backup = validate_destination(destination)
    destination.parent.mkdir(exist_ok=True)
    try:
        if destination.exists():
            destination.rename(backup)
        staged.rename(destination)
        yield
    except BaseException:
        restore_marketplace(staged, destination, backup)
        raise
    else:
        if backup.exists():
            shutil.rmtree(backup)


def validate_destination(path):
    if path.is_symlink():
        raise ValueError(f'Symlinked marketplace paths are not supported: {path}')
    if path.exists() and not path.is_dir():
        raise ValueError(f'Expected a marketplace directory at {path}')
    return available_backup(path)


def available_backup(path):
    backup = path.with_name(f'.{path.name}-previous')
    if backup.exists() or backup.is_symlink():
        raise ValueError(f'A previous marketplace needs recovery at {backup}')
    return backup


def restore_marketplace(staged, destination, backup):
    if not staged.exists() and destination.exists():
        destination.rename(staged)
    if backup.exists():
        backup.rename(destination)


def install(client, marketplace, destination=None):
    with tempfile.TemporaryDirectory(prefix='cqc-plugin-client-') as cwd:
        refresh_installation(client, marketplace, destination, cwd)
    print(f'CQC installed. Restart {client} to use it.', flush=True)


def refresh_installation(client, marketplace, destination, cwd):
    installed, registered = existing_registration(client, cwd)
    remove_plugin, remove_marketplace, add_marketplace, add_plugin = installation_commands(
        client, destination or marketplace)
    for needed, command in ((installed, remove_plugin), (registered, remove_marketplace)):
        if needed:
            run([client, 'plugin', *command], cwd=cwd)
    with publish_marketplace(marketplace, destination):
        run([client, 'plugin', *add_marketplace], cwd=cwd)
    # The client now references the marketplace, including when plugin activation fails.
    run([client, 'plugin', *add_plugin], cwd=cwd)


def validated_marketplaces(root, clients, packaging):
    return {client: validate_package(root, client, packaging) for client in clients}


def interrupted(signum, _frame):
    raise SystemExit(128 + signum)


def parse_arguments():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog='Run install-plugin.sh without arguments to build once and refresh both clients. '
               'The default executable is <repository>/dist/cqc-osx-arm64/cqc.')
    parser.add_argument('client', choices=('claude', 'codex', 'both'))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--mcp-dir', type=Path,
                      help='Use an existing directory containing cqc instead of building')
    mode.add_argument('packages_root', nargs='?', type=Path,
                      help='Install existing generated packages without building or generating')
    return parser.parse_args()


def install_requested(arguments, clients):
    for client in clients:
        if shutil.which(client) is None:
            raise ValueError(f'{client} CLI was not found in PATH')
    packaging = runpy.run_path(str(REPOSITORY / 'scripts/package-plugins.py'))
    if arguments.packages_root is None:
        install_generated(arguments, clients, packaging)
        return
    root = arguments.packages_root.resolve(strict=True)
    for client, marketplace in validated_marketplaces(root, clients, packaging).items():
        install(client, marketplace)


def main():
    arguments = parse_arguments()
    for interruption in (signal.SIGHUP, signal.SIGTERM):
        signal.signal(interruption, interrupted)
    clients = ('claude', 'codex') if arguments.client == 'both' else (arguments.client,)
    try:
        install_requested(arguments, clients)
    except (OSError, ValueError, KeyError, TypeError, StopIteration, subprocess.CalledProcessError) as error:
        print(f'Cannot install CQC plugin: {error}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
