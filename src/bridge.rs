//! The connection to OpenDeck: registers the virtual device, receives the images OpenDeck renders for it,
//! and sends presses back as if they came from a physical device.
//!
//! The OpenAction protocol is spoken directly rather than through the `openaction` crate, because this plugin needs
//! events that the crate does not know about, and it drops the ones it does not recognise.

use crate::config::Config;
use crate::state::{APP, State};

use std::collections::HashMap;
use std::sync::OnceLock;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tauri::{Emitter, Manager};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// The identifier of the virtual device. Its first two characters are the device namespace claimed in the manifest,
/// which is what allows this plugin to receive the images OpenDeck renders for it.
pub const DEVICE_ID: &str = "vd-virtualdeck";
pub const DEVICE_NAME: &str = "Virtual Deck";

type Sink = futures_util::stream::SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;

static SOCKET: Mutex<Option<Sink>> = Mutex::const_new(None);
static UUID: OnceLock<String> = OnceLock::new();

/// A key or encoder of the virtual device.
pub fn slot_key(controller: &str, position: u8) -> String {
	format!("{controller}.{position}")
}

async fn send(event: Value) {
	let mut socket = SOCKET.lock().await;
	let Some(sink) = socket.as_mut() else { return };
	if let Err(error) = sink.send(Message::Text(event.to_string().into())).await {
		log::error!("Failed to send an event to OpenDeck: {error}");
	}
}

/// Tell OpenDeck that a key of the virtual device was pressed or released.
pub async fn press(controller: &str, position: u8, pressed: bool) {
	let event = match (controller, pressed) {
		("Encoder", true) => "encoderDown",
		("Encoder", false) => "encoderUp",
		(_, true) => "keyDown",
		(_, false) => "keyUp",
	};
	send(json!({ "event": event, "payload": { "device": DEVICE_ID, "position": position } })).await;
}

/// Tell OpenDeck that an encoder of the virtual device was turned.
pub async fn rotate(position: u8, ticks: i16) {
	send(json!({ "event": "encoderChange", "payload": { "device": DEVICE_ID, "position": position, "ticks": ticks } })).await;
}

async fn register_device(config: &Config) {
	// Registering the same identifier again replaces the previous registration.
	send(json!({ "event": "deregisterDevice", "payload": DEVICE_ID })).await;
	send(json!({
		"event": "registerDevice",
		"payload": {
			"id": DEVICE_ID,
			"name": DEVICE_NAME,
			"rows": config.rows,
			"columns": config.columns,
			"encoders": config.encoders,
			// The type OpenDeck uses for devices that are not a specific piece of Elgato hardware.
			"type": 7,
		},
	}))
	.await;

	// Ask OpenDeck for the images of the profile currently selected on the device.
	send(json!({ "event": "rerenderImages", "payload": DEVICE_ID })).await;
}

/// Store a new configuration, register the virtual device again if its size changed, and update the global shortcuts.
/// `save` writes the configuration back to OpenDeck; it is skipped when the configuration just came from there.
pub async fn apply_config(config: Config, save: bool) {
	let Some(app) = APP.get() else { return };
	let state = app.state::<State>();

	let previous = {
		let mut current = state.config.lock().unwrap();
		let previous = current.clone();
		*current = config.clone();
		previous
	};

	let registered = *state.registered.lock().unwrap();
	if !registered || previous.device_changed(&config) {
		register_device(&config).await;
		*state.registered.lock().unwrap() = true;
	}

	crate::window::update_shortcuts(app);
	let _ = app.emit("config", &config);

	if save {
		save_config().await;
	}
}

/// Save the configuration currently held in memory as this plugin's global settings.
pub async fn save_config() {
	let Some(app) = APP.get() else { return };
	let Some(uuid) = UUID.get() else { return };
	let config = app.state::<State>().config.lock().unwrap().clone();

	send(json!({ "event": "setGlobalSettings", "context": uuid, "payload": config })).await;
}

