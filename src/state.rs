//! State shared between the OpenDeck connection and the windows.

use crate::config::Config;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;

pub static APP: OnceLock<AppHandle> = OnceLock::new();

#[derive(Default)]
pub struct State {
	/// The image OpenDeck last rendered for each key, keyed by `controller.position`.
	pub images: Mutex<HashMap<String, String>>,
	pub config: Mutex<Config>,
	/// Whether the virtual device has been registered with OpenDeck yet.
	pub registered: Mutex<bool>,
	/// Whether the deck window should hide itself again as soon as a key or Escape is pressed.
	pub one_shot: Mutex<bool>,
}
