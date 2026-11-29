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
	/// Whether anything has asked for the deck to be shown. OpenDeck starts this applet when it starts, rather than
	/// anybody asking for it, so the deck stays hidden, reachable from its tray icon, until it is wanted.
	pub asked_for: Mutex<bool>,
	/// Whether the deck page has loaded and read its snapshot. Until then the window has no size worth showing, so a
	/// request to show it only sets `asked_for` and the page reveals itself once it has laid out its grid.
	pub page_ready: Mutex<bool>,
	/// The window that held the focus before the deck window took it, so that it can be given back. Only Windows can
	/// hand the focus to a particular window; macOS gives up being the active application instead, and needs nothing
	/// remembered to do it.
	#[cfg(windows)]
	pub previous_focus: Mutex<Option<isize>>,
}
