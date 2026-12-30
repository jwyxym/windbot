fn main() -> Result<(), windbot_rs::WindBotError> {
	let bots = windbot_rs::list_bots()?;
	assert!(!bots.is_empty());
	println!("{bots}");
	Ok(())
}
