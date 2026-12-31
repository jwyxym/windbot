//! Linux/Windows -> macOS NativeAOT staging for the Cargo build script.
//! All Zig-specific changes are made to copies, never the publish artifact.
use std::{
    env,
    error::Error,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Prepare the linker's private inputs after the parent validates the target,
/// artifact RID and Mach-O bootstrapper architecture/platform.
pub fn prepare(package: &Path, output: &Path, native: &Path, rid: &str, host: &str) -> Result<()> {
    if !(host.contains("-linux-") || host.contains("-windows-")) || !matches!(rid, "osx-x64" | "osx-arm64") {
        return Err("macOS cross staging requires Linux/Windows and osx-x64 or osx-arm64".into());
    }
    let host_arch: &str = if host.starts_with("aarch64-") {
        "arm64"
    } else if host.starts_with("x86_64-") {
        "x64"
    } else {
        return Err(format!("Unsupported macOS cross toolchain host: {host}").into());
    };
    for key in ["NUGET_PACKAGES", "HOME", "USERPROFILE", "WINDBOT_ZIG", "WINDBOT_DOTNET", "PATH", "AOTANYWHERE_APPLE_SYSROOT"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let packages = match env::var_os("NUGET_PACKAGES") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"))
            .ok_or("Set NUGET_PACKAGES, HOME or USERPROFILE to locate the restored macOS cross toolchain")?).join(".nuget/packages"),
    };
    let host_os: &str = if host.contains("-windows-") { "win" } else { "linux" };
    let zig_name: &str = if host.contains("-windows-") { "zig.exe" } else { "zig" };
    let aot = packages.join("studev.aotanywhere/1.2.1/build");
    let tasks = required_file(&aot.join("tasks/AotAnywhere.Tasks.dll"))?;
    let zig = match env::var_os("WINDBOT_ZIG") {
        Some(path) => executable(&path, None)?,
        None => executable(OsStr::new("zig"),
            Some(&packages.join(format!("vezel.zig.toolsets.{host_os}-{host_arch}/0.17.1.1/tools/{zig_name}"))))?,
    };
    let dotnet = executable(env::var_os("WINDBOT_DOTNET").as_deref().unwrap_or_else(|| OsStr::new("dotnet")), None)?;
    let ar = executable(OsStr::new("llvm-ar"), None)?;
    let version = run(Command::new(&zig).arg("version"))?;
    if String::from_utf8(version.stdout)?.trim() != "0.17.1" {
        return Err("macOS cross linking requires Zig 0.17.1 (NuGet toolset 0.17.1.1); check WINDBOT_ZIG".into());
    }
    let sysroot = env::var_os("AOTANYWHERE_APPLE_SYSROOT").map(PathBuf::from).unwrap_or_else(|| aot.join("apple-sysroot"));
    let sysroot = sysroot.canonicalize().map_err(|e| format!("Missing Apple sysroot {}: {e}. Restore studev.aotanywhere 1.2.1 first; prebuilt artifacts do not include the toolchain.", sysroot.display()))?;
    if !sysroot.is_dir() {
        return Err(format!("Apple sysroot is not a directory: {}", sysroot.display()).into());
    }
    let output = output.canonicalize()?;
    let native = native.canonicalize()?;
    let stage_path = output.join("macos-cross");
    fs::create_dir_all(&stage_path)?;
    let stage = stage_path.canonicalize()?;
    if stage == native || stage.starts_with(&native) || native.starts_with(&stage) {
        return Err("macOS staging and native input directories must not overlap".into());
    }
    // OUT_DIR source publishes/archive extractions are generated inputs, not
    // Cargo watches: watching them would create an incremental rebuild loop.
    let watch_native = !native.starts_with(&output);
    copy_inputs(&native, &stage, watch_native)?;
    let rid_file = stage.join("native-rid.txt");
    if rid_file.exists() && fs::read_to_string(&rid_file)?.trim() != rid {
        return Err(format!("The artifact's native-rid.txt does not match {rid}").into());
    }
    fs::write(&rid_file, format!("{rid}\n"))?;
    let bridge_source = required_file(&package.join("rust/windbot/macos-cross.proj"))?;
    let iconv_source = required_file(&package.join("rust/windbot/libiconv.tbd"))?;
    let bridge = stage.join("macos-cross.proj");
    fs::copy(&bridge_source, &bridge)?;
    fs::copy(&iconv_source, stage.join("libiconv.tbd"))?;
    let archive = stage.join("WindBot.a");
    let members = run(Command::new(&ar).arg("t").arg(&archive))?;
    let members = String::from_utf8(members.stdout)?;
    if members.lines().collect::<Vec<_>>() != ["WindBot.o"] {
        return Err(format!("Expected a NativeAOT archive containing only WindBot.o, got {members:?}").into());
    }
    // Extract from the copy. llvm-ar never updates either archive here.
    run(Command::new(&ar).arg("x").arg(&archive).arg("WindBot.o").current_dir(&stage))?;
    let object = stage.join("WindBot.o");
    run(Command::new(&dotnet).arg("msbuild").arg(&bridge).args(["-nologo", "-t:PrepareObject"])
        .arg(property("TasksAssembly", &tasks)?).arg(property("ObjectFile", &object)?))?;
    let mut bytes = fs::read(&object)?;
    preserve_unbox_section(&mut bytes)?;
    fs::write(&object, bytes)?;
    let start = stage.join("windbot-managedcode-start.s");
    fs::write(&start, ".section __TEXT,__managedcode,regular,pure_instructions\n.globl \"section$start$__TEXT$__managedcode\"\n\"section$start$__TEXT$__managedcode\":\n")?;
    let end = required_file(&aot.join("aotanywhere-managedcode-end.s"))?;
    let pad = required_file(&aot.join("aotanywhere-gs-pad.c"))?;
    let triple = if rid == "osx-x64" { "x86_64-macos.13.0" } else { "aarch64-macos.13.0" };
    for (source, name) in [
        (&start, "WindBot.aotanywhere-managedcode-start.o"),
        (&end, "WindBot.o.aotanywhere-managedcode-end.o"),
        (&pad, "windbot-gs-pad.o"),
    ] {
        run(Command::new(&zig).arg("cc").arg(format!("--target={triple}"))
            .args(["-fno-sanitize=undefined", "-c"]).arg(source).arg("-o").arg(stage.join(name)))?;
    }
    let mut config = String::new();
    for (key, value) in [("native", &stage), ("zig", &zig), ("tasks", &tasks), ("dotnet", &dotnet), ("bridge", &bridge), ("sysroot", &sysroot)] {
        config.push_str(key);
        config.push('=');
        config.push_str(config_path(value)?);
        config.push('\n');
    }
    config.push_str(&format!("rid={rid}\n"));
    fs::write(stage.join("windbot-cross.conf"), config)?;
    let marker = stage.join("libwindbot_cross_marker.a");
    // An existing valid marker stays empty; reject stale or foreign contents.
    if marker.exists() && fs::read(&marker)? != b"!<arch>\n" {
        return Err(format!("Expected an empty cross marker archive: {}", marker.display()).into());
    }
    run(Command::new(&ar).arg("crs").arg(&marker))?;
    for input in [&tasks, &zig, &dotnet, &ar, &bridge_source, &iconv_source, &end, &pad, &sysroot] {
        watch(input)?;
    }
    println!("cargo:rustc-link-search=native={}", config_path(&stage)?);
    println!("cargo:rustc-link-lib=static:-bundle=windbot_cross_marker");
    println!("cargo:macos_cross_native={}", config_path(&stage)?);
    println!("cargo:macos_cross_marker={}", config_path(&marker)?);
    Ok(())
}

