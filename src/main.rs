// The applet is a windowed application, so it must not open a console window of its own on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod config;
mod state;
mod window;

use config::Config;
use state::{APP, State};

use std::collections::HashMap;

use tauri::{Manager, WindowEvent};

#[derive(serde::Serialize)]
struct Snapshot {
	config: Config,
	images: HashMap<String, String>,
	one_shot: bool,
	hit_region_supported: bool,
	/// Whether the deck should arrive minimized rather than showing itself, which it does when nothing has asked for it.
	start_minimized: bool,
}

/// Everything the deck window needs to draw itself.
#[tauri::command]
fn get_snapshot(state: tauri::State<State>) -> Snapshot {
	Snapshot {
		config: state.config.lock().unwrap().clone(),
		images: state.images.lock().unwrap().clone(),
		one_shot: *state.one_shot.lock().unwrap(),
		hit_region_supported: window::hit_region_supported(),
		start_minimized: !*state.asked_for.lock().unwrap(),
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
async fn press(app: tauri::AppHandle, controller: String, position: u8, pressed: bool) {
	// The deck window does not take the focus when its keys are pressed, but it does hold it after its menu has been
	// used, and an action that simulates input would then send it to the deck. The focus goes back first in that case;
	// only the press itself waits, so how long the key is held is still reported as it happened.
	if pressed && window::holds_focus(&app) {
		window::yield_focus(&app).await;
	}
	bridge::press(&controller, position, pressed).await;
}

/// Press a key of the virtual device once the deck window is out of the way, which is how a one shot press reaches
/// OpenDeck: an action that simulates input would otherwise send it to the deck window rather than to the window that
/// was focused before the deck appeared.
#[tauri::command]
async fn press_after_hide(app: tauri::AppHandle, controller: String, position: u8) {
	window::hide_and_settle(&app).await;
	bridge::press(&controller, position, true).await;
	bridge::press(&controller, position, false).await;
}

/// Take the focus for the handle's menu, which is used with the keyboard as well as the mouse.
#[tauri::command]
fn take_focus(app: tauri::AppHandle) {
	if let Err(error) = window::take_focus(&app) {
		log::warn!("Failed to focus the deck window: {error}");
	}
}

#[tauri::command]
async fn rotate(position: u8, ticks: i16) {
	bridge::rotate(position, ticks).await;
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

/// Bring the window up minimized once the page has sized it, so that it is ready to be restored.
#[tauri::command]
fn start_minimized(app: tauri::AppHandle) {
	if let Err(error) = window::start_minimized(&app) {
		log::error!("Failed to start the deck window minimized: {error}");
	}
}

#[tauri::command]
async fn open_settings(app: tauri::AppHandle) {
	if let Err(error) = window::open_settings(&app) {
		log::error!("Failed to open the settings window: {error}");
	}
}

/// Close the applet, leaving OpenDeck without the virtual device until it is opened again.
#[tauri::command]
async fn exit_applet(app: tauri::AppHandle) {
	bridge::shutdown().await;
	window::close_applet(&app);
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
			press_after_hide,
			take_focus,
			rotate,
			set_hit_region,
			log,
			minimize_deck,
			start_minimized,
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
			// The deck window puts itself on the taskbar once it has sized its grid; this is only a backstop for a page
			// that never gets that far, so that there is still something to restore.
			let backstop = handle.clone();
			tauri::async_runtime::spawn(async move {
				tokio::time::sleep(std::time::Duration::from_secs(3)).await;
				if !*backstop.state::<State>().asked_for.lock().unwrap() {
					let _ = window::start_minimized(&backstop);
				}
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
		.build(tauri::generate_context!())
		.expect("failed to build the Virtual Deck applet")
		.run(|_app, event| {
			// Closing the applet leaves the plugin running with no windows, ready to open them again, so the usual
			// "the last window closed, so quit" behaviour is prevented. An explicit exit carries a code and still quits.
			if let tauri::RunEvent::ExitRequested {
				code: None, api, ..
			} = event
			{
				api.prevent_exit();
			}
		});
}
