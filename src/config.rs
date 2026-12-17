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
fn background_color() -> String {
	"#262626".to_owned()
}
fn background_opacity() -> f64 {
	0.9
}
fn background_fit() -> String {
	"cover".to_owned()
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

	/// A panel drawn behind the keys, like the body of a physical deck; without it only the keys are drawn.
	pub background: bool,
	/// A `#rrggbb` colour.
	#[serde(default = "background_color")]
	pub background_color: String,
	#[serde(default = "background_opacity")]
	pub background_opacity: f64,
	/// The path of an image drawn over the background colour, or empty for none. It is read from where it is each time
	/// the deck loads it rather than copied, so a missing or unreadable file just leaves the colour on its own.
	pub background_image: String,
	/// How the image fills the background: `cover`, `contain`, `stretch` or `tile`.
	#[serde(default = "background_fit")]
	pub background_fit: String,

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
			background: false,
			background_color: background_color(),
			background_opacity: background_opacity(),
			background_image: String::new(),
			background_fit: background_fit(),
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
		self.background_opacity = self.background_opacity.clamp(0.1, 1.0);
		// The colour ends up in the deck's style, so anything but a plain hex colour is replaced rather than passed on.
		let hex = self.background_color.strip_prefix('#').unwrap_or("");
		if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
			self.background_color = background_color();
		}
		if !matches!(
			self.background_fit.as_str(),
			"cover" | "contain" | "stretch" | "tile"
		) {
			self.background_fit = background_fit();
		}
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
