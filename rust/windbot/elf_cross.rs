use std::{
	collections::BTreeSet,
	error::Error,
	fs,
	path::{Component, Path, PathBuf},
	process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn prepare(native: &Path, output: &Path, watch_native: bool) -> Result<PathBuf> {
	let native: PathBuf = native.canonicalize()?;
	let stage: PathBuf = output.join("linux-cross");
	fs::create_dir_all(&stage)?;
	let stage: PathBuf = stage.canonicalize()?;
	if stage == native || stage.starts_with(&native) || native.starts_with(&stage) {
		return Err("Linux cross staging must be separate from original NativeAOT inputs".into());
	}
	let gc: PathBuf = native.join("runtime/libRuntime.WorkstationGC.a");
	let listing: Output = Command::new("llvm-nm").args(["--defined-only", "--format=posix"]).arg(&gc).output()?;
	if !listing.status.success() { return Err(String::from_utf8_lossy(&listing.stderr).into_owned().into()); }
	let text: String = String::from_utf8(listing.stdout)?;
	let names: BTreeSet<&str> = text.lines().filter_map(|line: &str| line.split_whitespace().next())
		.filter(|name: &&str| name.starts_with("__unw_") || name.starts_with("unw_")
			|| name.starts_with("_Unwind_") || name.contains("libunwind")
			|| name.starts_with("__register_frame") || name.starts_with("__deregister_frame")).collect();
	if names.is_empty() { return Err("Cannot find NativeAOT's bundled LLVM unwinder symbols".into()); }
	let mut mapping: String = String::new();
	for name in names { mapping.push_str(&format!("{name} windbot_aot_{name}\n")); }
	let symbols: PathBuf = stage.join("unwind-symbols.txt");
	fs::write(&symbols, mapping)?;
	let manifest: String = fs::read_to_string(native.join("native-dependencies.txt"))?;
	let mut files: Vec<PathBuf> = vec![PathBuf::from("WindBot.a")];
	for line in manifest.lines().map(str::trim).filter(|line: &&str| line.starts_with("runtime/")) {
		let relative: &Path = Path::new(line);
		if relative.components().any(|component: Component<'_>| !matches!(component, Component::Normal(_))) {
			return Err(format!("Invalid native dependency path: {line}").into());
		}
		files.push(relative.to_path_buf());
	}
	for relative in files {
		let source: PathBuf = native.join(&relative);
		let destination: PathBuf = stage.join(&relative);
		fs::create_dir_all(destination.parent().ok_or("Missing native dependency parent")?)?;
		if watch_native { println!("cargo:rerun-if-changed={}", source.display()); }
		// All references are rewritten together. NativeAOT keeps its private
		// unwinder while Rust and Zig retain their normal exception runtime.
		let result: Output = Command::new("llvm-objcopy").arg(format!("--redefine-syms={}", symbols.display()))
			.arg(&source).arg(&destination).output()?;
		if !result.status.success() {
			return Err(format!("Cannot isolate NativeAOT unwinder in {}: {}", source.display(), String::from_utf8_lossy(&result.stderr)).into());
		}
	}
	for name in ["native-dependencies.txt", "native-rid.txt"] {
		let source: PathBuf = native.join(name);
		if watch_native { println!("cargo:rerun-if-changed={}", source.display()); }
		fs::copy(source, stage.join(name))?;
	}
	Ok(stage)
}
