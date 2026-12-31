mod common;
mod driver;
fn main() {
	if let Err(error) = driver::run() {
		eprintln!("windbot-cross: {error}");
		std::process::exit(1);
	}
}
