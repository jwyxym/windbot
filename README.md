# WindBot

WindBot is a C# duel bot for [YGOPro](https://github.com/Fluorohydride/ygopro). It is compatible with [YGOSharp](https://github.com/IceYGO/ygosharp) and [SRVPro](https://github.com/mycard/srvpro) servers.

## Usage

1. Install the .NET 10 SDK (or a newer SDK) and run `dotnet build WindBot.sln -c Release`.
2. Read the CDB outside WindBot using `ygopro_cdb_reader`, then save `serde_json::to_vec(&cards)` as `cards.json`. WindBot contains no SQLite implementation or native SQLite dependency.
3. Start a YGOPro host.
4. Run WindBot with options in `Key=Value` format, for example:
   ```text
   dotnet bin/Release/net10.0/WindBot.dll Name=WindBot Deck=Blue-Eyes Host=127.0.0.1 Port=7911 CardDataPath=cards.json
   ```
5. The bot will connect to the host and start dueling.
6. Refer to `BotWrapper/bot.conf` or the `[Deck]` declarations of each file in `Game/AI/Decks` for available decks.

Contributor guidance for creating and modifying deck AIs is available in `AGENTS.md`.

## Command-line options

- `Name`: Optional nickname override. If omitted, uses the selected bot's Chinese name from `Game/AI/DecksManager.Registry.cs`.
- `Deck`: The built-in deck AI to use. Leave this empty to select a random deck with the `Normal` level. Deck names are defined by the executors in `Game/AI/Decks`.
- `DeckFile`: Optional external `.ydk` override. If omitted, the selected AI uses its embedded deck, regardless of files in the working directory. `Lucky` and `Test` are custom-deck test AIs: their `AI_Test.ydk` is absent from the repository, so they require `DeckFile`.
- `Dialog`: Optional external JSON file or embedded dialog name. If omitted, uses the selected bot's embedded dialog configured in `Game/AI/DecksManager.Registry.cs`.
- `Host`: The host name or IP address of the YGOPro server.
- `Port`: The server port.
- `HostInfo`: The room password.
- `Version`: The YGOPro protocol version.
- `Hand`: For testing your deck, forces the bot's rock-paper-scissors choice: `1` for Scissors, `2` for Rock, or `3` for Paper. The default behavior is random for most deck AIs.
- `Chat`: Set to `False` to disable bot chat. The default is `True`.
- `Debug`: Set to `True` to print detailed card-movement logs. The default is `False`.
- `Config`: Overrides the default WindBot.user.conf file. Command-line options take precedence over this file, followed by application settings and built-in defaults.
- `CardDataPath`: Path to the UTF-8 JSON array serialized from `Vec<ygopro_cdb_reader::Card>`. Default: `cards.json`. The native library accepts the same data directly from memory.
- `ServerMode` and `ServerPort`: Enable the HTTP server mode and set its port. The default port is `2399`.

## Server mode

Server mode exposes an HTTP endpoint that starts a bot for each valid request. Example:

The Rust `winbot` executable reads the CDB before starting the server:

```sh
./winbot ServerMode=True ServerPort=2399 CardDataPath=cards.cdb
```

`ServerPort` defaults to `2399`. Each accepted request starts a separate bot thread. The Rust library also exposes the blocking `serve(port)` function; call `load_cards` first.

```text
http://127.0.0.1:2399/?name=%E2%91%A8&deck=Blue-Eyes&host=127.0.0.1&port=7911&dialog=cirno.zh-CN
```

Query parameter names are lowercase. Supported parameters are `name`, `deck`, `host`, `port`, `dialog`, `version`, `password`, `hand`, `debug`, and `chat`. The `host` and `port` parameters are required. If `name` is omitted, uses the selected bot's Chinese name. `deckfile` is not supported.

The HTTP listener defaults to 127.0.0.1. Set ServerAddress in the application configuration to change it. GET /runbot accepts the same parameters as /. GET /bots and /bots.json return bots.json from the application directory or the built-in Normal deck list. On Windows, run with sufficient privileges or reserve the URL for the selected port (using `2399` here):

```text
netsh http add urlacl url=http://127.0.0.1:2399/ user=Everyone
```

## Known issue

- When a chain contains multiple activations that rely on preselected `AI.SelectCard` choices, a later activation may consume the wrong selection.

## Native static library

Publish on a host with the matching native toolchain:

```sh
dotnet publish WindBot.csproj -c Release -r linux-x64 -p:NativeLib=Static -o artifacts/native/linux-x64
```

