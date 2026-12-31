# windbot-rs

WindBot is a YGOPro duel bot available as a Rust executable and library. Cargo builds the C# duel engine as a NativeAOT static library and links it into the final program. Decks, dialogs and the HTTP icon are embedded.

## Build and run

Install Rust 1.85 or later, the .NET 10 SDK and the native toolchain for your target. Run these commands from the repository root.

```sh
cargo build
cargo build --release
cargo run --example list
```

The default build produces `target/debug/winbot` (`winbot.exe` on Windows) and the Rust library. Release builds use `target/release`. The executable reads a YGOPro card database at runtime. Start a duel host, then run the bot with the path to your database.

```sh
./target/release/winbot CardDataPath=cards.cdb Deck=Blue-Eyes Host=127.0.0.1 Port=7911
```

## Use as a dependency

For a local checkout, use the following dependency. Replace the path with your checkout or use `git = "https://github.com/jwyxym/windbot", branch = "windbot-rs"` after the branch is available remotely.

```toml
[dependencies]
windbot-rs = { path = "../windbot", default-features = false, features = ["link-native"] }
```

This selects the library without the CLI feature. See the platform linker requirements below, especially the Windows static CRT and Linux module retention flags.

- `windbot_rs::list_bots()` returns JSON rows containing the display name, AI identifier, deck resource, dialog resource and level.
- `windbot_rs::load_cards` accepts vectors or slices of `Card` or `&Card`. Use `load_cards(&cards)` to keep the vector or `load_cards(cards)` to move it. Load cards before starting bots or the server. The native engine copies the borrowed records during this call, so the caller can release the input immediately. The native `windbot_load_cards` ABI now takes a record pointer, count and stride. Rebuild older NativeAOT libraries before use because the previous JSON ABI used the same symbol.
- `windbot_rs::run(Some(r#"{"Deck":"Blue-Eyes"}"#))` runs one bot. Pass `None` for a random Normal deck. JSON keys match `WindBotInfo` and are case-sensitive.
- `windbot_rs::serve(2399, None)` starts the HTTP server. Both `serve` and `run` block the calling thread. Card data cannot be replaced while either is active.

## Command-line options

