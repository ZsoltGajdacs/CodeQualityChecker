#!/bin/bash
set -euo pipefail

fail() {
    printf 'CQC installer: %s\n' "$1" >&2
    exit 1
}

select_clients() {
    local selection
    local first second extra
    printf 'Install CQC for which clients?\n  1) Claude Code\n  2) Codex\n' >&2
    while true; do
        printf 'Enter 1, 2, or both (1 2). Press Enter to cancel: ' >&2
        if ! IFS= read -r selection; then
            return 1
        fi
        read -r first second extra <<< "${selection//,/ }"
        case "$first $second $extra" in
            '  ') return 1 ;;
            '1  ') printf 'claude\n'; return ;;
            '2  ') printf 'codex\n'; return ;;
            '1 2 '|'2 1 ') printf 'both\n'; return ;;
            *) printf 'Choose 1, 2, or both.\n' >&2 ;;
        esac
    done
}

discover_clients() {
    # Keep discovery in the bootstrap so it also works with older tagged installers.
    python3 - "$root/dist" "$installers" "$destination/cqc" <<'PY'
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def points_to_release(manifest, executable):
    with manifest.open(encoding='utf-8') as source:
        command = Path(json.load(source)['mcpServers']['cqc']['command'])
    return command.is_absolute() and command.resolve() == executable


def has_previous_package(distribution, installers, client, executable):
    manifest = f'{client}/plugins/cqc/.mcp.json'
    managed = distribution / 'cqc-installed-plugins' / manifest
    legacy = [
        *distribution.glob(f'cqc-plugin-install.*/{manifest}'),
        *installers.glob(f'v*/dist/cqc-plugin-install.*/{manifest}'),
    ]
    return any(path.exists() and points_to_release(path, executable)
               for path in [managed, *legacy])


def installed_plugins(command, cwd, container=None):
    result = subprocess.run(
        [command, 'plugin', 'list', '--json'], cwd=cwd,
        stdin=subprocess.DEVNULL, capture_output=True, text=True, check=True,
    )
    inventory = json.loads(result.stdout)
    if container is not None:
        inventory = inventory[container]
    if not isinstance(inventory, list):
        raise ValueError('expected a list of installed plugins')
    return inventory


def installed_plugin_folder(client, command, cwd):
    if client == 'claude':
        return next((Path(plugin['readFromFolder']) for plugin in installed_plugins(command, cwd)
                     if plugin['id'] == 'cqc@cqc-local-claude' and plugin['scope'] == 'user'), None)

    return next((Path(plugin['source']['path']) for plugin in installed_plugins(command, cwd, 'installed')
                 if plugin['pluginId'] == 'cqc@cqc-local-codex' and plugin['source']['source'] == 'local'),
                None)


distribution, installers, executable = map(Path, sys.argv[1:])
executable = executable.resolve()
detected = []
with tempfile.TemporaryDirectory(prefix='cqc-release-discovery-') as cwd:
    for client in ('claude', 'codex'):
        try:
            command = shutil.which(client)
            if command is None:
                if has_previous_package(distribution, installers, client, executable):
                    raise ValueError(f'Required command not found: {client} (an existing CQC install was found)')
                continue
            plugin = installed_plugin_folder(client, str(Path(command).absolute()), cwd)
            if plugin is not None:
                if not plugin.is_absolute():
                    raise ValueError('expected an absolute installed plugin path')
                if points_to_release(plugin / '.mcp.json', executable):
                    detected.append(client)
        except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.CalledProcessError) as error:
            detail = error.stderr.strip() if isinstance(error, subprocess.CalledProcessError) else ''
            sys.exit(f'CQC installer: Could not check {client} for an existing install: {detail or error}')

print('both' if len(detected) == 2 else ''.join(detected))
PY
}

require_commands() {
    local command
    for command in "$@"; do
        command -v "$command" >/dev/null || fail "Required command not found: $command"
    done
}

require_python() {
    require_commands python3
    python3 -c 'import sys; sys.exit(sys.version_info < (3, 9))' ||
        fail 'Python 3.9 or later is required.'
}

