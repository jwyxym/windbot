//! Standalone clang-compatible drivers. Config is UTF-8 key=value, with paths
//! relative to the config directory; arguments and Unix response files are bytes.
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::os::unix::ffi::{OsStrExt, OsStringExt};

type Result<T> = std::result::Result<T, String>;
const MARKER: &str = "libwindbot_cross_marker.a";
const SWIFT: &str = "swiftCoreFoundation swiftDarwin swiftDispatch swiftIOKit swiftObjectiveC swiftXPC swift_Builtin_float swift_errno swift_math swift_signal swift_stdio swift_time swiftsys_time swiftunistd";

#[cfg(unix)]
fn bytes(s: &OsStr) -> Vec<u8> { s.as_bytes().to_vec() }
#[cfg(unix)]
fn os(b: Vec<u8>) -> Result<OsString> { Ok(OsString::from_vec(b)) }
#[cfg(not(unix))]
fn bytes(s: &OsStr) -> Vec<u8> { s.to_string_lossy().as_bytes().to_vec() }
#[cfg(not(unix))]
fn os(b: Vec<u8>) -> Result<OsString> { String::from_utf8(b).map(OsString::from).map_err(|e| e.to_string()) }
fn suffix(s: &OsStr, prefix: &[u8]) -> Option<OsString> {
    bytes(s).strip_prefix(prefix).and_then(|b| os(b.to_vec()).ok())
}
fn error_file(path: &Path, e: impl std::fmt::Display) -> String { format!("{}: {}", path.display(), e) }

// LLVM's Unix response syntax: quotes concatenate, backslash escapes the next
// byte (also inside quotes), and empty quoted arguments remain real arguments.
fn tokenize(data: &[u8]) -> Result<Vec<OsString>> {
    let mut args = Vec::new();
    let mut word = Vec::new();
    let mut quote = None;
    let mut started = false;
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        if b == 0 { return Err("NUL byte in response file".into()); }
        if b == b'\\' {
            i += 1;
            if i == data.len() { return Err("trailing backslash in response file".into()); }
            if data[i] == 0 { return Err("NUL byte in response file".into()); }
            word.push(data[i]); started = true;
        } else if quote == Some(b) {
            quote = None;
        } else if quote.is_none() && (b == b'\'' || b == b'"') {
            quote = Some(b); started = true;
        } else if quote.is_none() && b.is_ascii_whitespace() {
            if started { args.push(os(std::mem::take(&mut word))?); started = false; }
        } else { word.push(b); started = true; }
        i += 1;
    }
    if quote.is_some() { return Err("unterminated quote in response file".into()); }
    if started { args.push(os(word)?); }
    Ok(args)
}
pub(crate) fn expand(args: Vec<OsString>, stack: &mut BTreeSet<PathBuf>) -> Result<Vec<OsString>> {
    let mut out = Vec::new();
    for arg in args {
        if let Some(name) = suffix(&arg, b"@") {
            let path = PathBuf::from(name);
            let path = fs::canonicalize(&path).map_err(|e| error_file(&path, e))?;
            if stack.len() >= 64 || !stack.insert(path.clone()) {
                return Err(format!("recursive or excessively nested response file: {}", path.display()));
            }
            let data = fs::read(&path).map_err(|e| error_file(&path, e))?;
            let words = tokenize(&data).map_err(|e| error_file(&path, e))?;
            out.extend(expand(words, stack)?);
            stack.remove(&path);
        } else { out.push(arg); }
    }
    Ok(out)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target { Arm64, X64 }
impl Target {
    fn parse(s: &OsStr) -> Result<Self> {
        let s = s.to_str().ok_or("target is not UTF-8")?;
        let arch = s.split('-').next().unwrap_or(s);
        match arch {
            "arm64" | "aarch64" => Ok(Self::Arm64),
            "x64" | "x86_64" => Ok(Self::X64),
            "osx" if s == "osx-arm64" => Ok(Self::Arm64),
            "osx" if s == "osx-x64" => Ok(Self::X64),
            _ => Err(format!("unsupported macOS cross target: {s}")),
        }
    }
    fn triple(self) -> &'static str { match self { Self::Arm64 => "aarch64-macos.13.0", Self::X64 => "x86_64-macos.13.0" } }
    fn rid(self) -> &'static str { match self { Self::Arm64 => "osx-arm64", Self::X64 => "osx-x64" } }
}
fn filter(args: &[OsString]) -> Result<(Option<Target>, Vec<OsString>)> {
    let mut target = None;
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let mut selection = None;
        if a == "-arch" || a == "-target" || a == "--target" {
            i += 1;
            selection = Some(args.get(i).ok_or("missing architecture/target value")?.clone());
        } else if let Some(t) = suffix(a, b"--target=").or_else(|| suffix(a, b"-target=")) {
            selection = Some(t);
        } else if a == "-isysroot" {
            i += 1;
            let sdk = args.get(i).ok_or("missing -isysroot value")?;
            out.push(a.clone()); out.push(sdk.clone());
        } else if suffix(a, b"-mmacosx-version-min=").is_some()
            || suffix(a, b"-mmacos-version-min=").is_some()
            || a == "-Wl,-ld_classic" || a == "-ld_classic" {
        } else { out.push(a.clone()); }
        if let Some(s) = selection {
            let t = Target::parse(&s)?;
            if target.is_some() && target != Some(t) { return Err("conflicting target architectures in invocation".into()); }
            target = Some(t);
        }
        i += 1;
    }
    if target.is_none() { target = env::var_os("WINDBOT_CROSS_TARGET").map(|s| Target::parse(&s)).transpose()?; }
    Ok((target, out))
}