| Platform | RIDs | Toolchain / output |
| --- | --- | --- |
| Windows | `win-x64`, `win-arm64` | Windows + Visual Studio C++ tools / `WindBot.lib` |
| macOS | `osx-x64`, `osx-arm64` | macOS + Xcode command line tools / `WindBot.a` |
| Linux | `linux-x64`, `linux-arm64` | matching Linux host + clang + zlib headers / `WindBot.a` |
| Alpine Linux | `linux-musl-x64`, `linux-musl-arm64` | matching Alpine host + .NET SDK + clang + zlib headers / `WindBot.a` |
| Android | `linux-bionic-arm` (`armeabi-v7a`), `linux-bionic-arm64` (`arm64-v8a`), `linux-bionic-x64` (`x86_64`) | Linux + Android NDK clang, llvm-ar and sysroot / `WindBot.a` |
| iOS | `ios-arm64`, `iossimulator-arm64`, `iossimulator-x64` | macOS + Xcode / `WindBot.a` |

Android and iOS use experimental NativeAOT support, not Mono. Windows archives use the native `.lib` format; renaming one to `.a` does not make it a Unix archive. Separate artifacts are built for each RID by `.github/workflows/native-static.yml`. Device and simulator archives must remain separate.

Both projects target `net10.0`; CI installs the .NET 10 SDK on GitHub runners. Android publishing explicitly selects NDK clang, llvm-ar and sysroot; .NET selects the architecture and Android target triple from the RID. Android 32-bit `x86` is not included because .NET 10 does not provide the corresponding NativeAOT runtime pack. The .NET 10 configuration has not been compiled locally; build and final-link validation remain pending.

