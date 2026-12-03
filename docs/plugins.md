# Local Claude Code and Codex plugins

The `cqc` plugins connect to a local CQC installation on macOS Apple Silicon or Linux x86-64 and share four skills. `check-project` and `check-uncommitted` run static reviews of the repository or working-tree changes. `check-project-active` and `check-uncommitted-active` use the same scopes and require authorization for project-controlled restores, builds, and tests. Inspection and check tools return schema-v3 summaries. `get_report_page` retrieves details without repeating analysis. Keep the complete MCP directory in place so the server can find its bundled runtimes.

## Install the latest release

Use the [README install command](../README.md#install-on-macos-and-linux) to install CQC under `~/Library/Application Support/CodeQualityChecker` on macOS or `~/.local/share/CodeQualityChecker` on Linux. On Linux, an absolute `XDG_DATA_HOME` overrides `~/.local/share`. The installer downloads the plugin files from the same release tag as the runtime. Git, Python 3.9 or later, and the selected client CLIs must be on `PATH`. When no installed plugins point to this release location, the installer asks where to install them. Enter `1` for Claude Code, `2` for Codex, or `1 2` for both. Press Enter on an empty prompt to cancel.

Run `./install.sh` from a checkout to keep the installation under that checkout's `dist/` directory. Both modes pair the runtime and plugin files from the same release tag, verify the release archive against its SHA-256 checksum, and remove temporary downloads after installation. Keep the installation directory in place because client registrations use absolute paths.

Rerun the same command to update. The installer shows the release and refreshes the runtime and the clients whose installed CQC plugins point to it, without prompting. Refreshing reinstalls and enables the plugin, including in clients where it was disabled. If the installer cannot verify an existing plugin during discovery, fix the reported issue and rerun the command. Restart the refreshed clients afterward.

For a manual setup, extract the [release archive](https://github.com/ZsoltGajdacs/CodeQualityChecker/releases/latest) for your platform into a permanent directory and keep the server, workers, and bundled runtimes together. The executable serves MCP over stdio and writes logs to stderr. A Linux Codex MCP configuration uses the extracted executable path.

```toml
[mcp_servers.cqc]
command = "/absolute/path/cqc-linux-x64/cqc"
```

## Generate

From this repository, with Python 3.9 or later:

```sh
python3 scripts/package-plugins.py \
  --cqc-executable /absolute/path/to/cqc-osx-arm64/cqc
```

The default output is `dist/cqc-plugins/`, with independent `claude/` and `codex/` local marketplace directories. Use `--output dist/cqc-plugins-next` for another generation. Output must be a new or empty directory strictly inside this repository's `dist/`; existing nonempty directories are preserved. Symlinked input/output paths are rejected; pass the real installation path. Executable existence and permission are checked during generation; use the smoke check below to verify that its runtime files are usable.

Each generated plugin contains its client manifest, `.mcp.json`, and a copy of the shared `plugins/skills/` directory. The MCP command is the executable's absolute path, launched directly without a shell. Paths containing spaces work. Generation does not launch CQC, install software, download files, or edit client settings. Generated JSON contains a machine-specific path; regenerate it for another machine.

## Install locally

Run the shared installer from any working directory to rebuild the executable at `dist/cqc-osx-arm64/cqc` and refresh the skills for both clients. Both client CLIs must be on `PATH`.

```sh
/absolute/path/to/CodeQualityChecker/scripts/install-plugin.sh
```

To refresh a single client, run its wrapper:

```sh
/absolute/path/to/CodeQualityChecker/scripts/install-claude-plugin.sh
/absolute/path/to/CodeQualityChecker/scripts/install-codex-plugin.sh
```

With no arguments, each installer builds and smoke-tests the self-contained MCP directory once. Installers reuse one marketplace directory per client under `dist/cqc-installed-plugins/` and remove staging files when they exit. The generated `.mcp.json` keeps the absolute executable path in this checkout. Keep the marketplace directories at their registered locations and restart the refreshed clients to load the updated executable and skills.

The local installer builds from source by default on macOS Apple Silicon. See the [distribution prerequisites](distribution.md) for the required toolchains. On Linux, build with `./scripts/package.sh` and pass `--mcp-dir "$PWD/dist/cqc-linux-x64"` to the local installer. The target client CLI must be on `PATH`. Build and generation failures stop before changing client settings.

To use an already-built MCP directory and skip the build:

```sh
./scripts/install-plugin.sh both --mcp-dir "/absolute/path/to/cqc-osx-arm64"
./scripts/install-codex-plugin.sh --mcp-dir "/absolute/path/to/cqc-osx-arm64"
./scripts/install-claude-plugin.sh --mcp-dir "/absolute/path/to/cqc-osx-arm64"
```

To install an already-generated plugin package without building or generating, pass its root as the sole positional argument, for example `./scripts/install-codex-plugin.sh "dist/my plugin packages"`. This cannot be combined with `--mcp-dir`. Use `--help` for usage. All modes validate the MCP executable and package files before refreshing client settings. If a client operation fails after refresh starts, fix the reported error and rerun the installer.

For isolated verification, set `CLAUDE_CONFIG_DIR` or `CODEX_HOME` to a temporary directory for the respective command. Use `--help` to see script usage.

Replace `/absolute/path/to/CodeQualityChecker` below with this checkout's path. Run the commands for the client you use. They explicitly register and install the local marketplace in your client settings; no public repository or publication is involved.

Claude Code:

```sh
claude plugin marketplace add /absolute/path/to/CodeQualityChecker/dist/cqc-plugins/claude
claude plugin install cqc@cqc-local-claude
claude plugin details cqc@cqc-local-claude
```

Restart Claude Code after installation or update. Type `/cqc:check-` to see the static and active review skills. For a temporary session without persistent installation, use `claude --plugin-dir /absolute/path/to/CodeQualityChecker/dist/cqc-plugins/claude/plugins/cqc`.

Codex:

```sh
codex plugin marketplace add /absolute/path/to/CodeQualityChecker/dist/cqc-plugins/codex
codex plugin add cqc@cqc-local-codex
codex plugin list
```

Restart Codex, including the desktop app if used, and open a new chat so plugin skills and MCP tools load. Type `$cqc:check-` to see the static and active review skills. Local plugin support depends on client version. Client formats follow the [Codex packaging guide](https://developers.openai.com/plugins/build/plugins) and [Claude plugin reference](https://code.claude.com/docs/en/plugins-reference).

CQC reports scores separately by family and leaves missing coverage incomplete. [Evidence and execution](evidence.md)

## Migrate fixed-scope MCP calls

The split is a breaking MCP input change. The four fixed-scope tools reject the `execute` field even when its value is `false`.

| Previous request | Current request |
| --- | --- |
| `check_code_quality` with omitted `execute` or `execute: false` | Call `check_code_quality` and omit `execute` |
| `check_uncommitted_changes_quality` with omitted `execute` or `execute: false` | Call `check_uncommitted_changes_quality` and omit `execute` |
| `check_code_quality` with `execute: true` | Call `check_code_quality_active` and omit `execute` |
| `check_uncommitted_changes_quality` with `execute: true` | Call `check_uncommitted_changes_quality_active` and omit `execute` |

All four tools take `projectRoot` and optional `configPath` and `timeoutSeconds` in the nested `request`. Tools such as `check_all` that accept a configurable execution mode still use `execute`.

## Update, relocate, or remove

Keep the generated marketplace directories available at their registered locations. Rerun an installer to rebuild and refresh its plugin, or use `--mcp-dir` after moving a prebuilt MCP installation. The installer removes only that client's matching CQC plugin/catalog before adding the prepared package, ensuring cached copies pick up the new command and skills. Restart the client afterward. Moving only the plugin directory does not update the absolute CQC command. For manual installation, uninstall/remove the old local marketplace before adding the newly generated output.

Remove Claude's local installation:

```sh
claude plugin uninstall cqc@cqc-local-claude
claude plugin marketplace remove cqc-local-claude
```

Remove Codex's local installation:

```sh
codex plugin remove cqc@cqc-local-codex
codex plugin marketplace remove cqc-local-codex
```

Restart the client after removal. These commands do not remove the separately extracted server. Disable or remove any previous manual `cqc` MCP registration through the client's own MCP settings before enabling the plugin, to avoid duplicate servers/tools. Packaging never changes those registrations for you.

## Verify

Run `./scripts/verify-local.sh` to build the package and run the installer and plugin checks in order. [Local acceptance prerequisites](distribution.md#local-acceptance)

The packaging tests verify path handling and output protection. The MCP smoke test starts the real server using both generated configurations, discovers the tools, and exercises Java, C#, and TypeScript/React fixtures. It checks raw pages, bounded messages, hotspot scores, missing Java/C# coverage, resolved TypeScript dependencies, unsupported source handling, and unchanged fixture bytes. It also compares the generated skills with their canonical sources.

The installer tests exercise the public entrypoints in a disposable checkout with build/client command stand-ins and the real package generator. They verify default build order, the configured MCP path, prebuilt overrides, refresh, and failures before settings changes. Client refresh commands run from a neutral temporary directory. Claude user marketplace declarations are checked in user settings, since its cached marketplace inventory can also contain project registrations.

The client verifier uses temporary `CODEX_HOME` and `CLAUDE_CONFIG_DIR` directories, without copying credentials or calling a model. It checks persistent local installation and component discovery, plus the live MCP tool catalog in Codex through its app-server protocol. Claude's inventory check is supplemented by the independent real-MCP smoke check. Run it from a context that permits local server processes.

For a missing server, restore the original complete extracted installation or regenerate with a valid path. A successful manifest check alone does not prove the server can start. Public-directory warnings about listing assets are separate from strict local plugin validation; public submission is deferred.

## Historical validation evidence for 0.1.0

Verified on 2026-11-09: six packaging tests passed; canonical skill and strict Claude plugin/marketplace validation passed; both generated MCP configurations invoked all six tools successfully. Codex 0.166.0 discovered the enabled skill and six live tools; Claude Code 2.1.306 discovered the skill and reported its MCP server connected. All five touched Python files received Code Health 10.0, and the change safeguard passed. Normal client settings were left unchanged.

The build-enabled installers were additionally run with no arguments against the real pinned toolchain and disposable client settings. Both completed the full packaged MCP build and six-tool smoke test, generated their plugin packages, and installed a cached MCP command pointing to this checkout's `dist/cqc-osx-arm64/cqc`.

All 13 installer tests passed. Real prebuilt installs into both clients also verified that changing MCP directories with spaces updates the cached command. Claude user installation succeeded with an existing project-only CQC catalog while preserving project settings byte-for-byte. The installer helper and its tests received Code Health 10.0; shell wrappers passed ShellCheck.

The independent skill review walked through these scenarios; it did not run model-driven evaluations:

| Request or condition | Expected skill behavior |
| --- | --- |
| Review a diff only | Inspect project, check changed files, report findings without edits |
| Fix a complexity issue | Check selected paths, preserve behavior, apply requested fixes, run authorized tests, recheck |
| Coverage evidence missing | Preserve null scores and incomplete statuses; explain missing evidence |
| MCP unavailable | Report the connection blocker; do not invent results or install/configure software |
| Python-only repository | Report unsupported source; do not claim Java/C# analysis |
| Gradle Java source | Allow source-only analysis while identifying unsupported Gradle execution |

The plugin manifests and skill introduce no server API changes, hooks, or automatic commit gates. Publication, downloads, other operating systems, and server/runtime bundling are outside this version.
