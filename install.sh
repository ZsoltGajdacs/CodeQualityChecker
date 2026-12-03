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

if [[ $# -eq 1 && $1 == --standalone ]]; then
    standalone=true
elif [[ $# -eq 0 ]]; then
    standalone=false
else
    fail 'Usage: install.sh [--standalone]'
fi

if ! target=$(select_clients); then
    printf 'Installation canceled.\n'
    exit 0
fi

case "$(uname -sm)" in
    'Darwin arm64') package=cqc-osx-arm64; platform='macOS Apple Silicon' ;;
    'Linux x86_64') package=cqc-linux-x64; platform='Linux x86-64' ;;
    *) fail 'The published release requires macOS on Apple Silicon or Linux on x86-64.' ;;
esac
if [[ $target == both ]]; then
    clients=(claude codex)
else
    clients=("$target")
fi
for command in "${clients[@]}" curl python3 tar; do
    command -v "$command" >/dev/null || fail "Required command not found: $command"
done
python3 -c 'import sys; sys.exit(sys.version_info < (3, 9))' || fail 'Python 3.9 or later is required.'

if "$standalone"; then
    root=$(standalone_root)
else
    root=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
fi
release_dir="$root/dist/release"
destination="$release_dir/$package"
[[ ! -L "$root/dist" && ! -L "$release_dir" && ! -L "$destination" ]] || fail 'The release install path contains a symbolic link.'
[[ ! -e "$destination" || -d "$destination" ]] || fail "Expected a directory at $destination"

mkdir -p -- "$release_dir"
staging="$release_dir/.installing"
mkdir -- "$staging" || fail "Could not reserve $staging. Another installer may be running."
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

releases='https://github.com/ZsoltGajdacs/CodeQualityChecker/releases'
curl_options=(--fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 2)
latest=$(curl "${curl_options[@]}" --output /dev/null --write-out '%{url_effective}' "$releases/latest") ||
    fail 'Could not resolve the latest GitHub release.'
tag=${latest#"$releases/tag/"}
[[ "$latest" == "$releases/tag/$tag" && "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
    fail 'GitHub did not return a versioned release.'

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

if "$standalone"; then
    prepare_tagged_installer "$root/installers"
else
    prepare_tagged_installer "$root/dist/installers"
fi
if [[ -d "$destination" ]]; then
    mv "$destination" "$staging/previous"
fi
mv "$staging/$package" "$destination"
CQC_INSTALL_DIST="$root/dist" "$installer_root/scripts/install-plugin.sh" "$target" --mcp-dir "$destination"