fn config_path(path: &Path) -> Result<&str> {
    let text = path.to_str().ok_or("macOS cross paths must be valid UTF-8")?;
    if text.contains(['\n', '\r', '\0']) {
        return Err("macOS cross paths must not contain newline or NUL characters".into());
    }
    Ok(text)
}

fn watch(path: &Path) -> Result<()> {
    println!("cargo:rerun-if-changed={}", config_path(path)?);
    Ok(())
}

fn required_file(path: &Path) -> Result<PathBuf> {
    if !path.is_file() {
        return Err(format!("Missing macOS cross input {}. Restore StuDev.AotAnywhere 1.2.1 and the host Zig 0.17.1.1 package, or set the executable overrides. Prebuilt libraries do not include these tools.", path.display()).into());
    }
    Ok(path.canonicalize()?)
}

fn executable(name: &OsStr, fallback: Option<&Path>) -> Result<PathBuf> {
    if name.is_empty() {
        return required_file(fallback.ok_or("Missing executable path")?);
    }
    let path = Path::new(name);
    if path.components().count() > 1 || path.is_absolute() {
        return required_file(path);
    }
    if let Some(paths) = env::var_os("PATH") {
        for directory in env::split_paths(&paths) {
            let candidate = directory.join(path);
            if candidate.is_file() {
                return Ok(candidate.canonicalize()?);
            }
            if cfg!(windows) {
                let candidate: PathBuf = candidate.with_extension("exe");
                if candidate.is_file() { return Ok(candidate.canonicalize()?); }
            }
        }
    }
    if let Some(path) = fallback {
        return required_file(path);
    }
    Err(format!("Cannot locate {name:?}; provide the existing toolchain executable (WINDBOT_DOTNET or WINDBOT_ZIG for overrides)").into())
}