fn marker_file(path: &OsStr) -> bool { Path::new(path).file_name() == Some(OsStr::new(MARKER)) }
fn marker_config(args: &[OsString]) -> Result<(Option<PathBuf>, Vec<OsString>)> {
    let mut marked = false;
    let mut dirs = Vec::new();
    let mut explicit = Vec::new();
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "-L" {
            i += 1;
            let dir = args.get(i).ok_or("missing -L directory")?;
            dirs.push(PathBuf::from(dir)); out.push(a.clone()); out.push(dir.clone());
        } else if let Some(dir) = suffix(a, b"-L") {
            dirs.push(PathBuf::from(dir)); out.push(a.clone());
        } else if a == "-lwindbot_cross_marker" || a == "-lstatic=windbot_cross_marker" {
            marked = true;
        } else if a == "-l" && args.get(i + 1).map(|a| a == "windbot_cross_marker").unwrap_or(false) {
            marked = true; i += 1;
        } else if let Some(wl) = suffix(a, b"-Wl,") {
            let parts: Vec<_> = bytes(&wl).split(|b| *b == b',').map(|b| os(b.to_vec())).collect::<Result<_>>()?;
            let mut kept = Vec::new();
            let mut p = 0;
            while p < parts.len() {
                if parts[p] == "-force_load" && parts.get(p + 1).map(|s| marker_file(s)).unwrap_or(false) {
                    explicit.push(PathBuf::from(&parts[p + 1])); marked = true; p += 2;
                } else if parts[p] == "-lwindbot_cross_marker" { marked = true; p += 1; }
                else { kept.push(parts[p].clone()); p += 1; }
            }
            if !kept.is_empty() {
                let mut joined = b"-Wl,".to_vec();
                for (n, part) in kept.iter().enumerate() { if n != 0 { joined.push(b','); } joined.extend(bytes(part)); }
                out.push(os(joined)?);
            }
        } else if marker_file(a) { marked = true; explicit.push(PathBuf::from(a)); }
        else { out.push(a.clone()); }
        i += 1;
    }
    if !marked { return Ok((None, out)); }
    let mut configs = BTreeSet::new();
    for dir in dirs.into_iter().chain(explicit.iter().filter_map(|p| p.parent().map(Path::to_path_buf))) {
        let config = dir.join("windbot-cross.conf");
        if config.is_file() {
            configs.insert(fs::canonicalize(&config).map_err(|e| error_file(&config, e))?);
        }
    }
    if configs.len() != 1 { return Err(format!("NativeAOT marker requires exactly one distinct windbot-cross.conf in linker search directories; found {}: {:?}", configs.len(), configs)); }
    Ok((configs.into_iter().next(), out))
}
struct Config { values: BTreeMap<String, String>, base: PathBuf }
impl Config {
    fn read(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).map_err(|e| error_file(path, e))?;
        let mut values = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') { continue; }
            let (key, value) = line.split_once('=').ok_or_else(|| format!("{}:{}: expected key=value", path.display(), i + 1))?;
            if value.is_empty() || values.insert(key.to_owned(), value.to_owned()).is_some() { return Err(format!("empty or duplicate config key: {key}")); }
        }
        let c = Self { values, base: path.parent().unwrap().to_path_buf() };
        for k in ["native", "zig", "tasks", "dotnet", "bridge", "sysroot", "rid"] { c.get(k)?; }
        Ok(c)
    }
    fn get(&self, key: &str) -> Result<&str> { self.values.get(key).map(String::as_str).ok_or_else(|| format!("missing config key: {key}")) }
    fn path(&self, key: &str) -> Result<PathBuf> {
        let p = PathBuf::from(self.get(key)?);
        // Bare executable names deliberately resolve through PATH.
        if p.is_absolute() || ((key == "dotnet" || key == "zig") && p.components().count() == 1) { Ok(p) } else { Ok(self.base.join(p)) }
    }
}
pub(crate) fn zig() -> Result<PathBuf> {
    if let Some(p) = env::var_os("WINDBOT_ZIG") { return Ok(p.into()); }
    if let Some(paths) = env::var_os("PATH") {
        for directory in env::split_paths(&paths) {
            let candidate: PathBuf = directory.join(if env::consts::OS == "windows" { "zig.exe" } else { "zig" });
            if candidate.is_file() { return Ok(candidate); }
        }
    }
    let packages: PathBuf = if let Some(p) = env::var_os("NUGET_PACKAGES") { PathBuf::from(p) }
        else { PathBuf::from(env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).ok_or("set WINDBOT_ZIG, NUGET_PACKAGES, HOME or USERPROFILE")?).join(".nuget/packages") };
    let arch = match env::consts::ARCH { "aarch64" => "arm64", "x86_64" => "x64", a => return Err(format!("unsupported Zig host architecture: {a}; set WINDBOT_ZIG")) };
    let host: &str = match env::consts::OS { "linux" => "linux", "macos" => "osx", "windows" => "win", a => return Err(format!("unsupported Zig host OS: {a}; set WINDBOT_ZIG")) };
    let executable: &str = if env::consts::OS == "windows" { "zig.exe" } else { "zig" };
    let p: PathBuf = packages.join(format!("vezel.zig.toolsets.{host}-{arch}/0.17.1.1/tools/{executable}"));
    if !p.is_file() { return Err(format!("Zig not found at {}; set WINDBOT_ZIG or restore the pinned NuGet toolset first", p.display())); }
    Ok(p)
}
fn execute(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().map_err(|e| format!("cannot execute {:?}: {e}", cmd.get_program()))?;
    if status.success() { Ok(()) } else { Err(format!("{:?} failed with {status}", cmd.get_program())) }
}
fn joined(prefix: &str, value: &OsStr) -> OsString { let mut s = OsString::from(prefix); s.push(value); s }
fn add_sdk(cmd: &mut Command, sdk: &Path) {
    cmd.arg(joined("-F", sdk.join("System/Library/Frameworks").as_os_str()));
    cmd.arg(joined("-L", sdk.join("usr/lib").as_os_str()));
    cmd.arg(joined("-L", sdk.join("usr/lib/swift").as_os_str()));
    if sdk.join("usr/include").is_dir() { cmd.arg("-isysroot").arg(sdk); }
}
fn output(args: &[OsString]) -> Result<OsString> {
    let mut found = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-o" { i += 1; found = Some(args.get(i).ok_or("missing -o output")?.clone()); }
        else if let Some(s) = suffix(&args[i], b"-o") { if !s.is_empty() { found = Some(s); } }
        i += 1;
    }
    found.ok_or_else(|| "NativeAOT link requires -o output".into())
}
fn run(cc: bool) -> Result<()> {
    let args = expand(env::args_os().skip(1).collect(), &mut BTreeSet::new())?;
    let (target, args) = filter(&args)?;
    let (config, args) = if cc { (None, args) } else { marker_config(&args)? };
    let config = config.as_deref().map(Config::read).transpose()?;
    // cc-rs asks the compiler family with targetless preprocessor probes.
    if !cc && target.is_none() && !args.iter().any(|a| a == "--version" || a == "-v" || a == "-dumpmachine" || a == "-dumpversion" || a == "--print-target-triple") {
        return Err("missing target: pass -arch arm64/x86_64, --target=..., or set WINDBOT_CROSS_TARGET".into());
    }
    if let Some(c) = &config {
        let t = target.ok_or("NativeAOT marker link requires a target")?;
        if c.get("rid")? != t.rid() { return Err(format!("config RID {} does not match target {}", c.get("rid")?, t.rid())); }
    }
    let executable = if let Some(p) = env::var_os("WINDBOT_ZIG") { PathBuf::from(p) }
        else if let Some(c) = &config { c.path("zig")? } else { zig()? };
    let version = Command::new(&executable).arg("version").output()
        .map_err(|e| format!("cannot execute {}: {e}", executable.display()))?;
    if !version.status.success() || String::from_utf8_lossy(&version.stdout).trim() != "0.17.1" {
        return Err(format!("requires Zig 0.17.1, got {} (from {})", String::from_utf8_lossy(&version.stdout).trim(), executable.display()));
    }
    let mut cmd = Command::new(executable);
    cmd.arg("cc");
    if let Some(t) = target { cmd.arg(format!("--target={}", t.triple())); }
    cmd.arg("-fno-sanitize=undefined");
    if let Some(c) = &config { add_sdk(&mut cmd, &c.path("sysroot")?); }
    else if let Some(sdk) = env::var_os("AOTANYWHERE_APPLE_SYSROOT") { add_sdk(&mut cmd, Path::new(&sdk)); }
    cmd.args(&args);
    if let Some(c) = &config {
        let native = c.path("native")?;
        cmd.arg(joined("-L", native.as_os_str()));
        for name in ["WindBot.aotanywhere-managedcode-start.o", "WindBot.o", "WindBot.o.aotanywhere-managedcode-end.o", "windbot-gs-pad.o"] {
            let p = native.join(name);
            if !p.is_file() { return Err(format!("missing prepared NativeAOT object: {}", p.display())); }
            cmd.arg(p);
        }
        let manifest = native.join("native-dependencies.txt");
        let text = fs::read_to_string(&manifest).map_err(|e| error_file(&manifest, e))?;
        let mut swift = false;
        for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if line.starts_with("runtime/") {
                let relative = Path::new(line);
                if relative.components().any(|c| !matches!(c, Component::Normal(_))) { return Err(format!("invalid native dependency path: {line}")); }
                let p = native.join(relative);
                let canonical = fs::canonicalize(&p).map_err(|e| error_file(&p, e))?;
                let root = fs::canonicalize(&native).map_err(|e| error_file(&native, e))?;
                if !canonical.starts_with(root) { return Err(format!("native dependency escapes prepared directory: {line}")); }
                // Preserve the manifest basename: AotAnywhere's Zig linker recognizes it.
                cmd.arg(p);
            } else if let Some(framework) = line.strip_prefix("-framework ") {
                if framework.is_empty() { return Err("empty framework in native dependencies".into()); }
                cmd.arg("-framework").arg(framework);
            } else if line.starts_with("-l") && line.len() > 2 { cmd.arg(line); swift |= line == "-lswiftCore"; }
            else { return Err(format!("unsupported native dependency: {line}")); }
        }
        if swift { cmd.arg("-Wl,-dead_strip_dylibs"); for lib in SWIFT.split_whitespace() { cmd.arg(format!("-l{lib}")); } }
        let binary = output(&args)?;
        execute(&mut cmd)?;
        execute(Command::new(c.path("dotnet")?).arg("msbuild").arg(c.path("bridge")?).arg("-nologo")
            .arg("-t:PatchExecutable").arg(joined("-p:TasksAssembly=", c.path("tasks")?.as_os_str()))
            .arg(joined("-p:BinaryFile=", &binary)))
    } else { execute(&mut cmd) }
}
pub fn main(cc: bool) {
    if let Err(e) = run(cc) { eprintln!("windbot-cross: {e}"); std::process::exit(1); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn response_quoting() {
        assert_eq!(tokenize(br#"one 'two three' four\ five "a\"b" '' pre"mid"post"#).unwrap(),
            ["one", "two three", "four five", "a\"b", "", "premidpost"].map(OsString::from));
        assert!(tokenize(b"'unfinished").is_err());
        assert!(tokenize(b"trailing\\").is_err());
        assert!(tokenize(b"a\0b").is_err());
    }
    #[test] fn targets_and_filtering() {
        let args = ["-arch", "arm64", "--target=arm64-apple-macosx", "-mmacosx-version-min=11.0", "a file.o"].map(OsString::from);
        let (t, filtered) = filter(&args).unwrap();
        assert_eq!(t, Some(Target::Arm64)); assert_eq!(filtered, [OsString::from("a file.o")]);
        assert!(filter(&["-arch", "arm64", "--target=x86_64-apple-darwin"].map(OsString::from)).is_err());
        assert!(filter(&[OsString::from("-arch")]).is_err());
    }
    #[test] fn unrelated_link_is_not_native() {
        let args = ["a.o", "-L", "some dir", "-lc", "-Wl,-dead_strip"].map(OsString::from);
        let (config, filtered) = marker_config(&args).unwrap();
        assert!(config.is_none()); assert_eq!(filtered, args);
    }
    #[test] fn marker_requires_config() {
        assert!(marker_config(&[OsString::from("-lwindbot_cross_marker")]).unwrap_err().contains("found 0"));
        assert!(marker_config(&[OsString::from("-Wl,-force_load,/missing/libwindbot_cross_marker.a")]).is_err());
    }
    struct Temp(PathBuf);
    impl std::ops::Deref for Temp {
        type Target = Path;
        fn deref(&self) -> &Path { &self.0 }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            // This exact absolute directory was created by temp(), never user input.
            assert!(self.0.is_absolute());
            assert!(self.0.file_name().unwrap().to_string_lossy().starts_with("windbot-cross-test-"));
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn temp() -> Temp {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = env::temp_dir().join(format!("windbot-cross-test-{}-{}", std::process::id(), ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        fs::create_dir_all(&p).unwrap(); Temp(p)
    }
    #[test] fn marker_config_spaces_dedup_and_ambiguity() {
        let root = temp();
        let first = root.join("first dir"); let second = root.join("second dir");
        fs::create_dir_all(&first).unwrap(); fs::create_dir_all(&second).unwrap();
        fs::write(first.join("windbot-cross.conf"), "rid=osx-arm64\n").unwrap();
        let mut args = vec![OsString::from("-lwindbot_cross_marker"), OsString::from("-L"), first.as_os_str().to_owned(), joined("-L", first.as_os_str())];
        let (config, filtered) = marker_config(&args).unwrap();
        assert_eq!(config.unwrap(), fs::canonicalize(first.join("windbot-cross.conf")).unwrap());
        assert_eq!(filtered, args[1..]);
        let force = joined("-Wl,-force_load,", first.join(MARKER).as_os_str());
        assert!(marker_config(&[force]).unwrap().1.is_empty());
        fs::write(second.join("windbot-cross.conf"), "rid=osx-x64\n").unwrap();
        args.push(joined("-L", second.as_os_str()));
        assert!(marker_config(&args).unwrap_err().contains("found 2"));
    }
    #[test] fn recursive_response_files() {
        let root = temp(); let a = root.join("a.rsp"); let b = root.join("b.rsp");
        fs::write(&b, "'file with spaces.o' -o 'output file'").unwrap();
        fs::write(&a, format!("@{}", b.display())).unwrap();
        let expanded = expand(vec![joined("@", a.as_os_str())], &mut BTreeSet::new()).unwrap();
        assert_eq!(expanded, ["file with spaces.o", "-o", "output file"].map(OsString::from));
        fs::write(&b, format!("@{}", a.display())).unwrap();
        assert!(expand(vec![joined("@", a.as_os_str())], &mut BTreeSet::new()).unwrap_err().contains("recursive"));
    }
    #[test] fn output_with_spaces() {
        assert_eq!(output(&["-o", "a b"].map(OsString::from)).unwrap(), "a b");
    }
    #[cfg(unix)]
    #[test] fn non_unicode_args_survive() {
        let value = OsString::from_vec(vec![b'a', 255, b'b']);
        assert_eq!(filter(&[OsString::from("-arch"), OsString::from("arm64"), value.clone()]).unwrap().1, [value.clone()]);
        assert_eq!(tokenize(&[b'\'', b'a', 255, b'b', b'\'']).unwrap(), [value]);
    }
}
