//! Opt-in, project-local bootstrap; never invokes Cargo recursively.
use std::{collections::hash_map::DefaultHasher, env, error::Error, fs, hash::{Hash, Hasher}, path::{Path, PathBuf}, process::Command, thread, time::{Duration, Instant}};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Lock(PathBuf);
impl Drop for Lock {
    fn drop(&mut self) {
        // Only the exact directory successfully created by this invocation.
        let _ = fs::remove_dir(&self.0);
    }
}

pub fn prepare(package: &Path, output: &Path, host: &str) -> Result<()> {
    println!("cargo:rerun-if-env-changed=WINDBOT_CROSS_TOOLS_DIR");
    println!("cargo:rerun-if-env-changed=RUSTC");
    let Some(directory) = env::var_os("WINDBOT_CROSS_TOOLS_DIR") else { return Ok(()); };
    let directory = PathBuf::from(directory);
    if !directory.is_absolute() || directory.parent().is_none() {
        return Err("WINDBOT_CROSS_TOOLS_DIR must be an absolute project-local directory; use Cargo config env relative=true".into());
    }
    if fs::symlink_metadata(&directory).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return Err("WINDBOT_CROSS_TOOLS_DIR must not be a symlink".into());
    }
    fs::create_dir_all(&directory)?;
    let directory = directory.canonicalize()?;
    let suffix: &str = if host.contains("-windows-") { ".exe" } else { "" };
    let executable: PathBuf = directory.join(format!("windbot-cross-linker{suffix}"));
    let stamp = directory.join(".windbot-cross-linker.fingerprint");
    // Missing/deleted helper must invalidate an otherwise cached build script.
    println!("cargo:rerun-if-changed={}", executable.display());
    let source = package.join("tools/windbot-cross/src");
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let version = Command::new(&rustc).arg("-vV").output()?;
    if !version.status.success() { return Err("Cannot query host Rust compiler".into()); }
    let mut hash = DefaultHasher::new();
    host.hash(&mut hash); version.stdout.hash(&mut hash);
    for name in ["linker.rs", "common.rs", "driver.rs"] {
        let path = source.join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        fs::read(&path)?.hash(&mut hash);
    }
    let fingerprint = format!("windbot-cross-v1-{:016x}", hash.finish());
    let lockpath = directory.join(".windbot-cross-bootstrap.lock");
    let started = Instant::now();
    let _lock = loop {
        match fs::create_dir(&lockpath) {
            Ok(()) => break Lock(lockpath.clone()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && started.elapsed() < Duration::from_secs(60) => thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(format!("Cannot acquire bootstrap lock {}: {e}; if a previous build crashed, ensure no build is running before removing this lock directory", lockpath.display()).into()),
        }
    };
    if fs::symlink_metadata(&executable).map(|m| m.file_type().is_symlink()).unwrap_or(false) || fs::symlink_metadata(&stamp).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return Err("Refusing to replace a symlink in the cross tools cache".into());
    }
    let previous = fs::read_to_string(&stamp).ok();
    if executable.is_file() && previous.as_deref() == Some(&fingerprint) { return Ok(()); }
    if executable.exists() && !previous.as_deref().map(|s| s.starts_with("windbot-cross-v1-")).unwrap_or(false) {
        return Err(format!("Refusing to overwrite unowned executable {}", executable.display()).into());
    }
    // Compile in OUT_DIR, then atomically publish on the tools filesystem.
    let build: PathBuf = output.join(format!("windbot-cross-linker-host{suffix}"));
    let result = Command::new(&rustc).args(["--edition=2021", "--crate-name", "windbot_cross_linker", "--target", host, "-O"])
        .arg(source.join("linker.rs")).arg("-o").arg(&build).output()?;
    if !result.status.success() { return Err(format!("Host linker bootstrap failed:\n{}", String::from_utf8_lossy(&result.stderr)).into()); }
    let temporary = directory.join(format!(".windbot-cross-linker-{}.tmp", std::process::id()));
    if temporary.exists() { return Err(format!("Unexpected bootstrap temporary file {}", temporary.display()).into()); }
    fs::copy(&build, &temporary)?;
    if host.contains("-windows-") && executable.exists() { fs::remove_file(&executable)?; }
    fs::rename(&temporary, &executable)?;
    fs::write(&stamp, fingerprint)?;
    Ok(())
}
