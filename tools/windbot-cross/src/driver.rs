use std::{
	collections::BTreeSet,
	env,
	ffi::OsString,
	fs,
	io,
	path::{Path, PathBuf},
	process::{Command, Output},
	sync::atomic::{AtomicU64, Ordering},
};

type Result<T> = std::result::Result<T, String>;
static NEXT_LINK: AtomicU64 = AtomicU64::new(0);

pub fn run() -> Result<()> {
	if let Ok(host) = env::var("WINDBOT_CROSS_HOST") {
		if host != env::consts::OS {
			return Err(format!("This cross configuration requires a {host} host, got {}", env::consts::OS));
		}
	}
	let target_os: String = env::var("WINDBOT_CROSS_OS").unwrap_or_else(|_| "macos".into());
	match target_os.as_str() {
		"linux" => linux(),
		"windows" => windows(),
		"macos" if env::consts::OS == "macos" => execute(Command::new("xcrun")
			.args(["--sdk", "macosx", "clang"]).args(env::args_os().skip(1))),
		"macos" => { crate::common::main(false); Ok(()) }
		_ => Err(format!("Unsupported WINDBOT_CROSS_OS: {target_os}")),
	}
}

fn execute(command: &mut Command) -> Result<()> {
	let output: Output = command.output().map_err(|error: io::Error| format!("Cannot run {command:?}: {error}"))?;
	if output.status.success() {
		use std::io::Write;
		io::stdout().write_all(&output.stdout).map_err(|error: io::Error| error.to_string())?;
		io::stderr().write_all(&output.stderr).map_err(|error: io::Error| error.to_string())?;
		Ok(())
	} else {
		Err(format!("{command:?} failed ({}):\n{}\n{}", output.status,
			String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
	}
}

fn checked_zig() -> Result<PathBuf> {
	let path: PathBuf = crate::common::zig()?;
	let output: Output = Command::new(&path).arg("version").output().map_err(|error: io::Error| error.to_string())?;
	if !output.status.success() || String::from_utf8_lossy(&output.stdout).trim() != "0.17.1" {
		return Err(format!("Cross linking requires Zig 0.17.1: {}", path.display()));
	}
	Ok(path)
}

fn linux() -> Result<()> {
	let args: Vec<OsString> = crate::common::expand(env::args_os().skip(1).collect(), &mut BTreeSet::new())?;
	let target: &str = args.iter().filter_map(|argument: &OsString| argument.to_str())
		.find_map(|argument: &str| argument.strip_prefix("--target=")).ok_or("Missing Linux --target link argument; select a config.*-to-linux.toml file")?;
	if !matches!(target, "x86_64-linux-gnu" | "aarch64-linux-gnu" | "x86_64-linux-musl" | "aarch64-linux-musl") {
		return Err(format!("Unsupported Linux Zig target: {target}"));
	}
	let mut command: Command = Command::new(checked_zig()?);
	command.args(["cc", "-fno-sanitize=undefined"]);
	for argument in &args {
		// NativeAOT's GC archive already carries LLVM libunwind. Asking Zig for
		// gcc_s/unwind would add a second copy of the same implementation.
		if argument == "-lgcc_s" || argument == "-lunwind" { continue; }
		// Rust passes whole-archive inputs as linker options. Zig's cc driver
		// accepts these archives as ordinary inputs, including Windows paths.
		if let Some(path) = argument.to_str().and_then(|argument: &str| argument.strip_prefix("-Wl,")) {
			if Path::new(path).is_file() { command.arg(path); continue; }
		}
		if argument != "-pie" && argument != "-Wl,-pie" && argument != "-Wl,-e0x0" && argument != "-Wl,-e,0x0"
			&& argument != "-Wl,-z,nostart-stop-gc" {
			command.arg(argument);
		}
	}
	// Zig does not accept -z nostart-stop-gc. AotAnywhere retains this section
	// by rooting __Module instead, which also works with lld's section GC.
	command.arg("-Wl,-u,__Module");
	execute(&mut command)
}

fn packages() -> Result<PathBuf> {
	if let Some(path) = env::var_os("NUGET_PACKAGES") { return Ok(PathBuf::from(path)); }
	let home: OsString = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"))
		.ok_or("Set NUGET_PACKAGES, HOME or USERPROFILE")?;
	Ok(PathBuf::from(home).join(".nuget/packages"))
}

fn xml(value: &str) -> String {
	value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
		.replace('"', "&quot;").replace('\'', "&apos;")
}

fn msbuild(value: &str) -> String {
	value.replace('%', "%25").replace(';', "%3B").replace('$', "%24")
		.replace('@', "%40").replace('(', "%28").replace(')', "%29").replace('*', "%2A").replace('?', "%3F")
}

// Match AotAnywhere's response-line tokenizer. Preserve Windows path separators.
fn msvc_tokens(text: &str) -> Result<Vec<String>> {
	let mut result: Vec<String> = Vec::new();
	let mut token: String = String::new();
	let mut quoted: bool = false;
	let mut started: bool = false;
	for character in text.trim_start_matches('\u{feff}').chars() {
		if character == '\0' { return Err("NUL in MSVC response file".into()); }
		if character == '"' { quoted = !quoted; started = true; }
		else if character.is_whitespace() && !quoted {
			if started { result.push(std::mem::take(&mut token)); started = false; }
		} else { token.push(character); started = true; }
	}
	if quoted { return Err("Unterminated quote in MSVC response file".into()); }
	if started { result.push(token); }
	Ok(result)
}

fn expand_msvc(args: Vec<String>, stack: &mut BTreeSet<PathBuf>) -> Result<Vec<String>> {
	let mut result: Vec<String> = Vec::new();
	for argument in args {
		if let Some(name) = argument.strip_prefix('@') {
			let path: PathBuf = fs::canonicalize(name).map_err(|error: io::Error| format!("{name}: {error}"))?;
			if stack.len() >= 64 || !stack.insert(path.clone()) { return Err("Recursive MSVC response file".into()); }
			let data: Vec<u8> = fs::read(&path).map_err(|error: io::Error| error.to_string())?;
			let text: String = if data.starts_with(&[0xff, 0xfe]) {
				if data.len() % 2 != 0 { return Err("Truncated UTF-16 response file".into()); }
				let words: Vec<u16> = data[2..].chunks_exact(2).map(|pair: &[u8]| u16::from_le_bytes([pair[0], pair[1]])).collect();
				String::from_utf16(&words).map_err(|error| error.to_string())?
			} else { String::from_utf8(data).map_err(|error| error.to_string())? };
			result.extend(expand_msvc(msvc_tokens(&text)?, stack)?);
			stack.remove(&path);
		} else { result.push(argument); }
	}
	Ok(result)
}

struct Scratch(PathBuf);
impl Drop for Scratch {
	fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn whole_archive(name: &str, directories: &[PathBuf], scratch: &Path, index: usize) -> Result<Vec<String>> {
	let path: PathBuf = if Path::new(name).is_file() { PathBuf::from(name) }
		else { directories.iter().map(|directory: &PathBuf| directory.join(name))
			.find(|path: &PathBuf| path.is_file()).ok_or_else(|| format!("Cannot find whole-archive input {name}"))? };
	let path: PathBuf = fs::canonicalize(path).map_err(|error: io::Error| error.to_string())?;
	let directory: PathBuf = scratch.join(format!("archive-{index}"));
	fs::create_dir(&directory).map_err(|error: io::Error| error.to_string())?;
	let archiver: OsString = env::var_os("WINDBOT_LLVM_AR").unwrap_or_else(|| "llvm-ar".into());
	let listing: Output = Command::new(&archiver).arg("t").arg(&path).output().map_err(|error: io::Error| error.to_string())?;
	if !listing.status.success() { return Err(String::from_utf8_lossy(&listing.stderr).into_owned()); }
	let members: String = String::from_utf8(listing.stdout).map_err(|error| error.to_string())?;
	let mut names: BTreeSet<&str> = BTreeSet::new();
	for member in members.lines() {
		if !names.insert(member) { return Err(format!("Duplicate whole-archive member {member}")); }
	}
	let mut result: Vec<String> = Vec::new();
	for member in members.lines().filter(|member: &&str| member.ends_with(".o") || member.ends_with(".obj")) {
		// llvm-lib preserves absolute member names. Read their bytes instead of
		// allowing the archive member name to determine a filesystem path.
		let object: Output = Command::new(&archiver).arg("pP").arg(&path).arg(member).output()
			.map_err(|error: io::Error| error.to_string())?;
		if !object.status.success() || object.stdout.is_empty() {
			return Err(format!("Cannot read whole-archive member {member}: {}", String::from_utf8_lossy(&object.stderr)));
		}
		let input: PathBuf = directory.join(format!("member-{}.obj", result.len()));
		fs::write(&input, &object.stdout).map_err(|error: io::Error| error.to_string())?;
		result.push(input.to_str().ok_or("Windows cross inputs must be UTF-8")?.into());
	}
	if result.is_empty() { return Err(format!("Whole-archive input has no objects: {}", path.display())); }
	Ok(result)
}

fn compiler_builtins(archive: &str, scratch: &Path, index: usize) -> Result<String> {
	let objects: Vec<String> = whole_archive(archive, &[], scratch, index)?;
	let input: PathBuf = scratch.join("rust-builtins-original.rlib");
	let output: PathBuf = scratch.join("rust-builtins.rlib");
	let archiver: OsString = env::var_os("WINDBOT_LLVM_AR").unwrap_or_else(|| "llvm-ar".into());
	execute(Command::new(archiver).arg("crs").arg(&input).args(&objects))?;
	let symbols: Output = Command::new("llvm-nm").args(["--defined-only", "--format=posix"])
		.arg(&input).output().map_err(|error: io::Error| error.to_string())?;
	if !symbols.status.success() { return Err(String::from_utf8_lossy(&symbols.stderr).into_owned()); }
	let text: String = String::from_utf8(symbols.stdout).map_err(|error| error.to_string())?;
	let names: BTreeSet<&str> = text.lines().filter_map(|line: &str| line.split_whitespace().next())
		.filter(|name: &&str| name.starts_with(".weak.") && name.ends_with(".default")).collect();
	let mut command: Command = Command::new("llvm-objcopy");
	for name in names {
		// COFF weak aliases refer to their fallback by symbol index. Only give
		// Rust's internal fallback a distinct name; public weak symbols stay intact.
		command.arg(format!("--redefine-sym={name}=.weak.windbot_rust.{}", &name[6..]));
	}
	execute(command.arg(&input).arg(&output))?;
	Ok(output.to_str().ok_or("Windows cross inputs must be UTF-8")?.into())
}

fn windows() -> Result<()> {
	if env::consts::OS == "windows" { return Err("Use the native MSVC linker on Windows".into()); }
	let raw: Vec<String> = env::args_os().skip(1).map(|argument: OsString| argument.into_string()
		.map_err(|_| "Windows cross arguments must be UTF-8".to_owned())).collect::<Result<Vec<String>>>()?;
	let args: Vec<String> = expand_msvc(raw, &mut BTreeSet::new())?;
	let target: &str = args.iter().find_map(|argument: &String| argument.strip_prefix("--target="))
		.ok_or("Missing Windows --target link argument; select config.*-to-windows.toml")?;
	if !matches!(target, "x86_64-windows-gnu" | "aarch64-windows-gnu") { return Err(format!("Unsupported Windows Zig target: {target}")); }
	let output: &str = args.iter().find_map(|argument: &String| argument.get(..5)
		.filter(|prefix: &&str| prefix.eq_ignore_ascii_case("/OUT:")).map(|_| &argument[5..]))
		.ok_or("Windows link requires /OUT:")?;
	let parent: &Path = Path::new(output).parent().filter(|path: &&Path| !path.as_os_str().is_empty()).unwrap_or(Path::new("."));
	let parent: PathBuf = fs::canonicalize(parent).map_err(|error: io::Error| error.to_string())?;
	let directory: PathBuf = parent.join(format!(".windbot-link-{}-{}", std::process::id(), NEXT_LINK.fetch_add(1, Ordering::Relaxed)));
	fs::create_dir(&directory).map_err(|error: io::Error| error.to_string())?;
	let scratch: Scratch = Scratch(directory);
	let directories: Vec<PathBuf> = args.iter().filter_map(|argument: &String| argument.get(..9)
		.filter(|prefix: &&str| prefix.eq_ignore_ascii_case("/LIBPATH:")).map(|_| PathBuf::from(&argument[9..]))).collect();
	let mut inputs: Vec<String> = Vec::new();
	for argument in &args {
		if argument.get(..14).is_some_and(|prefix: &str| prefix.eq_ignore_ascii_case("/WHOLEARCHIVE:")) {
			inputs.extend(whole_archive(&argument[14..], &directories, &scratch.0, inputs.len())?);
		} else if argument.eq_ignore_ascii_case("/WHOLEARCHIVE") {
			return Err("Global /WHOLEARCHIVE is unsupported; specify an archive path".into());
		} else if Path::new(argument).file_name().and_then(|name| name.to_str())
			.is_some_and(|name: &str| name.starts_with("libcompiler_builtins-") && name.ends_with(".rlib")) {
			inputs.push(compiler_builtins(argument, &scratch.0, inputs.len())?);
		} else { inputs.push(argument.clone()); }
	}
	let aot: PathBuf = packages()?.join("studev.aotanywhere/1.2.1/build");
	let tasks: PathBuf = aot.join("tasks/AotAnywhere.Tasks.dll");
	let glue: PathBuf = aot.join("aotanywhere-msvc-glue.c");
	if !tasks.is_file() || !glue.is_file() { return Err("Restore StuDev.AotAnywhere 1.2.1 for the Windows RID before cross linking".into()); }
	let zig: PathBuf = checked_zig()?;
	let metadata_source: PathBuf = scratch.0.join("rust-type-info.cpp");
	let metadata_object: PathBuf = scratch.0.join("rust-type-info.obj");
	// Rust's MSVC exception descriptors reference the native type_info vtable.
	// Emit it with the Microsoft C++ ABI, without depending on SDK headers or
	// replacing exception handling. Allocation/deallocation comes from the
	// MSVC operators supplied by AotAnywhere's CRT glue.
	fs::write(&metadata_source, r#"class type_info {
public:
    virtual ~type_info() noexcept;
private:
    void* cached_name = nullptr;
    char decorated_name[1] = {};
};
type_info::~type_info() noexcept {}
extern "C" type_info* windbot_type_info_anchor() { return new type_info; }
"#).map_err(|error: io::Error| error.to_string())?;
	let metadata_target: &str = if target.starts_with("x86_64-") { "--target=x86_64-windows-msvc" }
		else { "--target=aarch64-windows-msvc" };
	execute(Command::new(&zig).args(["c++", metadata_target, "-std=c++11", "-nostdinc", "-nostdinc++",
		"-fno-rtti", "-fno-exceptions", "-fno-stack-protector", "-fno-sanitize=undefined", "-c"])
		.arg(&metadata_source).arg("-o").arg(&metadata_object))?;
	inputs.push(metadata_object.to_str().ok_or("Windows cross inputs must be UTF-8")?.into());
	let mut project: String = format!("<Project><UsingTask TaskName=\"AotAnywhere.Tasks.AotAnywhereWindowsLink\" AssemblyFile=\"{}\"/><ItemGroup>", xml(&msbuild(&tasks.to_string_lossy())));
	for input in &inputs {
		// Task items are response-file lines, so keep each argument quoted and
		// escape MSBuild item separators/property syntax before XML encoding.
		if input.contains(['"', '\r', '\n', '\0']) { return Err("Unsupported quote or control character in Windows link argument".into()); }
		let line: String = format!("\"{input}\"");
		let escaped: String = msbuild(&line);
		project.push_str(&format!("<LinkArgument Include=\"{}\"/>", xml(&escaped)));
	}
	project.push_str(&format!("</ItemGroup><Target Name=\"Link\"><AotAnywhereWindowsLink MsvcArgs=\"@(LinkArgument)\" ZigExe=\"{}\" SupportDir=\"{}\" GlueSource=\"{}\"/></Target></Project>",
		xml(&msbuild(&zig.to_string_lossy())), xml(&msbuild(&scratch.0.to_string_lossy())), xml(&msbuild(&glue.to_string_lossy()))));
	let project_path: PathBuf = scratch.0.join("windows-link.proj");
	fs::write(&project_path, project).map_err(|error: io::Error| error.to_string())?;
	let dotnet: OsString = env::var_os("WINDBOT_DOTNET").unwrap_or_else(|| "dotnet".into());
	execute(Command::new(dotnet).arg("msbuild").arg(&project_path).args(["-nologo", "-t:Link"]))
}