/// Take the virtual device away from OpenDeck, so that it does not linger while the applet is closed.
pub async fn shutdown() {
	if let Some(app) = APP.get() {
		*app.state::<State>().registered.lock().unwrap() = false;
	}
	send(json!({ "event": "deregisterDevice", "payload": DEVICE_ID })).await;
}

/// Register the virtual device again after the applet was closed and then opened once more.
pub async fn ensure_registered(app: &tauri::AppHandle) {
	let state = app.state::<State>();
	if *state.registered.lock().unwrap() {
		return;
	}

	let config = state.config.lock().unwrap().clone();
	register_device(&config).await;
	*state.registered.lock().unwrap() = true;
}

#[derive(Clone, serde::Serialize)]
struct ImageEvent {
	key: String,
	image: Option<String>,
}

async fn handle(event: Value) {
	let Some(app) = APP.get() else { return };

	match event
		.get("event")
		.and_then(Value::as_str)
		.unwrap_or_default()
	{
		"didReceiveGlobalSettings" => {
			let settings = event
				.pointer("/payload/settings")
				.cloned()
				.unwrap_or(Value::Null);
			let config: Config = serde_json::from_value(settings).unwrap_or_default();
			apply_config(config.sanitised(), false).await;
		}

		"setImage" => {
			if event.get("device").and_then(Value::as_str) != Some(DEVICE_ID) {
				return;
			}

			let state = app.state::<State>();
			let image = event
				.get("image")
				.and_then(Value::as_str)
				.map(str::to_owned);
			let controller = event.get("controller").and_then(Value::as_str);
			let position = event.get("position").and_then(Value::as_u64);

			match (controller, position) {
				(Some(controller), Some(position)) => {
					let key = slot_key(controller, position as u8);
					let mut images = state.images.lock().unwrap();
					match &image {
						Some(image) => images.insert(key.clone(), image.clone()),
						None => images.remove(&key),
					};
					drop(images);
					let _ = app.emit("image", ImageEvent { key, image });
				}
				// A missing controller and position means every key of the device is to be cleared.
				_ => {
					state.images.lock().unwrap().clear();
					let _ = app.emit("images", HashMap::<String, String>::new());
				}
			}
		}

		// The gear beside this plugin in OpenDeck's plugin manager: bring the deck back and show its settings.
		"showSettingsInterface" => {
			let _ = crate::window::show_deck(app, false);
			if let Err(error) = crate::window::open_settings(app) {
				log::error!("Failed to open the settings window: {error}");
			}
		}

		other => log::debug!("Ignoring event {other} from OpenDeck"),
	}
}

/// Connect to OpenDeck and process its events until the connection closes.
pub async fn run(args: Vec<String>) {
	let lookup = |flag: &str| -> Option<String> {
		let position = args
			.iter()
			.position(|argument| argument.to_lowercase().trim() == flag)?;
		args.get(position + 1).cloned()
	};

	let (Some(port), Some(uuid), Some(register_event)) = (
		lookup("-port"),
		lookup("-pluginuuid"),
		lookup("-registerevent"),
	) else {
		log::error!("OpenDeck did not provide the details needed to connect to it");
		return;
	};

	let socket = match tokio_tungstenite::connect_async(format!("ws://localhost:{port}")).await {
		Ok((socket, _)) => socket,
		Err(error) => return log::error!("Failed to connect to OpenDeck: {error}"),
	};

	let (sink, mut stream) = socket.split();
	*SOCKET.lock().await = Some(sink);
	let _ = UUID.set(uuid.clone());

	send(json!({ "event": register_event, "uuid": uuid })).await;
	// The virtual device is registered once the configuration arrives, since its size is part of the configuration.
	send(json!({ "event": "getGlobalSettings", "context": uuid })).await;

	while let Some(message) = stream.next().await {
		let Ok(Message::Text(text)) = message else {
			continue;
		};
		match serde_json::from_str::<Value>(&text) {
			Ok(event) => handle(event).await,
			Err(error) => log::warn!("Failed to read an event from OpenDeck: {error}"),
		}
	}

	log::warn!("Disconnected from OpenDeck");
}
