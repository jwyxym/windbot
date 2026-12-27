use serde_json::{Map, Value};
use std::{
	collections::HashSet,
	env,
	error::Error,
	io::{Error as IoError, ErrorKind},
};
use windbot_rs::{load_cards, run, serve};
use ygopro_cdb_reader::{Card, path};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
	let args: Vec<String> = env::args().skip(1).collect();
	let mut database_path: &str = "cards.cdb";
	let mut seen: HashSet<String> = HashSet::new();
	let mut options: Map<String, Value> = Map::new();
	let mut server_mode: bool = false;
	let mut server_port: i32 = 2399;
	for argument in &args {
		let (key, value): (&str, &str) = argument.split_once('=').ok_or_else(|| {
			IoError::new(ErrorKind::InvalidInput, format!("参数缺少 '='：{argument}"))
		})?;
		let key: String = key.trim().to_ascii_uppercase();
		let value: &str = value.trim();
		if !seen.insert(key.clone()) {
			return Err(IoError::new(
				ErrorKind::InvalidInput,
				format!("重复参数：{key}"),
			).into());
		}
		if key == "CARDDATAPATH" {
			if value.is_empty() {
				return Err(IoError::new(
					ErrorKind::InvalidInput,
					"CardDataPath 不能为空",
				).into());
			}
			database_path = value;
			continue;
		}
		if key == "SERVERMODE" {
			server_mode = if value.eq_ignore_ascii_case("true") {
				true
			} else if value.eq_ignore_ascii_case("false") {
				false
			} else {
				return Err(IoError::new(ErrorKind::InvalidInput, "ServerMode 必须为 True 或 False").into());
			};
			continue;
		}
		if key == "SERVERPORT" {
			server_port = value.parse::<i32>()?;
			if !(1..=65535).contains(&server_port) {
				return Err(IoError::new(ErrorKind::InvalidInput, "ServerPort 必须在 1 到 65535 之间").into());
			}
			continue;
		}
		let field: &str = match key.as_str() {
			"NAME" => "Name",
			"DECK" => "Deck",
			"DECKFILE" => "DeckFile",
			"DECKCODE" => "DeckCode",
			"DIALOG" => "Dialog",
			"HOST" => "Host",
			"HOSTINFO" => "HostInfo",
			"PORT" => "Port",
			"VERSION" => "Version",
			"HAND" => "Hand",
			"SEED" => "Seed",
			"GOFIRST" => "GoFirst",
			"DEBUG" => "Debug",
			"DEBUGPRINTTOCONSOLE" => "DebugPrintToConsole",
			"DEBUGLOGSAVE" => "DebugLogSave",
			"DEBUGLOGCACHE" => "DebugLogCache",
			"DEBUGLOGDIRECTORY" => "DebugLogDirectory",
			"DEBUGLOGCACHEMAXMIB" => "DebugLogCacheMaxMiB",
			"DEBUGLOGCACHEMAXCOUNT" => "DebugLogCacheMaxCount",
			"DEBUGLOGCACHELIFETIMESECONDS" => "DebugLogCacheLifetimeSeconds",
			"DEBUGLOGCACHECLEANUPINTERVALSECONDS" => "DebugLogCacheCleanupIntervalSeconds",
			"DEBUGLOGSPILLTHRESHOLDMIB" => "DebugLogSpillThresholdMiB",
			"CHAT" => "Chat",
			"USEPREERRATAEFFECTS" => "UsePreErrataEffects",
			"CONFIG" => {
				return Err(IoError::new(
					ErrorKind::InvalidInput,
					format!("当前单机器人入口不支持参数：{key}"),
				).into());
			}
			_ => continue,
		};
		let parsed: Value = match field {
			"Port" | "Version" | "Hand" | "Seed"
			| "DebugLogCacheMaxMiB" | "DebugLogCacheMaxCount" | "DebugLogCacheLifetimeSeconds"
			| "DebugLogCacheCleanupIntervalSeconds" | "DebugLogSpillThresholdMiB" => {
				let number: i32 = if let Some(hex) = value.strip_prefix("0x") {
					u32::from_str_radix(hex, 16)? as i32
				} else {
					value.parse::<i32>()?
				};
				Value::from(number)
			}
			"Debug" | "DebugPrintToConsole" | "DebugLogCache" | "Chat" | "GoFirst" | "UsePreErrataEffects" => {
				let enabled: bool = if value.eq_ignore_ascii_case("true") {
					true
				} else if value.eq_ignore_ascii_case("false") {
					false
				} else {
					return Err(IoError::new(
						ErrorKind::InvalidInput,
						format!("{field} 必须为 True 或 False"),
					).into());
				};
				Value::Bool(enabled)
			}
			_ => Value::String(value.to_owned()),
		};
		options.insert(field.to_owned(), parsed);
	}
	let json: String = serde_json::to_string(&options)?;
	let cards: Vec<Card> = path(database_path).await?;
	load_cards(&cards)?;
	drop(cards);
	if server_mode {
		serve(server_port, Some(&json))?;
	} else {
		run(Some(&json))?;
	}
	Ok(())
}
