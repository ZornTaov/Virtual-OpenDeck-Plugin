// The applet is a windowed application, so it must not open a console window of its own on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod config;
mod state;
mod window;

use config::Config;
use state::{APP, State};

use std::collections::HashMap;

use tauri::WindowEvent;

#[derive(serde::Serialize)]
struct Snapshot {
	config: Config,
	images: HashMap<String, String>,
	one_shot: bool,
	hit_region_supported: bool,
}

/// Everything the deck window needs to draw itself.
#[tauri::command]
fn get_snapshot(state: tauri::State<State>) -> Snapshot {
	Snapshot {
		config: state.config.lock().unwrap().clone(),
		images: state.images.lock().unwrap().clone(),
		one_shot: *state.one_shot.lock().unwrap(),
		hit_region_supported: window::hit_region_supported(),
	}
}

#[tauri::command]
fn get_config(state: tauri::State<State>) -> Config {
	state.config.lock().unwrap().clone()
}

/// Store a configuration edited in one of the windows and tell OpenDeck about it.
#[tauri::command]
async fn set_config(config: Config) {
	bridge::apply_config(config.sanitised(), true).await;
}

/// Remember a value that the deck window updates as it is used, without going through a full configuration update.
#[tauri::command]
async fn remember(
	state: tauri::State<'_, State>,
	position: Option<(i32, i32)>,
	key: Option<String>,
) -> Result<(), ()> {
	{
		let mut config = state.config.lock().unwrap();
		if position.is_some() {
			config.last_position = position;
		}
		if key.is_some() {
			config.last_key = key;
		}
	}
	bridge::save_config().await;
	Ok(())
}

#[tauri::command]
async fn press(controller: String, position: u8, pressed: bool) {
	let device = bridge::DEVICE_ID.to_owned();
	let result = match (controller.as_str(), pressed) {
		("Encoder", true) => openaction::device_plugin::encoder_down(device, position).await,
		("Encoder", false) => openaction::device_plugin::encoder_up(device, position).await,
		(_, true) => openaction::device_plugin::key_down(device, position).await,
		(_, false) => openaction::device_plugin::key_up(device, position).await,
	};
	if let Err(error) = result {
		log::error!("Failed to send a press to OpenDeck: {error}");
	}
}

#[tauri::command]
async fn rotate(position: u8, ticks: i16) {
	if let Err(error) =
		openaction::device_plugin::encoder_change(bridge::DEVICE_ID.to_owned(), position, ticks)
			.await
	{
		log::error!("Failed to send an encoder rotation to OpenDeck: {error}");
	}
}

#[tauri::command]
fn set_hit_region(app: tauri::AppHandle, rects: Vec<window::HitRect>) -> bool {
	if !window::hit_region_supported() {
		return false;
	}
	if let Err(error) = window::set_hit_region(&app, rects) {
		log::error!("Failed to shape the deck window: {error}");
		return false;
	}
	true
}

/// The windows have no visible console of their own, so they report failures into the log OpenDeck keeps for this plugin.
#[tauri::command]
fn log(message: String) {
	log::warn!("{message}");
}

#[tauri::command]
fn minimize_deck(app: tauri::AppHandle) {
	let _ = window::hide_deck(&app);
}

#[tauri::command]
async fn open_settings(app: tauri::AppHandle) {
	if let Err(error) = window::open_settings(&app) {
		log::error!("Failed to open the settings window: {error}");
	}
}

/// Leave OpenDeck without a virtual device and quit.
#[tauri::command]
async fn exit_applet(app: tauri::AppHandle) {
	bridge::shutdown().await;
	window::quit(&app).await;
}

fn main() {
	{
		use simplelog::*;
		// OpenDeck captures the output of its plugins into a log file of their own.
		if let Err(error) = TermLogger::init(
			LevelFilter::Debug,
			simplelog::Config::default(),
			TerminalMode::Stdout,
			ColorChoice::Never,
		) {
			eprintln!("Logger initialization failed: {error}");
		}
	}

	tauri::Builder::default()
		.manage(State::default())
		.plugin(
			tauri_plugin_global_shortcut::Builder::new()
				.with_handler(|app, shortcut, event| {
					if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
						window::handle_shortcut(app, shortcut);
					}
				})
				.build(),
		)
		.invoke_handler(tauri::generate_handler![
			get_snapshot,
			get_config,
			set_config,
			remember,
			press,
			rotate,
			set_hit_region,
			log,
			minimize_deck,
			open_settings,
			exit_applet,
		])
		.on_window_event(|window, event| {
			// Closing the deck window puts it away rather than quitting the applet; the applet is quit from the handle menu.
			if window.label() == window::DECK
				&& let WindowEvent::CloseRequested { api, .. } = event
			{
				api.prevent_close();
				let _ = window.minimize();
			}
		})
		.setup(|app| {
			let handle = app.handle().clone();
			APP.set(handle.clone()).ok();

			window::create_deck(&handle)?;
			// The deck window shows itself once it has sized and placed its grid; this is only a backstop for a page that never gets that far.
			let backstop = handle.clone();
			tauri::async_runtime::spawn(async move {
				tokio::time::sleep(std::time::Duration::from_secs(3)).await;
				let _ = window::show_deck(&backstop, false);
			});

			let args: Vec<String> = std::env::args().collect();
			if args
				.iter()
				.any(|argument| argument.to_lowercase() == "-port")
			{
				tauri::async_runtime::spawn(bridge::run(args));
			} else {
				// Started by hand rather than by OpenDeck: the window still runs, it just has nothing to talk to.
				log::warn!(
					"No OpenDeck connection details were given; running without a connection"
				);
			}

			Ok(())
		})
		.run(tauri::generate_context!())
		.expect("failed to run the Virtual Deck applet");
}
