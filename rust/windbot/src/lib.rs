//! Rust interface to WindBot, compiled from the bundled C# sources with NativeAOT.
//! build.rs selects a .NET RID using Cargo's target triple; prebuilt overrides are optional.

use std::{
	borrow::Borrow,
	error::Error,
	ffi::{CStr, c_char, c_void},
	fmt,
};
pub use ygopro_cdb_reader::Card;

mod ffi {
	use super::{Card, c_char, c_void};

	#[repr(C)]
	pub struct Text {
		data: *const u8,
		len: usize,
	}

	impl Text {
		pub fn borrow(value: &str) -> Self {
			Self { data: value.as_ptr(), len: value.len() }
		}
	}

	#[repr(C)]
	pub struct CardRecord {
		name: Text,
		desc: Text,
		hint: *const Text,
		setcode: *const u16,
		code: u32,
		alias: u32,
		card_type: u32,
		level: u32,
		attribute: u32,
		race: u32,
		attack: i32,
		defense: i32,
		lscale: u32,
		rscale: u32,
		link_marker: u32,
		category: u32,
		ot: u8,
	}

	impl CardRecord {
		pub fn borrow(card: &Card, hints: &[Text; 16]) -> Self {
			Self {
				name: Text::borrow(&card.name),
				desc: Text::borrow(&card.desc),
				hint: hints.as_ptr(),
				setcode: card.setcode.as_ptr(),
				code: card.code,
				alias: card.alias,
				card_type: card.card_type,
				level: card.level,
				attribute: card.attribute,
				race: card.race,
				attack: card.attack,
				defense: card.defense,
				lscale: card.lscale,
				rscale: card.rscale,
				link_marker: card.link_marker,
				category: card.category,
				ot: card.ot,
			}
		}
	}

	unsafe extern "C" {
		pub fn windbot_load_cards(cards: *const CardRecord, count: usize, stride: usize) -> i32;
		pub fn windbot_run(json: *const u8, length: usize) -> i32;
		pub fn windbot_serve(port: i32, json: *const u8, length: usize) -> i32;
		pub fn windbot_list() -> *mut c_char;
		pub fn windbot_last_error() -> *mut c_char;
		pub fn windbot_free(value: *mut c_void);
	}
}

#[derive(Debug)]
pub struct WindBotError(String);

impl fmt::Display for WindBotError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(&self.0)
	}
}

impl Error for WindBotError {}

/// Accepts vectors or slices of Card or &Card. Borrow a vector to keep it after loading.
/// The native database copies the data before this function returns.
/// Call before starting bots. Replacement fails while any bot is running.
pub fn load_cards<T: Borrow<Card>>(cards: impl AsRef<[T]>) -> Result<(), WindBotError> {
	let cards: &[T] = cards.as_ref();
	let hints: Vec<[ffi::Text; 16]> = cards.iter()
		.map(|card: &T| T::borrow(card).hint.each_ref().map(|text: &String| ffi::Text::borrow(text)))
		.collect();
	let records: Vec<ffi::CardRecord> = cards.iter().zip(&hints)
		.map(|(card, hint): (&T, &[ffi::Text; 16])| ffi::CardRecord::borrow(T::borrow(card), hint))
		.collect();
	// SAFETY: cards, hints and records remain alive and immutable until the synchronous copy ends.
	let status: i32 = unsafe {
		ffi::windbot_load_cards(records.as_ptr(), records.len(), size_of::<ffi::CardRecord>())
	};
	check_status(status)
}

/// Returns JSON rows [Chinese name, AI name, deck, dialog, level].
pub fn list_bots() -> Result<String, WindBotError> {
	let pointer: *mut c_char = unsafe { ffi::windbot_list() };
	if pointer.is_null() {
		return Err(last_error());
	}
	take_string(pointer)
}

/// Blocks until the bot disconnects. Run on a worker thread.
/// None uses {}: localhost:7911, a random Normal AI and its embedded resources.
/// Accepts a JSON options object with WindBotInfo field names.
/// Card data must already have been loaded with load_cards.
pub fn run(options: Option<&str>) -> Result<(), WindBotError> {
	let json: &str = options.unwrap_or("{}");
	let status: i32 = unsafe { ffi::windbot_run(json.as_ptr(), json.len()) };
	check_status(status)
}

/// Starts the HTTP server and blocks while it is running. Card data must already be loaded.
/// Pass None for defaults or Some with a JSON object of logging options.
pub fn serve(port: i32, options: Option<&str>) -> Result<(), WindBotError> {
	let json: &str = options.unwrap_or("{}");
	let status: i32 = unsafe { ffi::windbot_serve(port, json.as_ptr(), json.len()) };
	check_status(status)
}

fn check_status(status: i32) -> Result<(), WindBotError> {
	if status == 0 {
		Ok(())
	} else {
		Err(last_error())
	}
}

fn last_error() -> WindBotError {
	let pointer: *mut c_char = unsafe { ffi::windbot_last_error() };
	if pointer.is_null() {
		return WindBotError("WindBot returned no error message.".into());
	}
	match take_string(pointer) {
		Ok(message) => WindBotError(message),
		Err(error) => error,
	}
}

// Only accepts pointers returned by WindBot's allocated-string exports.
fn take_string(pointer: *mut c_char) -> Result<String, WindBotError> {
	let result: Result<String, WindBotError> = unsafe { CStr::from_ptr(pointer) }
		.to_str()
		.map(str::to_owned)
		.map_err(|error: std::str::Utf8Error| WindBotError(error.to_string()));
	unsafe { ffi::windbot_free(pointer.cast()) };
	result
}
