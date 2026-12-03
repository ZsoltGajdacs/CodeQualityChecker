# macOS and Linux distributions

The macOS arm64 and Linux x86-64 distributions run the native Rust MCP server as `cqc`. Keep `csharp-worker/`, `java-worker.jar`, `maven-metadata.jar`, `typescript-worker/`, the bundled runtimes, and legal notices together. Source analysis starts the .NET, Java, and Node workers only when their language is present. Explicit Java and C# builds and tests use the target project's toolchains.

## GitHub releases

The release workflow runs on pushes to `master`. It creates one version tag and draft, then builds and smoke-tests the tagged source on macOS arm64 and Ubuntu 24.04 x86-64 in parallel. It attaches `cqc-osx-arm64.tar.gz`, `cqc-linux-x64.tar.gz`, and their `.sha256` files before publishing. If a run fails after tagging, rerun it to resume the same release. If a later push has already been tagged and includes an older untagged push, the older run skips release creation.

The first release is `v0.3.0`. Subsequent versions use the highest Conventional Commit bump since the previous tag. A breaking change bumps the major version, a `feat` bumps the minor version, and other pushes bump the patch version. See the commit guidance in [AGENTS.md](../AGENTS.md).

## Linux runtime prerequisites

The Linux release targets Ubuntu 24.04 LTS x86-64 with glibc. For a minimal installation, use Git and the .NET runtime's Ubuntu system dependencies. These include `ca-certificates`, `libc6`, `libgcc-s1`, `libgssapi-krb5-2`, `libicu74`, `libssl3t64`, `libstdc++6`, `tzdata`, and `zlib1g`. The archive bundles the C# worker runtime, Java, and Node. [Ubuntu dependencies for self-contained .NET applications](https://learn.microsoft.com/en-us/dotnet/core/install/linux-ubuntu-install?pivots=os-linux-ubuntu-2404#dependencies)

## Build prerequisites and pins

- Rust, pinned by `rust-toolchain.toml`, with the host dependencies locked in `Cargo.lock`.
- .NET SDK 11.0.100 (`scripts/global.json`) for packaging. The development SDK is pinned separately in the root `global.json`. NuGet versions and transitive dependencies are recorded in project lock files.
- Maven, with Java worker dependencies/plugins pinned in its POM.
- Node 24 and npm to install the locked TypeScript worker dependencies during packaging.
- `JAVA_HOME` pointing to JetBrains Runtime SDK `25.0.2+10-b300.57`, JBRSDK/JCEF edition for the current platform. Use `Contents/Home` inside the macOS SDK or the extracted SDK directory on Linux.
- Python 3 for packaging metadata and MCP smoke testing.

`upstream.lock.json` pins the JDK archive, release-file hash, and SHA-256 of every transitively linked JMOD for each platform. The image includes `java.se` for complete standard Java API availability, plus compiler and support modules. The packaging script rejects mismatched runtime files or a different linked module set. The installed JDK's release metadata records the source revision and vendor build details. The release workflow downloads the pinned JDK on its runner. Local builds use the JDK at `JAVA_HOME`. [JetBrainsRuntime](https://github.com/JetBrains/JetBrainsRuntime)

Run:

```sh
export JAVA_HOME=/absolute/path/to/pinned/jdk-home
./scripts/package.sh
```

The script compiles the Rust server, publishes the self-contained Roslyn worker, builds the Java worker and Maven metadata extension, stages the TypeScript worker, and records runtime versions and file hashes. It downloads the official Node archive for the current platform and verifies its pinned SHA-256 before extracting the runtime. Set `CQC_NODE_ARCHIVE` to use a previously downloaded archive with the same checksum. The MCP smoke test runs with only Git on `PATH`. It checks React complexity, a resolved module cycle, unchanged source-only inputs, and C# and TypeScript Sonar findings in both paged and raw reports. On Apple Silicon, `./scripts/package-macos.sh` also invokes the shared packager.

Outputs:

- `dist/cqc-osx-arm64/` or `dist/cqc-linux-x64/` contains the usable server directory.
- The sibling `.tar.gz` archive and `.tar.gz.sha256` checksum use the same platform name.
- `build-manifest.json` inside the directory: package file hashes and build/runtime versions.

## Local acceptance

Run `./scripts/verify-local.sh` on Apple Silicon from the checkout. It runs the workspace and architecture tests, builds and checks both host implementations, verifies MCP and execution parity, and exercises the installer and both plugins in disposable settings. It tests a temporary copy of the current working files, stops on the first failure, and removes the verification checkout, packages, and test files on exit. On Ubuntu x86-64, run `cargo test --workspace --locked` and `./scripts/package.sh`, then use `CQC_TEST_RELEASE_DIR="$PWD/dist" python3 scripts/test-install-plugin.py` to exercise the built archive through the README command.

Along with the packaging prerequisites above, install the .NET 10 SDK pinned by the root `global.json` for the reference suite and C# execution fixtures. If .NET 10 and .NET 11 are installed in separate locations, keep .NET 11 on `PATH` and set `CQC_ACCEPTANCE_DOTNET10_ROOT` to the absolute directory containing the .NET 10 `dotnet` executable. Put both the Codex and Claude Code CLIs on `PATH` for the plugin checks.

## Reference build and rollback

Build the previous .NET host in a separate directory for differential verification:

```sh
CQC_PACKAGE_HOST=dotnet CQC_PACKAGE_CANDIDATE=1 ./scripts/package-macos.sh
python3 scripts/parity-mcp.py dist/dotnet-candidate/cqc-osx-arm64 dist/cqc-osx-arm64
python3 scripts/parity-evidence.py dist/dotnet-candidate/cqc-osx-arm64 dist/cqc-osx-arm64
```

The previous published Apple Silicon archive remains the rollback artifact. Its bundled tools can read the Rust release's compatible evidence archives.

For an independent rerun:

```sh
python3 scripts/smoke-package.py dist/cqc-osx-arm64
```

Run the same test with network access blocked on macOS.

```sh
/usr/bin/sandbox-exec -p '(version 1)(allow default)(deny network*)' \
  python3 scripts/smoke-package.py dist/cqc-osx-arm64
```

The package includes Java and .NET runtime notices, Rust dependency licenses, upstream attribution, and documentation. See [Third-party attribution](../THIRD_PARTY.md) for the corresponding Sonar analyzer source and how to replace the bundled builds. Preserve these files when redistributing. Packaging applies no Developer ID signature or notarization.
