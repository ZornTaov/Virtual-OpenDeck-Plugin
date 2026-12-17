fn main() {
	// The window and tray icon is embedded at compile time by `generate_context!`, but tauri_build does not ask cargo to
	// watch the icon files, so a change to the icon alone would leave the binary as it was.
	println!("cargo:rerun-if-changed=icons");
	tauri_build::build()
}
