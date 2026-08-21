//! Everything the user can configure, stored in OpenDeck as the plugin's global settings.

use serde::{Deserialize, Serialize};

fn rows() -> u8 {
	3
}
fn columns() -> u8 {
	5
}
fn zoom() -> f64 {
	1.0
}
fn placement() -> String {
	"cursor".to_owned()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
	/// The size of the virtual device registered with OpenDeck.
	#[serde(default = "rows")]
	pub rows: u8,
	#[serde(default = "columns")]
	pub columns: u8,
	pub encoders: u8,

	/// Where the deck window appears when it is shown: `cursor`, `cursor_key`, `last` or `system`.
	#[serde(default = "placement")]
	pub placement: String,
	#[serde(default = "zoom")]
	pub zoom: f64,
	pub hide_empty: bool,

	/// Global shortcuts, in the format understood by the global shortcut plugin, e.g. `CommandOrControl+Shift+KeyD`.
	pub toggle_shortcut: String,
	pub one_shot_shortcut: String,

	/// Remembered for the `last` placement and for putting the last pressed key under the cursor.
	pub last_position: Option<(i32, i32)>,
	pub last_key: Option<String>,
}

impl Default for Config {
	fn default() -> Self {
		Self {
			rows: rows(),
			columns: columns(),
			encoders: 0,
			placement: placement(),
			zoom: zoom(),
			hide_empty: false,
			toggle_shortcut: String::new(),
			one_shot_shortcut: String::new(),
			last_position: None,
			last_key: None,
		}
	}
}

impl Config {
	/// Sizes are clamped to what OpenDeck and the window can sensibly display.
	pub fn sanitised(mut self) -> Self {
		self.rows = self.rows.clamp(1, 8);
		self.columns = self.columns.clamp(1, 16);
		self.encoders = self.encoders.min(8);
		self.zoom = self.zoom.clamp(0.5, 3.0);
		if !matches!(
			self.placement.as_str(),
			"cursor" | "cursor_key" | "last" | "system"
		) {
			self.placement = placement();
		}
		self
	}

	/// Whether a change between two configurations requires the virtual device to be registered again.
	pub fn device_changed(&self, other: &Config) -> bool {
		self.rows != other.rows || self.columns != other.columns || self.encoders != other.encoders
	}
}