NativeAOT static publishing produces the WindBot object archive, not a complete merged runtime. Distribute the adjacent `runtime/` directory and `native-dependencies.txt` with it. Link the listed runtime objects/libraries and the platform SDK libraries into the host, retain the NativeAOT module initialization sections, and use a compatible C/C++ toolchain. The Windows .NET 8 archive was verified with MSVC `/MT`; mixing `/MD` introduces a CRT conflict. Only one NativeAOT runtime can be linked into a loadable module. See the [official static library sample](https://github.com/dotnet/samples/tree/main/core/nativeaot/NativeLibrary) for linker details. Static libraries are not an officially supported .NET deployment contract; validate the final linked app on each target.

The C ABI is declared in `native/windbot.h`:

1. Read and merge CDBs in the host using `ygopro_cdb_reader`. Serialize the resulting `Vec<Card>` using `serde_json::to_vec(&cards)`.
2. Call `windbot_load_cards(bytes.as_ptr(), bytes.len())`. WindBot copies the data before returning. It accepts the reader's exact JSON field names, including `card_type`, `link_marker`, `hint: [String; 16]` and `setcode: [u16; 16]`. `level`, `lscale`, `rscale` and `link_marker` are already decoded by the reader and are not decoded again. All sixteen set codes are retained. Duplicate card codes use the last record; an invalid batch leaves the previous database intact.
3. Call `windbot_run` with UTF-8 JSON options, for example `{"Deck":"Blue-Eyes","Host":"127.0.0.1","Port":7911}`. Option names match `WindBotInfo` and are case-sensitive; omitted options retain their constructor defaults. The call blocks until the bot disconnects. Use a host worker thread per bot. The host controls process lifetime; this ABI does not provide cancellation of a running bot.
4. Nonzero status means failure. Call `windbot_last_error` on the same thread and release its returned string using `windbot_free`.
5. `windbot_list` returns allocated UTF-8 JSON rows `[Chinese bot name, AI name, embedded deck name, embedded dialog name, level]`; release the result with `windbot_free`. Chinese names follow the `ygopro3` bot list; pass `AI name` as the `Deck` option. For example, `Blue-Eyes` has the default nickname `复制植物-青眼`.

Card data can be replaced between native runs, but `windbot_load_cards` rejects replacement while any native bot is running. Managed hosts can instead call `NamedCardsManager.Init(IEnumerable<CardRecord>)` before creating bots; they must likewise avoid replacing data during duels. JSON loading uses source-generated serializers for AOT compatibility. The ABI takes serialized data, not pointers to Rust `String` or `Vec` values.

Decks and dialogs are embedded directly by MSBuild. Maintain the AOT-safe factory registry in `Game/AI/DecksManager.Registry.cs` by hand: each entry defines the AI identifier, Chinese bot name, embedded deck, executor factory, level and embedded dialog. List output follows registration order: the 70 shared entries match the `ygopro3` bot list, followed by master-only `Test`, `OldSchool` and `Voiceless`. No generation script or Node.js is required. When adding an AI or changing its metadata, update the registry and its `[Deck]` declaration together. Preserve each AI's original level and the `Normal` random pool.

## TODO list

- Add and update deck AIs.
- Add linked-zone and non-linked-zone preferences to `AI.SelectPlace`.
- Add an `AI.SelectTribute` preselection interface.
- Keep the known-card enums up to date.
- Add more executors for commonly used cards.

## Rust library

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

To use existing CI artifacts without running .NET, set `WINDBOT_NATIVE_DIR` to an absolute path containing extracted `WindBot.a` (Windows: `WindBot.lib`), `runtime/` and `native-dependencies.txt`, or set `WINDBOT_NATIVE_ARCHIVE` to the absolute path of a matching `windbot-<RID>-static.zip`. The directory override takes precedence over the ZIP override. ZIPs are extracted under `OUT_DIR` using Windows tar or Unix unzip. The script checks native object architectures, the Apple platform and optional `native-rid.txt`, reads `native-dependencies.txt`, and adds the listed system libraries and Apple frameworks. Use artifacts from a trusted build.

Use this dependency from another Rust project:

```toml
[dependencies]
windbot = { path = "path/to/windbot" }
```

The API provides `list_bots_json()`, `load_cards_json(&cards)` (accepting `&Vec<Card>` from `ygopro_cdb_reader`, also re-exported as `windbot::Card`) and blocking `run(Some(options_json))`. The Rust wrapper serializes cards to JSON before calling the native library. `run(None)` passes `{}` to use the default bot options. Call `load_cards_json` before starting bots and run each bot on a worker thread. Returned native strings are copied and freed automatically.

Install the matching Rust target and select it using Cargo's `--target`. Apple targets require a macOS host with Xcode command line tools; the script selects the macOS/device/simulator SDK and its Swift library search path. Windows requires MSVC and `RUSTFLAGS="-C target-feature=+crt-static"` for the whole consuming application. Linux and Android require a linker/sysroot matching the target; configure Cargo's target linker separately (Android: NDK clang). Android source builds locate the NDK through `ANDROID_NDK_HOME` or `ANDROID_NDK_ROOT` and pass its clang, llvm-ar and sysroot to .NET. Rust dependencies that compile C/C++ also need the target-specific `CC`, `CXX` and `AR` variables, as configured in CI. To select the Rust native-object archiver, set `AR_<target_with_underscores>`, `TARGET_AR` or `AR`; otherwise the script uses LLVM ar, MSVC lib.exe or system ar.

Advanced source-build overrides are `WINDBOT_DOTNET` (dotnet executable), `WINDBOT_CPP_COMPILER`, `WINDBOT_CPP_LIB_CREATOR` and `WINDBOT_SYSROOT` (MSBuild native toolchain properties). Rust source and examples are configured by the root `Cargo.toml`; the former `rust/windbot/Cargo.toml` has moved to the root.

Linux and Android executable links must retain NativeAOT's `__modules` section. The build script adds `-Wl,-z,nostart-stop-gc` for this package's binaries and examples. Cargo does not propagate `rustc-link-arg` to downstream applications: when consuming this library from another package on Linux or Android, add `-C link-arg=-Wl,-z,nostart-stop-gc` to that application's target-specific Rust flags (or emit the link argument from its own build script). Whole-archive alone does not prevent section garbage collection.

On Linux, runtime archives use `static:-bundle`: they remain in Cargo's build output and are linked by name in the order listed by `native-dependencies.txt`, after the WindBot archive. This keeps GNU ld from skipping runtime members too early and avoids loading duplicate definitions shared by runtime archives. Cargo supplies the native search directory to consuming packages; a standalone copy of the `.rlib` is not sufficient for redistribution on Linux. The final executable still links these runtime archives statically.

All `.obj` and `.o` dependencies in the manifest (including `bootstrapperdll.obj` and Windows `dllmain.obj`) are checked for the target architecture, archived separately and linked with whole-archive retention so they propagate to consuming Rust crates.

The native CI runs `cargo check --all-targets` and builds the executable for every target; its build script compiles the bundled C# sources, and CI collects the resulting native artifact from Cargo's output directory. The Alpine job uses Alpine's packaged Rust toolchain and its `*-alpine-linux-musl` targets, and also builds and runs the `list` example to check NativeAOT initialization. The `*-unknown-linux-musl` mappings are available for the official Rust toolchain but are not exercised by that job. `cargo check --no-default-features --all-targets` checks Rust source without compiling C# or linking native artifacts; do not disable default features in a real application. Each target still requires runtime validation on its platform.

## Related projects

### BotWrapper

`BotWrapper` is a lightweight launcher for YGOPro's built-in bot mode. It converts the arguments supplied by YGOPro into WindBot options, supports random bot selection, and starts `WindBot.exe`.

`BotWrapper/bot.conf` is in the format that YGOPro expects for its bot mode.

### Template generator

The [WindBot template generator](https://mercury233.me/windbot/gen.html) creates a deck AI template from a YGOPro `.ydk` file.

### WindBot Arena

[WindBot Arena](https://github.com/mercury233/windbot-arena) is a self-hosted automated duel experimentation console for running regression tests, deck challenges, smoke tests, and win-rate rankings with WindBot.