- `Name`: Optional nickname override. If omitted, uses the selected bot's Chinese name from `Game/AI/DecksManager.Registry.cs`.
- `Deck`: The built-in deck AI to use. Leave this empty to select a random deck with the `Normal` level. Deck names are defined by the executors in `Game/AI/Decks`.
- `DeckFile`: Optional external `.ydk` override. Without an override, the selected AI uses its embedded deck, regardless of files in the working directory. `Lucky` and `Test` are custom-deck test AIs: their `AI_Test.ydk` is absent from the repository, so they require `DeckFile` or `DeckCode`.
- `DeckCode` overrides `DeckFile` and the embedded deck. An invalid [DeckCode](#deckcode) fails to load without falling back to a file.
- `Dialog`: Optional external JSON file or embedded dialog name. If omitted, uses the selected bot's embedded dialog configured in `Game/AI/DecksManager.Registry.cs`.
- `Host`: The host name or IP address of the YGOPro server.
- `Port`: The server port.
- `HostInfo`: The room password.
- `Version`: The YGOPro protocol version.
- `Hand`: For testing your deck, forces the bot's rock-paper-scissors choice: `1` for Scissors, `2` for Rock, or `3` for Paper. The default behavior is random for most deck AIs.
- `Seed` sets a signed 32-bit random seed for one bot. Zero uses automatic seeding. Avoid identical or opposite seeds for opposing bots because they can tie indefinitely in rock-paper-scissors.
- `GoFirst=True` forces the bot to choose first turn when possible. The default, `False`, leaves the choice to the deck AI.
- `Chat`: Set to `False` to disable bot chat. The default is `True`.
- `Debug=True` enables compressed JSONL duel logs. The default is `False`.
- `CardDataPath` selects the card database. The default is `cards.cdb`.
- `UsePreErrataEffects=True` selects pre-errata AI decisions for a single bot. The default is false.
- `ServerMode` and `ServerPort`: Enable the HTTP server mode and set its port. The default port is `2399`.

## DeckCode

Use standard Base64 to encode the binary YGOPro `UpdateDeck` payload. Omit the packet length and message ID. Write every value as a little-endian 32-bit signed integer in the following order.

| Field | Values |
| --- | --- |
| Main and extra deck count (`N`) | Total number of cards in both decks |
| Side deck count (`S`) | Number of side deck cards, or `0` for an empty side deck |
| Main and extra deck IDs | `N` card IDs, main deck first, then extra deck |
| Side deck IDs | `S` card IDs |

Repeat each card ID once per copy. The decoded payload must contain exactly `8 + 4 × (N + S)` bytes. As with a `.ydk` file, WindBot uses the local card database to identify extra deck cards and skips unknown IDs.

For a small encoding example, take one main deck card (`89631139`), one extra deck card (`23995346`) and one side deck card (`14558127`). Encoding the five integers `2, 1, 89631139, 23995346, 14558127` gives the following option.

```text
DeckCode=AgAAAAEAAACjqVcF0iNuAa8j3gA=
```

## Server mode

Start the server from the repository root.

```sh
./target/release/winbot ServerMode=True ServerPort=2399 CardDataPath=cards.cdb
```

`ServerPort` defaults to `2399`. Each accepted request starts a separate bot thread. The Rust library also exposes the blocking `serve(port, options)` function; call `load_cards` first.

```text
http://127.0.0.1:2399/?name=%E2%91%A8&deck=Blue-Eyes&host=127.0.0.1&port=7911&dialog=cirno.zh-CN
```

Query parameter names are lowercase. Supported parameters are `name`, `deck`, `host`, `port`, `dialog`, `version`, `password`, `hand`, `deckcode`, `seed`, `gofirst`, `logid`, and `chat`. The `host` and `port` parameters are required. If `name` is omitted, uses the selected bot's Chinese name. `deckfile` is not supported.

URL-encode `deckcode`, especially `+` as `%2B`. The worker checks the code after the request is accepted. Set `seed` from 1 to 2147483647 or omit it for automatic seeding. Use `gofirst=true` to force first turn.

The server listens on 127.0.0.1. GET /runbot accepts the same parameters as /. GET /bots and /bots.json list the built-in Normal decks. GET /favicon.ico returns the embedded icon.

## Duel logs

Set `Debug=True` at launch. The server ignores the HTTP `debug` parameter. Rust hosts can pass JSON logging options to `serve(port, Some(options))`. Calling `serve(port, None)` uses the defaults.

Logs contain the bot's hand and deck. `DebugLogDirectory` defaults to `Logs` beside the executable. `DebugLogSave` accepts `All` (default), `Error`, `Warning` and `None`. See [LogViewer](LogViewer/README.md) for analysis and the log format.

**Save selected duel logs on demand.** For regression runs, start the server with `Debug=True DebugPrintToConsole=False DebugLogSave=Warning DebugLogCache=True`. This automatically saves warnings, errors and unknown results. Use `DebugLogSave=None` to save only on request. HTTP clients cannot change these process settings.

Append `&logid=550e8400e29b41d4a716446655440000` to `GET /runbot` to request caching for the first duel. Generate a fresh GUID per bot using 32 hexadecimal digits without hyphens. WindBot lowercases the ID and uses it in both the recording and the filename. Omit `logid` to skip caching. An occupied ID returns 409. All three endpoints return 400 for malformed IDs and 409 for cache requests when debugging or caching is disabled.

| Request | Response |
| --- | --- |
| `POST /logs/{logid}/save` | 200 if saved now or previously, 202 with `success: false` while recording or saving (retry later), 404 if unavailable, 500 if recording or saving failed. A failed write can be retried while the data remains cached. |
| `DELETE /logs/{logid}` | 200 even if already released or missing, 409 while saving. An early release cancels caching. Automatic saving still applies and existing files are never deleted. |

Send requests to the same server process. Recordings stay on the WindBot host. The following process settings accept positive integers.

| Setting | Default | Description |
| --- | ---: | --- |
| `DebugLogCacheMaxMiB` | 128 | Maximum total compressed size of completed cache entries, including temporary files. |
| `DebugLogCacheMaxCount` | 2000 | Maximum number of completed cache entries, including status-only entries. |
| `DebugLogCacheLifetimeSeconds` | 600 | Time a completed entry remains available, in seconds. |
| `DebugLogCacheCleanupIntervalSeconds` | 30 | Interval between background sweeps for expired entries, in seconds. |
| `DebugLogSpillThresholdMiB` | 2 | Compressed size at which a recording starts spilling to a temporary file. Applies even when caching is disabled. Maximum 1,024 MiB. |

The cache evicts the oldest completed entries first when either limit is exceeded. In-progress recordings are excluded from both limits. A recording larger than the size limit cannot be cached. Expired entries are unavailable immediately, even before the next sweep. Automatically saved logs retain only their status. Repeated saves are idempotent while that status is available.

## Known issue

- When a chain contains multiple activations that rely on preselected `AI.SelectCard` choices, a later activation may consume the wrong selection.

## Native build and linking

### Desktop cross compilation

The default `.cargo/config.toml` keeps only the Windows static CRT settings. Native builds use the host toolchain. Cross builds explicitly select one of the following files, so Zig settings do not affect native macOS builds.

| Host | Target | Cargo configuration |
| --- | --- | --- |
| Linux | macOS | [config.linux-to-macos.toml](.cargo/config.linux-to-macos.toml) |
| Linux | Windows | [config.linux-to-windows.toml](.cargo/config.linux-to-windows.toml) |
| macOS | Linux | [config.macos-to-linux.toml](.cargo/config.macos-to-linux.toml) |
| macOS | Windows | [config.macos-to-windows.toml](.cargo/config.macos-to-windows.toml) |
| Windows | Linux | [config.windows-to-linux.toml](.cargo/config.windows-to-linux.toml) |
| Windows | macOS | [config.windows-to-macos.toml](.cargo/config.windows-to-macos.toml) |

Each file covers x64 and ARM64. Linux targets include glibc and musl. Install .NET 10, the desired Rust target, Zig **0.17.1** and LLVM tools (`llvm-ar`, `llvm-nm`, `llvm-objcopy`, and `llvm-lib` for Windows targets). Put Zig and LLVM on PATH. Select one configuration per Cargo invocation. For example, on Linux:

```sh
rustup target add aarch64-apple-darwin
cargo --config .cargo/config.linux-to-macos.toml build --release --target aarch64-apple-darwin
```

On Windows, building a Linux x64 executable:

```sh
rustup target add x86_64-unknown-linux-gnu
cargo --config .cargo/config.windows-to-linux.toml build --release --target x86_64-unknown-linux-gnu
```

On macOS, building a Windows x64 executable:

```sh
rustup target add x86_64-pc-windows-msvc
cargo --config .cargo/config.macos-to-windows.toml build --release --target x86_64-pc-windows-msvc
```

Configuration files validate their host and destination OS. Run Cargo from the application/workspace root. For a third-party Rust application, copy the appropriate configuration into that application's `.cargo/` directory and select it with `--config`. Cargo does not inherit configuration from library dependencies. Add the ordinary dependency:

```toml
[dependencies]
windbot-rs = { git = "https://github.com/jwyxym/windbot", branch = "windbot-rs", default-features = false, features = ["link-native"] }
```

`build.rs` automatically enables [AotAnywhere 1.2.1](https://github.com/StuDevLabs/AotAnywhere) for cross-OS desktop source builds. It compiles the Rust linker for the current host into `target/windbot-cross-tools`, with an `.exe` suffix on Windows. It does not invoke Cargo recursively. C/C++ dependencies use `zig cc`/`zig c++` independently, so they do not wait for WindBot's build script. No Shell dispatch scripts are required.

The target linker must run after WindBot's build script. A project with unrelated target binaries or shared libraries linked earlier may need to prepare the standalone `tools/windbot-cross` tool in advance. The generated tool is cached using its sources and host compiler version. A crashed bootstrap may leave the lock directory named in its error; remove it after confirming that no build is running.

For macOS targets, the linker stages copies of the NativeAOT objects, preserves managed-code boundaries, uses AotAnywhere's Apple fixups and links against its bundled system stubs. The minimum target is macOS 13.0. Additional application frameworks may require a full SDK through `AOTANYWHERE_APPLE_SYSROOT`. Signing and notarization are separate release steps.

For Linux targets, the linker uses Zig's glibc or musl sysroot and retains NativeAOT's module section. NativeAOT's bundled LLVM unwinder symbols are renamed in copies of its native inputs, so Rust and NativeAOT can retain their own unwinders without duplicate definitions. Additional native dependencies must supply target-compatible libraries. The configurations use Zig's default libc versions.

For Windows targets, Rust uses the `*-pc-windows-msvc` targets. The final linker delegates MSVC argument translation and MSVC/MinGW CRT glue to AotAnywhere's Windows link task. A small Microsoft-ABI C++ object supplies the `type_info` metadata used by Rust's MSVC exception descriptors. The runtime checks exercise Rust panic catching after NativeAOT initialization. Rust's internal COFF weak-fallback symbols are renamed in a temporary compiler-builtins archive to avoid collisions with Zig's runtime. Whole-archive inputs are extracted first so NativeAOT initialization objects remain included. Final Windows cross linking requires .NET 10 even when using a prebuilt WindBot library. Programs using further MSVC-specific native dependencies need their own compatible libraries and runtime validation.

`WINDBOT_NATIVE_DIR` and `WINDBOT_NATIVE_ARCHIVE` still select matching prebuilt NativeAOT artifacts. Apple and Windows cross links also require AotAnywhere's tasks and support files. Restore them beforehand with `dotnet restore WindBot.csproj -p:WindBotCross=true -r RID`, using the destination RID, such as `osx-arm64` or `win-x64`. Use the same `NUGET_PACKAGES` directory for restore and linking. `WINDBOT_ZIG` selects Zig for WindBot's linker; the C/C++ compiler settings still require `zig` on PATH.

The existing release workflow cross-compiles macOS from Linux using its explicit configuration. Initial experimental validation compiled all six directions for x64 and ARM64. Runtime checks passed for Linux and Windows destinations, including Rust panic catching and SQLite/FFI/HTTP startup with 8192 synthetic cards. The four macOS-destination runtime jobs were cancelled. Linux checks used glibc; the additional musl configurations have not been runtime-validated. Runtime validation on the destination OS is required for each cross-built artifact. iOS and Android keep their existing Xcode and NDK build paths.

Maintain the AOT-safe registry in `Game/AI/DecksManager.Registry.cs` alongside the deck attributes. See `AGENTS.md` for AI development guidance.

The repository root is a Cargo library package. It includes the C# sources, `.ydk` decks and JSON dialogs; Rust code remains under `rust/windbot`. By default, `build.rs` invokes `dotnet publish -p:NativeLib=Static` for Cargo's `TARGET`, then bundles the native libraries into the Rust library. Building from source requires the .NET 10 SDK and the target's native toolchain; the final application does not require a separate .NET installation. The native CI targets are mapped:

| Rust target | Native artifact RID |
| --- | --- |
| `x86_64-pc-windows-msvc` | `win-x64` |
| `aarch64-pc-windows-msvc` | `win-arm64` |
| `x86_64-unknown-linux-gnu` | `linux-x64` |
| `aarch64-unknown-linux-gnu` | `linux-arm64` |
| `x86_64-unknown-linux-musl` | `linux-musl-x64` |
| `aarch64-unknown-linux-musl` | `linux-musl-arm64` |
| `x86_64-alpine-linux-musl` | `linux-musl-x64` |
| `aarch64-alpine-linux-musl` | `linux-musl-arm64` |
| `x86_64-apple-darwin` | `osx-x64` |
| `aarch64-apple-darwin` | `osx-arm64` |
| `aarch64-apple-ios` | `ios-arm64` |
| `aarch64-apple-ios-sim` | `iossimulator-arm64` |
| `x86_64-apple-ios` | `iossimulator-x64` |
| `armv7-linux-androideabi` | `linux-bionic-arm` |
| `aarch64-linux-android` | `linux-bionic-arm64` |
| `x86_64-linux-android` | `linux-bionic-x64` |

All .NET intermediates and published native files are written under Cargo's `OUT_DIR`; the package source directory is not used for build outputs. C# source, deck and dialog changes trigger a rebuild. `Cargo.toml` explicitly includes these sources and resources in the `.crate` package, without CI ZIPs or build outputs. The source package is prepared for packaging but retains `publish = false`; nothing is published automatically.

Unchanged C# inputs do not trigger another `dotnet publish`. Cargo watches source/resource inputs and compiler environment settings, and the build script does not watch its own generated native files. If the script reruns, a content fingerprint of C# inputs, resources and publish settings reuses complete cached native output when unchanged, including when an input is touched without changing its contents. Rust-only source edits do not require republishing C#. A different target/build-output directory or cleared native outputs requires a fresh native build. Clear the Cargo outputs when deliberately forcing a rebuild after an SDK/toolchain upgrade.

For native builds, to use existing CI artifacts without running .NET, set `WINDBOT_NATIVE_DIR` to an absolute path containing extracted `WindBot.a` (Windows: `WindBot.lib`), `runtime/` and `native-dependencies.txt`, or set `WINDBOT_NATIVE_ARCHIVE` to the absolute path of a matching `windbot-<RID>-static.zip`. The directory override takes precedence over the ZIP override. ZIPs are extracted under `OUT_DIR` using Windows tar or Unix unzip. The script checks native object architectures, the Apple platform and optional `native-rid.txt`, reads `native-dependencies.txt`, and adds the listed system libraries and Apple frameworks. Use artifacts from a trusted build.

Install the matching Rust target and select it using Cargo's `--target`. Native Apple builds and iOS targets require Xcode command line tools; desktop cross builds use the configurations above. The native Apple path selects its SDK and Swift library search path. Native Windows builds require MSVC and `RUSTFLAGS="-C target-feature=+crt-static"` for the whole consuming application. Linux and Android require a linker/sysroot matching the target; configure Cargo's target linker separately (Android: NDK clang). Android source builds locate the NDK through `ANDROID_NDK_HOME` or `ANDROID_NDK_ROOT` and pass its clang, llvm-ar and sysroot to .NET. Rust dependencies that compile C/C++ also need the target-specific `CC`, `CXX` and `AR` variables, as configured in CI. To select the Rust native-object archiver, set `AR_<target_with_underscores>`, `TARGET_AR` or `AR`; otherwise the script uses LLVM ar, MSVC lib.exe or system ar.

Advanced source-build overrides are `WINDBOT_DOTNET` (dotnet executable), `WINDBOT_CPP_COMPILER`, `WINDBOT_CPP_LIB_CREATOR` and `WINDBOT_SYSROOT` (MSBuild native toolchain properties). Rust source and examples are configured by the root `Cargo.toml`; the former `rust/windbot/Cargo.toml` has moved to the root.

Linux and Android executable links must retain NativeAOT's `__modules` section. The build script adds `-Wl,-z,nostart-stop-gc` for this package's binaries and examples. Cargo does not propagate `rustc-link-arg` to downstream applications: when consuming this library from another package on Linux or Android, add `-C link-arg=-Wl,-z,nostart-stop-gc` to that application's target-specific Rust flags (or emit the link argument from its own build script). Whole-archive alone does not prevent section garbage collection.

On Linux, runtime archives use `static:-bundle`: they remain in Cargo's build output and are linked by name in the order listed by `native-dependencies.txt`, after the WindBot archive. This keeps GNU ld from skipping runtime members too early and avoids loading duplicate definitions shared by runtime archives. Cargo supplies the native search directory to consuming packages; a standalone copy of the `.rlib` is not sufficient for redistribution on Linux. The final executable still links these runtime archives statically.

All `.obj` and `.o` dependencies in the manifest (including `bootstrapperdll.obj` and Windows `dllmain.obj`) are checked for the target architecture, archived separately and linked with whole-archive retention so they propagate to consuming Rust crates.

The native CI runs `cargo check --all-targets` and builds the executable for every target; its build script compiles the bundled C# sources, and CI collects the resulting native artifact from Cargo's output directory. The Alpine job uses Alpine's packaged Rust toolchain and its `*-alpine-linux-musl` targets, and also builds and runs the `list` example to check NativeAOT initialization. The `*-unknown-linux-musl` mappings are available for the official Rust toolchain but are not exercised by that job. `cargo check --no-default-features --all-targets` checks Rust source without compiling C# or linking native artifacts; do not disable default features in a real application. Each target still requires runtime validation on its platform.