choose_clients() {
    target=''
    update_label=''
    if [[ -f "$destination/cqc" && ! -L "$destination/cqc" ]]; then
        require_python
        target=$(discover_clients) || exit 1
        case "$target" in
            claude) update_label='Claude Code' ;;
            codex) update_label='Codex' ;;
            both) update_label='Claude Code and Codex' ;;
        esac
        if [[ -n "$target" ]]; then
            exec </dev/null
            return
        fi
    fi

    if ! target=$(select_clients); then
        printf 'Installation canceled.\n'
        exit 0
    fi
    require_python
}

cleanup() {
    if [[ -d "$staging/previous" && ! -e "$destination" ]]; then
        if ! mv "$staging/previous" "$destination"; then
            printf 'CQC installer: Previous release retained at %s\n' "$staging/previous" >&2
            return
        fi
    fi
    rm -rf -- "$staging"
}

standalone_root() {
    local home data_root parent
    home=$(CDPATH='' cd -- "$HOME" && pwd -P) || fail 'Could not locate the home directory.'
    case "$package" in
        cqc-osx-arm64) data_root="$home/Library/Application Support" ;;
        cqc-linux-x64)
            case "${XDG_DATA_HOME:-}" in
                /*) data_root="$XDG_DATA_HOME" ;;
                *) data_root="$home/.local/share" ;;
            esac ;;
    esac

    parent="$data_root/CodeQualityChecker"
    while [[ -n "$parent" ]]; do
        [[ ! -L "$parent" ]] || fail 'The application data path contains a symbolic link.'
        parent="${parent%/*}"
    done
    printf '%s\n' "$data_root/CodeQualityChecker"
}

verify_checksum() {
    local archive_path="$1" expected
    read -r expected _ < "$archive_path.sha256" || fail 'Could not read the release checksum.'
    [[ "$expected" =~ ^[[:xdigit:]]{64}$ ]] || fail 'Invalid release checksum.'
    python3 - "$archive_path" "$expected" <<'PY' || fail 'The archive checksum does not match the release checksum.'
import hashlib
import sys

digest = hashlib.sha256()
with open(sys.argv[1], 'rb') as archive:
    for block in iter(lambda: archive.read(1024 * 1024), b''):
        digest.update(block)
sys.exit(digest.hexdigest() != sys.argv[2].lower())
PY
}

tagged_skill_exists() {
    local cache="$1" source="$2" file="$3" status
    if [[ -d "$cache" ]]; then
        [[ -f "$cache/$file" ]]
        return
    fi
    status=$(curl "${curl_options[@]}" --head --output /dev/null --write-out '%{http_code}' "$source/$file") ||
        [[ "$status" == 404 ]] || fail "Could not locate $file in $tag."
    case "$status" in
        200) return 0 ;;
        404) return 1 ;;
        *) fail "Unexpected response probing $file in $tag: HTTP $status." ;;
    esac
}

release_skill_files() {
    local cache="$1" source="$2"
    local project_skill=plugins/skills/check-project/SKILL.md
    local project_active=plugins/skills/check-project-active/SKILL.md
    local uncommitted_active=plugins/skills/check-uncommitted-active/SKILL.md
    if ! tagged_skill_exists "$cache" "$source" "$project_skill"; then
        printf '%s\n' plugins/skills/cqc-review/SKILL.md
        return
    fi

    printf '%s\n' "$project_skill" plugins/skills/check-uncommitted/SKILL.md plugins/skills/review-report.md
    local active_count=0
    if tagged_skill_exists "$cache" "$source" "$project_active"; then
        active_count=$((active_count + 1))
    fi
    if tagged_skill_exists "$cache" "$source" "$uncommitted_active"; then
        active_count=$((active_count + 1))
    fi
    case "$active_count" in
        0) ;;
        2) printf '%s\n' "$project_active" "$uncommitted_active" ;;
        *) fail "Incomplete active check skills in $tag." ;;
    esac
}

prepare_tagged_installer() {
    local installers="$1"
    local staged_installer="$staging/installer"
    local source="https://raw.githubusercontent.com/ZsoltGajdacs/CodeQualityChecker/$tag"
    local skill_files file
    local files=(
        scripts/install-plugin.sh
        scripts/install-plugin.py
        scripts/package-plugins.py
        plugins/claude/.claude-plugin/plugin.json
        plugins/codex/.codex-plugin/plugin.json
    )

    installer_root="$installers/$tag"
    [[ ! -L "$installers" && ! -L "$installer_root" ]] || fail 'The plugin installer path contains a symbolic link.'
    skill_files=$(release_skill_files "$installer_root" "$source")
    while IFS= read -r file; do
        files+=("$file")
    done <<< "$skill_files"
    if [[ -d "$installer_root" ]]; then
        for file in "${files[@]}"; do
            [[ -s "$installer_root/$file" ]] || fail "Missing plugin installer file: $installer_root/$file"
        done
        [[ -x "$installer_root/scripts/install-plugin.sh" ]] || fail 'The cached plugin installer is not executable.'
        return
    fi
    [[ ! -e "$installer_root" ]] || fail "Expected a directory at $installer_root"
    for file in "${files[@]}"; do
        mkdir -p -- "$staged_installer/${file%/*}"
        curl "${curl_options[@]}" --output "$staged_installer/$file" "$source/$file" ||
            fail "Could not download $file from $tag."
        [[ -s "$staged_installer/$file" ]] || fail "Empty plugin installer file from $tag: $file"
    done
    chmod +x "$staged_installer/scripts/install-plugin.sh"
    # Older tagged installers register marketplaces beneath their own directory.
    if grep -Fq 'CQC_INSTALL_DIST' "$staged_installer/scripts/install-plugin.py"; then
        installer_root="$staged_installer"
        return
    fi
    mkdir -p -- "$installers"
    mv "$staged_installer" "$installer_root"
}

resolve_installation() {
    case "$(uname -sm)" in
        'Darwin arm64') package=cqc-osx-arm64; platform='macOS Apple Silicon' ;;
        'Linux x86_64') package=cqc-linux-x64; platform='Linux x86-64' ;;
        *) fail 'The published release requires macOS on Apple Silicon or Linux on x86-64.' ;;
    esac

    case "$#" in
        0)
            root=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
            installers="$root/dist/installers"
            ;;
        1)
            [[ $1 == --standalone ]] || fail 'Usage: install.sh [--standalone]'
            root=$(standalone_root)
            installers="$root/installers"
            ;;
        *) fail 'Usage: install.sh [--standalone]' ;;
    esac
    release_dir="$root/dist/release"
    destination="$release_dir/$package"
    [[ ! -L "$root/dist" && ! -L "$release_dir" && ! -L "$destination" ]] ||
        fail 'The release install path contains a symbolic link.'
    [[ ! -e "$destination" || -d "$destination" ]] || fail "Expected a directory at $destination"
}

install_release() {
    local latest tag archive asset installer_root
    local releases='https://github.com/ZsoltGajdacs/CodeQualityChecker/releases'
    local curl_options=(--fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 2)

    mkdir -p -- "$release_dir"
    staging="$release_dir/.installing"
    mkdir -- "$staging" || fail "Could not reserve $staging. Another installer may be running."
    trap cleanup EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM

    latest=$(curl "${curl_options[@]}" --output /dev/null --write-out '%{url_effective}' "$releases/latest") ||
        fail 'Could not resolve the latest GitHub release.'
    tag=${latest#"$releases/tag/"}
    [[ "$latest" == "$releases/tag/$tag" && "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
        fail 'GitHub did not return a versioned release.'

    if [[ -n "$update_label" ]]; then
        printf 'Updating CQC %s for %s.\n' "$tag" "$update_label"
    fi
    archive="$package.tar.gz"
    printf 'Downloading CQC %s for %s.\n' "$tag" "$platform"
    for asset in "$archive" "$archive.sha256"; do
        curl "${curl_options[@]}" --output "$staging/$asset" "$releases/download/$tag/$asset" ||
            fail "Could not download $asset from $tag."
    done

    verify_checksum "$staging/$archive"
    tar -xzf "$staging/$archive" -C "$staging" || fail 'Could not extract the release archive.'
    [[ -f "$staging/$package/cqc" && -x "$staging/$package/cqc" && ! -L "$staging/$package/cqc" ]] ||
        fail 'The release archive is missing the CQC executable.'

    prepare_tagged_installer "$installers"
    if [[ -d "$destination" ]]; then
        mv "$destination" "$staging/previous"
    fi
    mv "$staging/$package" "$destination"
    CQC_INSTALL_DIST="$root/dist" "$installer_root/scripts/install-plugin.sh" "$target" --mcp-dir "$destination"
}

resolve_installation "$@"
choose_clients
if [[ $target == both ]]; then
    require_commands claude codex
else
    require_commands "$target"
fi
require_commands curl tar
install_release
