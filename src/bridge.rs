//! The connection to OpenDeck: registers the virtual device, receives the images OpenDeck renders for it,
//! and sends presses back as if they came from a physical device.

use crate::config::Config;
use crate::state::{APP, State};

use std::collections::HashMap;

use openaction::device_plugin::{register_device, rerender_images, unregister_device};
use openaction::*;
use tauri::{Emitter, Manager};

/// The identifier of the virtual device. Its first two characters are the device namespace claimed in the manifest,
/// which is what allows this plugin to receive the images OpenDeck renders for it.
pub const DEVICE_ID: &str = "vd-virtualdeck";
pub const DEVICE_NAME: &str = "Virtual Deck";

/// A key or encoder of the virtual device.
pub fn slot_key(controller: &str, position: u8) -> String {
	format!("{controller}.{position}")
}

struct Handler;

#[async_trait]
impl global_events::GlobalEventHandler for Handler {
	async fn plugin_ready(&self) -> OpenActionResult<()> {
		// The device is registered once the configuration arrives, since its size is part of the configuration.
		get_global_settings().await
	}

	async fn did_receive_global_settings(
		&self,
		event: global_events::DidReceiveGlobalSettingsEvent,
	) -> OpenActionResult<()> {
		let config: Config = serde_json::from_value(event.payload.settings).unwrap_or_default();
		apply_config(config.sanitised(), false).await;
		Ok(())
	}

	async fn device_plugin_set_image(
		&self,
		event: global_events::SetImageEvent,
	) -> OpenActionResult<()> {
		if event.device != DEVICE_ID {
			return Ok(());
		}

		let Some(app) = APP.get() else { return Ok(()) };
		let state = app.state::<State>();

		match (event.controller, event.position) {
			// A missing controller and position means every key of the device is to be cleared.
			(None, _) | (_, None) => {
				state.images.lock().unwrap().clear();
				let _ = app.emit("images", HashMap::<String, String>::new());
			}
			(Some(controller), Some(position)) => {
				let key = slot_key(&controller, position);
				let mut images = state.images.lock().unwrap();
				match &event.image {
					Some(image) => images.insert(key.clone(), image.clone()),
					None => images.remove(&key),
				};
				drop(images);
				let _ = app.emit(
					"image",
					ImageEvent {
						key,
						image: event.image,
					},
				);
			}
		}

		Ok(())
	}
}

#[derive(Clone, serde::Serialize)]
struct ImageEvent {
	key: String,
	image: Option<String>,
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

	let registered = state.registered.lock().unwrap().clone();
	if !registered || previous.device_changed(&config) {
		register_device_now(&config).await;
		*state.registered.lock().unwrap() = true;
	}

	crate::window::update_shortcuts(app);
	let _ = app.emit("config", &config);

	if save && let Err(error) = set_global_settings(&config).await {
		log::error!("Failed to save the configuration: {error}");
	}
}

async fn register_device_now(config: &Config) {
	// Registering the same identifier again replaces the previous registration, so the device is only removed when its size shrinks.
	if let Err(error) = unregister_device(DEVICE_ID.to_owned()).await {
		log::warn!("Failed to deregister the virtual device: {error}");
	}

	if let Err(error) = register_device(
		DEVICE_ID.to_owned(),
		DEVICE_NAME.to_owned(),
		config.rows,
		config.columns,
		config.encoders,
		// Type 7 is what OpenDeck uses for devices that are not a specific piece of Elgato hardware.
		7,
	)
	.await
	{
		log::error!("Failed to register the virtual device: {error}");
		return;
	}

	// Ask OpenDeck to send the images for the profile that is currently selected on the device.
	if let Err(error) = rerender_images(DEVICE_ID.to_owned()).await {
		log::warn!("Failed to request images for the virtual device: {error}");
	}
}

/// Save the configuration currently held in memory.
pub async fn save_config() {
	let Some(app) = APP.get() else { return };
	let config = app.state::<State>().config.lock().unwrap().clone();
	if let Err(error) = set_global_settings(&config).await {
		log::error!("Failed to save the configuration: {error}");
	}
}

/// Take the virtual device away from OpenDeck, so that it does not linger once this applet has exited.
pub async fn shutdown() {
	if let Err(error) = unregister_device(DEVICE_ID.to_owned()).await {
		log::warn!("Failed to deregister the virtual device: {error}");
	}
}

/// Connect to OpenDeck and process its events until the connection closes.
pub async fn run(args: Vec<String>) {
	global_events::set_global_event_handler(&Handler);

	if let Err(error) = openaction::run(args).await {
		log::error!("Disconnected from OpenDeck: {error}");
	}
}
