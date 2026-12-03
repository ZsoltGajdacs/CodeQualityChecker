# CodeQualityChecker

A local MCP server for deterministic Java, C#, TypeScript, and React code reviews.

## Install on macOS and Linux

The installer supports macOS on Apple Silicon and Linux x86-64 on Ubuntu 24.04 LTS.

Copy this command into your terminal:

```sh
cqc_installer=$(curl -fsSL https://raw.githubusercontent.com/ZsoltGajdacs/CodeQualityChecker/master/install.sh) &&
  /bin/bash -c "$cqc_installer" cqc-install --standalone
```

On first install, choose `1` for Claude Code, `2` for Codex, or `1 2` for both. The installer verifies the platform's archive from the latest GitHub release and installs CQC and the matching check skills. You need Git, Python 3.9 or later, and the selected client CLIs on `PATH`. Rerun the same command to update. The installer shows the release and automatically refreshes the clients already configured for that release location. Restart those clients afterward. [View the installer](install.sh) · [Installation options](docs/plugins.md)

## Use CQC

In Claude Code, type `/cqc:check-`. In Codex, type `$cqc:check-`. Choose one of the four skills for your scope and execution mode. The skills take no arguments. Active checks require explicit authorization to run project-controlled restores, builds, and tests in the checkout.

| Skill | MCP tool | What it returns |
| --- | --- | --- |
| `check-project` | `check_code_quality` | Static complexity, duplication, and Git-backed change hotspots across the repository |
| `check-uncommitted` | `check_uncommitted_changes_quality` | Static assessments for staged, unstaged, and untracked changes |
| `check-project-active` | `check_code_quality_active` | Evidence-backed quality assessments and applicable offline SonarSource findings across the repository |
| `check-uncommitted-active` | `check_uncommitted_changes_quality_active` | Evidence-backed quality assessments for touched code and applicable offline SonarSource findings for touched lines and full new files |

Each check returns family summaries, diagnostics, and a report ID for paging. Active checks can collect coverage and reference evidence using supported Java and C# integrations. The bundled SonarSource analyzers cover C# and TypeScript/React, and their findings carry zero score deduction. [Evidence and execution](docs/evidence.md)

For existing MCP integrations, choose the fixed-scope tool by name and omit `execute`. Calls that previously used `execute: true` must switch to the corresponding active tool. [MCP migration](docs/plugins.md#migrate-fixed-scope-mcp-calls)

| MCP tool | Purpose |
| --- | --- |
| `inspect_project` | Detect languages, modules, and prerequisites |
| `check_test_quality` | Assess test structure and assertions |
| `check_duplication` | Find structural duplication |
| `check_dependencies` | Find dependency cycles and coupling |
| `check_hotspots` | Score change hotspots using local Git history, constructor size, and class length |
| `check_all` | Run all five scoring families and, with execution enabled, local Sonar rules |
| `get_report_page` | Read details from a completed report and filter diagnostic pages by exact code |

Each check-family score starts at 10 and deducts one point per distinct scored finding. Family summaries count scored, incomplete, and not-applicable class and file entities. [Ruleset and configuration](docs/ruleset.md)

## Development

See the [architecture](docs/architecture.md), [build and packaging guide](docs/distribution.md), and [third-party notices](THIRD_PARTY.md).