fn property(key: &str, path: &Path) -> Result<String> {
    Ok(format!("-p:{key}={}", config_path(path)?))
}

fn copy_inputs(source: &Path, destination: &Path, watch_inputs: bool) -> Result<()> {
    fs::create_dir_all(destination)?;
    if watch_inputs {
        watch(source)?;
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_inputs(&path, &target, watch_inputs)?;
        } else if path.is_file() {
            if watch_inputs {
                watch(&path)?;
            }
            fs::copy(&path, target)?;
        } else {
            return Err(format!("Unsupported native input (directory symlinks are not followed): {}", path.display()).into());
        }
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<Output> {
    let output = command.output().map_err(|e| format!("Cannot run {command:?}: {e}"))?;
    if !output.status.success() {
        return Err(format!("{command:?} failed ({}):\n{}\n{}", output.status,
            String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(output)
}

/// Preserve NativeAOT's unbox stubs outside the managed EH/GC range for Zig.
/// Validate the complete command table before changing any bytes.
pub fn preserve_unbox_section(data: &mut [u8]) -> Result<()> {
    fn word(data: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([data[offset], data[offset + 1], data[offset + 2], data[offset + 3]])
    }
    if data.len() < 32 || word(data, 0) != 0xfeedfacf {
        return Err("Expected a little-endian 64-bit Mach-O ILC object".into());
    }
    if word(data, 12) != 1 {
        return Err("Expected a relocatable Mach-O object".into());
    }
    let count = word(data, 16) as usize;
    let command_end = 32usize.checked_add(word(data, 20) as usize).ok_or("Mach-O command size overflow")?;
    if command_end > data.len() {
        return Err("Invalid Mach-O command table".into());
    }
    let mut offset = 32;
    let mut found = None;
    for _ in 0..count {
        if command_end - offset < 8 {
            return Err("Truncated Mach-O command".into());
        }
        let command = word(data, offset);
        let size = word(data, offset + 4) as usize;
        if size < 8 || size > command_end - offset {
            return Err("Invalid Mach-O load command".into());
        }
        if command == 0x19 {
            if size < 72 {
                return Err("Truncated Mach-O segment".into());
            }
            let sections = word(data, offset + 64) as usize;
            if sections > (size - 72) / 80 {
                return Err("Invalid Mach-O segment section table".into());
            }
            for index in 0..sections {
                let section = offset + 72 + index * 80;
                let name = &data[section..section + 16];
                let segment = &data[section + 16..section + 32];
                if name.split(|b| *b == 0).next() == Some(b"__unbox".as_slice())
                    && segment.split(|b| *b == 0).next() == Some(b"__TEXT".as_slice()) {
                    if found.replace(section + 64).is_some() {
                        return Err("Expected exactly one NativeAOT __unbox section".into());
                    }
                }
            }
        }
        offset += size;
    }
    if offset != command_end {
        return Err("Mach-O command count does not match command table size".into());
    }
    let flags = found.ok_or("Expected NativeAOT __unbox section is missing")?;
    let preserved = word(data, flags) & !0x80000400;
    data[flags..flags + 4].copy_from_slice(&preserved.to_le_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(data: &mut [u8], offset: usize, value: u32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn object() -> Vec<u8> {
        let mut data = vec![0; 32 + 72 + 80];
        put(&mut data, 0, 0xfeedfacf);
        put(&mut data, 12, 1);
        put(&mut data, 16, 1);
        put(&mut data, 20, 152);
        put(&mut data, 32, 0x19);
        put(&mut data, 36, 152);
        put(&mut data, 96, 1);
        data[104..111].copy_from_slice(b"__unbox");
        data[120..126].copy_from_slice(b"__TEXT");
        put(&mut data, 168, 0x80000423);
        data
    }

    #[test]
    fn clears_only_instruction_attributes_and_is_idempotent() {
        let mut data = object();
        let original = data.clone();
        preserve_unbox_section(&mut data).unwrap();
        assert_eq!(&data[168..172], &0x23u32.to_le_bytes());
        assert_eq!(&data[..168], &original[..168]);
        assert_eq!(&data[172..], &original[172..]);
        let once = data.clone();
        preserve_unbox_section(&mut data).unwrap();
        assert_eq!(once, data);
    }

    #[test]
    fn every_truncated_prefix_is_rejected_without_mutation() {
        let original = object();
        for size in 0..original.len() {
            let mut data = original[..size].to_vec();
            let before = data.clone();
            assert!(preserve_unbox_section(&mut data).is_err(), "size {size}");
            assert_eq!(data, before);
        }
    }

    #[test]
    fn malformed_tables_are_rejected_without_mutation() {
        for (offset, value) in [(0, 0), (12, 2), (16, 0), (16, 2), (20, u32::MAX),
            (36, 0), (36, 7), (36, 71), (36, u32::MAX), (96, 2), (96, u32::MAX)] {
            let mut data = object();
            put(&mut data, offset, value);
            let before = data.clone();
            assert!(preserve_unbox_section(&mut data).is_err(), "offset {offset}, value {value}");
            assert_eq!(data, before);
        }
    }

    #[test]
    fn missing_and_duplicate_unbox_are_rejected() {
        let mut missing = object();
        missing[104] = b'x';
        assert!(preserve_unbox_section(&mut missing).is_err());
        let mut duplicate = object();
        duplicate.extend_from_within(104..184);
        put(&mut duplicate, 20, 232);
        put(&mut duplicate, 36, 232);
        put(&mut duplicate, 96, 2);
        let before = duplicate.clone();
        assert!(preserve_unbox_section(&mut duplicate).is_err());
        assert_eq!(duplicate, before);
    }

    #[test]
    fn config_values_reject_record_injection() {
        for value in ["/tmp/a\nb", "/tmp/a\rb", "/tmp/a\0b"] {
            assert!(config_path(Path::new(value)).is_err());
        }
        assert_eq!(config_path(Path::new("/tmp/a=b c")).unwrap(), "/tmp/a=b c");
    }
}
