use std::{any::Any, panic::catch_unwind};

fn main() -> Result<(), windbot_rs::WindBotError> {
	let _: String = windbot_rs::list_bots()?;
	let result: Result<(), Box<dyn Any + Send>> = catch_unwind(|| panic!("Expected cross-platform ABI probe"));
	assert!(result.is_err());
	let bots: String = windbot_rs::list_bots()?;
	println!("{bots}");
	Ok(())
}
