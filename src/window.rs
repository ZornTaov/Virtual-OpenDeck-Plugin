//! The applet's windows: the deck itself, and the settings window opened from its handle.

use crate::state::State;

use std::str::FromStr;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

pub const DECK: &str = "deck";
pub const SETTINGS: &str = "settings";

/// Build the deck window. It is undecorated and transparent so that only the keys themselves are visible, and it is
/// created hidden because it sizes and positions itself once it knows how large its grid is.
///
/// It is also created unfocusable, which is what a physical deck amounts to on screen: pressing one of its keys must
/// leave the focus where it is, or an action that simulates input would send it to the deck instead of to whatever the
/// user is working in. The window takes the focus only for the things that need a keyboard, and gives it back when the
/// next key is pressed.
pub fn create_deck(app: &AppHandle) -> Result<(), tauri::Error> {
	if app.get_webview_window(DECK).is_some() {
		return Ok(());
	}

	WebviewWindowBuilder::new(app, DECK, WebviewUrl::App("deck.html".into()))
		.title("Virtual Deck")
		.inner_size(600.0, 400.0)
		.decorations(false)
		.transparent(true)
		.always_on_top(true)
		.focusable(false)
		.visible(false)
		.shadow(false)
		.resizable(false)
		.disable_drag_drop_handler()
		.build()?;

	watch_focus(app);
	Ok(())
}

/// Show the deck window, optionally hiding it again as soon as a key or Escape is pressed. The window is built if the
/// applet was closed earlier, which is how OpenDeck's plugin settings button brings it back.
pub fn show_deck(app: &AppHandle, one_shot: bool) -> Result<(), tauri::Error> {
	*app.state::<State>().one_shot.lock().unwrap() = one_shot;
	// A page that loads after this asked for the deck shows it, rather than starting minimized as it does at startup.
	*app.state::<State>().asked_for.lock().unwrap() = true;

	if app.get_webview_window(DECK).is_none() {
		create_deck(app)?;
		// The device is registered again for the deck that is about to appear.
		let handle = app.clone();
		tauri::async_runtime::spawn(async move { crate::bridge::ensure_registered(&handle).await });
		return Ok(());
	}

	on_main_thread(app, move |app| {
		let Some(window) = app.get_webview_window(DECK) else {
			return Ok(());
		};
		// One shot mode is dismissed with Escape, so it is the one mode that needs the keyboard.
		window.set_focusable(one_shot)?;
		window.unminimize()?;
		window.show()?;
		if one_shot {
			window.set_focus()?;
		}
		// The window places itself, since only the page knows where its keys are.
		let _ = window.emit("shown", one_shot);
		Ok(())
	})
}

/// Bring the deck window up minimized, which is how the applet starts. OpenDeck launches it whenever it starts itself,
/// so the deck is not something the user asked to see; it waits on the taskbar instead, where they can find it whether
/// or not a global shortcut is configured.
pub fn start_minimized(app: &AppHandle) -> Result<(), tauri::Error> {
	on_main_thread(app, |app| {
		let Some(window) = app.get_webview_window(DECK) else {
			return Ok(());
		};
		// Once the window is up there is nothing to do, and doing it again would take the size it should return to from
		// a window that is currently minimized, leaving it with no size to go back to.
		if window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
			return Ok(());
		}
		show_minimized(&window)
	})
}

#[cfg(windows)]
fn show_minimized(window: &tauri::WebviewWindow) -> Result<(), tauri::Error> {
	use windows_sys::Win32::Foundation::RECT;
	use windows_sys::Win32::UI::WindowsAndMessaging::{
		GetWindowRect, SW_SHOWMINNOACTIVE, SetWindowPlacement, WINDOWPLACEMENT,
	};

	let hwnd = window.hwnd()?.0 as _;

	// SAFETY: the handle belongs to a window that is alive for the duration of these calls, which are made on the main
	// thread, and both structures are owned here and given their own size. Whether the window reports itself minimized
	// or visible afterwards is asked of the system rather than of a state kept alongside it, so nothing is left
	// disagreeing about the window.
	unsafe {
		let mut rect: RECT = std::mem::zeroed();
		if GetWindowRect(hwnd, &mut rect) == 0 {
			return Ok(());
		}

		// Where a window goes when it is restored is remembered from the last time it was shown, and this one has never
		// been shown, so restoring it from the taskbar would give a window of the size Windows invents for one that has
		// no size to go back to. Saying where it belongs and that it is minimized in the same breath avoids both that
		// and the flash of showing it only to minimize it again.
		let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
		placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
		placement.showCmd = SW_SHOWMINNOACTIVE as u32;
		placement.rcNormalPosition = rect;
		SetWindowPlacement(hwnd, &placement);
	}

	Ok(())
}

#[cfg(not(windows))]
fn show_minimized(window: &tauri::WebviewWindow) -> Result<(), tauri::Error> {
	window.show()?;
	window.minimize()
}

/// Put the deck window away. It is minimized rather than hidden so that it can always be brought back from the taskbar,
/// even when no global shortcut is configured.
pub fn hide_deck(app: &AppHandle) -> Result<(), tauri::Error> {
	*app.state::<State>().one_shot.lock().unwrap() = false;

	on_main_thread(app, |app| match app.get_webview_window(DECK) {
		Some(window) => {
			window.set_focusable(false)?;
			window.minimize()
		}
		None => Ok(()),
	})
}

/// Put the deck window away and wait for the focus to land back on whatever held it before the deck appeared.
///
/// This is what a one shot press waits for: an action that simulates typing sends its input to the focused window, so
/// the deck has to be out of the way before OpenDeck hears about the press at all.
pub async fn hide_and_settle(app: &AppHandle) {
	if let Err(error) = hide_deck(app) {
		log::warn!("Failed to put the deck window away: {error}");
	}
	// Putting the window away is enough to move the focus on where a window holds it, but not on macOS, where the
	// application stays active with no windows to show for it.
	restore_focus(app);
	settle(app).await;
}

/// Whether typing would currently reach the applet rather than whatever the user is working in. The deck only takes the
/// focus after its menu has been opened, or in one shot mode; simply pressing its keys never gives it the focus.
pub fn holds_focus(app: &AppHandle) -> bool {
	let window = app
		.get_webview_window(DECK)
		.and_then(|window| window.is_focused().ok())
		.unwrap_or(false);

	// macOS activates an application when a window of it is clicked, whatever that window can do with the keyboard, and
	// simulated input goes to the active application. The deck window never becomes the key window there, so asking it
	// is not enough.
	#[cfg(target_os = "macos")]
	let held = window || app_is_active(app);
	#[cfg(not(target_os = "macos"))]
	let held = window;

	held
}

/// Let the deck window take the focus, for the menu and its keyboard shortcuts. What held the focus is remembered so
/// that the next key press can hand it straight back.
pub fn take_focus(app: &AppHandle) -> Result<(), tauri::Error> {
	remember_focus(app);
	on_main_thread(app, |app| {
		let Some(window) = app.get_webview_window(DECK) else {
			return Ok(());
		};
		window.set_focusable(true)?;
		window.set_focus()
	})
}

/// Give the focus back to whatever held it before the deck window took it, and wait for it to land there.
pub async fn yield_focus(app: &AppHandle) {
	let _ = on_main_thread(app, |app| match app.get_webview_window(DECK) {
		// Being unfocusable stops the window taking the focus again; it does not give up the focus it already holds.
		Some(window) => window.set_focusable(false),
		None => Ok(()),
	});
	restore_focus(app);
	settle(app).await;
}

/// Wait until the deck window no longer holds the focus. Both minimizing and handing the focus back happen on the event
/// loop, and the system moves the focus afterwards, so the window is watched rather than the call being assumed to have
/// taken effect by the time it returns.
async fn settle(app: &AppHandle) {
	const POLL: Duration = Duration::from_millis(20);
	const GIVE_UP: Duration = Duration::from_millis(500);
	/// The window that receives the focus is not necessarily ready for input the instant it receives it.
	const SETTLE: Duration = Duration::from_millis(40);

	let mut waited = Duration::ZERO;
	while waited < GIVE_UP {
		tokio::time::sleep(POLL).await;
		waited += POLL;
		if !holds_focus(app) {
			break;
		}
	}

	tokio::time::sleep(SETTLE).await;
}

pub fn toggle_deck(app: &AppHandle, one_shot: bool) -> Result<(), tauri::Error> {
	// With the applet closed there is no window to toggle, so a shortcut opens it again.
	let Some(window) = app.get_webview_window(DECK) else {
		return show_deck(app, one_shot);
	};

	let away = window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(false);
	match away {
		true => show_deck(app, one_shot),
		false => hide_deck(app),
	}
}

/// Open the settings window, or focus it if it is already open.
///
/// The window is built on whichever thread asks for it, and deliberately not on the main thread: building a window from
/// inside a task dispatched to the main thread leaves it with a webview that never loads its page, so it comes up blank.
pub fn open_settings(app: &AppHandle) -> Result<(), tauri::Error> {
	if app.get_webview_window(SETTINGS).is_some() {
		return on_main_thread(app, |app| {
			let Some(window) = app.get_webview_window(SETTINGS) else {
				return Ok(());
			};
			window.unminimize()?;
			window.show()?;
			window.set_focus()
		});
	}

	WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("settings.html".into()))
		.title("Virtual Deck Settings")
		.inner_size(560.0, 620.0)
		.min_inner_size(420.0, 420.0)
		.resizable(true)
		.build()?;

	Ok(())
}

/// Close the applet: its windows go away and OpenDeck loses the virtual device, but the plugin itself keeps running so
/// that the gear beside it in OpenDeck's plugin manager, or a global shortcut, can bring it back.
pub fn close_applet(app: &AppHandle) {
	for (_, window) in app.webview_windows() {
		let _ = window.destroy();
	}
}

fn on_main_thread<F: FnOnce(&AppHandle) -> Result<(), tauri::Error> + Send + 'static>(
	app: &AppHandle,
	task: F,
) -> Result<(), tauri::Error> {
	let app = app.clone();
	app.clone().run_on_main_thread(move || {
		if let Err(error) = task(&app) {
			log::error!("Failed to update a window: {error}");
		}
	})
}

/// Register the configured global shortcuts, replacing any that were registered before.
pub fn update_shortcuts(app: &AppHandle) {
	let shortcuts = app.global_shortcut();
	if let Err(error) = shortcuts.unregister_all() {
		log::warn!("Failed to unregister global shortcuts: {error}");
	}

	let config = app.state::<State>().config.lock().unwrap().clone();
	for value in [&config.toggle_shortcut, &config.one_shot_shortcut] {
		if value.is_empty() {
			continue;
		}
		match Shortcut::from_str(value) {
			Ok(shortcut) => {
				if let Err(error) = shortcuts.register(shortcut) {
					log::warn!("Failed to register the global shortcut {value}: {error}");
				}
			}
			Err(error) => log::warn!("Failed to parse the global shortcut {value}: {error}"),
		}
	}
}

pub fn handle_shortcut(app: &AppHandle, shortcut: &Shortcut) {
	let config = app.state::<State>().config.lock().unwrap().clone();
	let matches = |value: &str| {
		!value.is_empty()
			&& Shortcut::from_str(value)
				.map(|parsed| parsed.id() == shortcut.id())
				.unwrap_or(false)
	};

	let result = if matches(&config.toggle_shortcut) {
		toggle_deck(app, false)
	} else if matches(&config.one_shot_shortcut) {
		toggle_deck(app, true)
	} else {
		Ok(())
	};

	if let Err(error) = result {
		log::warn!("Failed to handle a global shortcut: {error}");
	}
}

/// Keep track of the window the focus should go back to.
///
/// The deck window mostly cannot take the focus, but it does for its menu, and the taskbar can give it the focus at any
/// time whatever its style says, so the window that had it is noted as it changes rather than only when the deck takes
/// it. The focus does not move often and asking which window has it is a single call, so a slow poll is enough.
#[cfg(windows)]
fn watch_focus(app: &AppHandle) {
	const POLL: Duration = Duration::from_millis(400);

	let app = app.clone();
	tauri::async_runtime::spawn(async move {
		loop {
			tokio::time::sleep(POLL).await;
			if app.get_webview_window(DECK).is_none() {
				return;
			}
			if !holds_focus(&app) {
				remember_focus(&app);
			}
		}
	});
}

#[cfg(windows)]
fn remember_focus(app: &AppHandle) {
	use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

	// SAFETY: the call takes no arguments, and the handle it returns is only remembered, never dereferenced.
	let foreground = unsafe { GetForegroundWindow() } as isize;
	let deck = app
		.get_webview_window(DECK)
		.and_then(|window| window.hwnd().ok())
		.map(|handle| handle.0 as isize);

	// A window of the applet's own is not somewhere the focus should be sent back to.
	if foreground == 0 || Some(foreground) == deck {
		return;
	}
	*app.state::<State>().previous_focus.lock().unwrap() = Some(foreground);
}

#[cfg(windows)]
fn restore_focus(app: &AppHandle) {
	use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;

	let Some(window) = app.state::<State>().previous_focus.lock().unwrap().take() else {
		return;
	};
	// SAFETY: the handle came from the window system; one that has since gone away makes the call fail rather than
	// do something else.
	unsafe { SetForegroundWindow(window as _) };
}

#[cfg(not(windows))]
fn watch_focus(_app: &AppHandle) {}
#[cfg(not(windows))]
fn remember_focus(_app: &AppHandle) {}

/// Run something on the main thread and wait for what it returns, which AppKit needs and Tauri does not offer.
#[cfg(target_os = "macos")]
fn on_main_thread_for<T: Send + 'static>(
	app: &AppHandle,
	task: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
	let (sender, receiver) = std::sync::mpsc::channel();
	app.run_on_main_thread(move || {
		let _ = sender.send(task());
	})
	.ok()?;
	receiver.recv_timeout(Duration::from_millis(250)).ok()
}

/// Whether the applet is the active application, which is where macOS sends simulated input.
#[cfg(target_os = "macos")]
fn app_is_active(app: &AppHandle) -> bool {
	on_main_thread_for(app, || {
		// SAFETY: NSApplication is only touched from the main thread, which is where this runs.
		unsafe {
			let shared: *mut objc2::runtime::AnyObject =
				objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
			objc2::msg_send![shared, isActive]
		}
	})
	.unwrap_or(false)
}

/// Give up being the active application, which hands that to whichever application was active before. There is no
/// choosing which one, as there is on Windows, but the deck is never where typing should go, so anywhere else will do.
#[cfg(target_os = "macos")]
fn restore_focus(app: &AppHandle) {
	on_main_thread_for(app, || {
		// SAFETY: as above, this runs on the main thread.
		unsafe {
			let shared: *mut objc2::runtime::AnyObject =
				objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
			let _: () = objc2::msg_send![shared, deactivate];
		}
	});
}

/// Nothing on Linux can hand the focus to another window, so a press there waits for the focus to move on its own
/// before giving up on it. An unfocusable window means it rarely has to.
#[cfg(all(not(windows), not(target_os = "macos")))]
fn restore_focus(_app: &AppHandle) {}

/// A rectangle of the deck window, in physical pixels relative to the top left of the window, that should catch mouse input.
///
/// macOS cannot shape a window like this, but the page sends the rectangles whatever the platform, so the type is read
/// nowhere there.
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Clone, Copy, serde::Deserialize)]
pub struct HitRect {
	pub x: i32,
	pub y: i32,
	pub width: i32,
	pub height: i32,
	/// Corner radius, so that the corners of round keys are not caught by the window either. Only Windows can round
	/// the corners of a shape; elsewhere a key catches the cursor in its corners as well.
	#[cfg_attr(not(windows), allow(dead_code))]
	pub radius: i32,
}

/// Whether this platform can shape the window's input region. Where it cannot, the deck window falls back to toggling
/// whether the whole window ignores the cursor as it moves over the transparent parts of the window.
pub fn hit_region_supported() -> bool {
	!cfg!(target_os = "macos")
}

/// Restrict mouse input (and drawing) to the given parts of the deck window, so that clicks anywhere else reach whatever is behind it.
pub fn set_hit_region(app: &AppHandle, rects: Vec<HitRect>) -> Result<(), tauri::Error> {
	on_main_thread(app, move |app| {
		let Some(window) = app.get_webview_window(DECK) else {
			return Ok(());
		};
		apply_hit_region(&window, &rects)
	})
}

#[cfg(windows)]
fn apply_hit_region(window: &tauri::WebviewWindow, rects: &[HitRect]) -> Result<(), tauri::Error> {
	use windows_sys::Win32::Graphics::Gdi::{
		CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
	};

	let hwnd = window.hwnd()?.0 as _;

	// SAFETY: the handle belongs to a window that is alive for the duration of this call, which happens on the main thread.
	unsafe {
		// Without any rectangles the window is left unshaped rather than being made entirely uninteractive.
		if rects.is_empty() {
			SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
			return Ok(());
		}

		let region = CreateRectRgn(0, 0, 0, 0);
		for rect in rects {
			let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
			let part = match rect.radius {
				0 => CreateRectRgn(rect.x, rect.y, right, bottom),
				radius => CreateRoundRectRgn(rect.x, rect.y, right, bottom, radius * 2, radius * 2),
			};
			CombineRgn(region, region, part, RGN_OR);
			DeleteObject(part);
		}

		// The system takes ownership of the region here, so it must not be deleted afterwards.
		SetWindowRgn(hwnd, region, 1);
	}

	Ok(())
}

/// Restrict input to the given rectangles with the window's input shape, which GTK supports on X11 and Wayland alike.
///
/// A shape here is made of rectangles alone, so the corners of round keys are not cut out of it and a click in the
/// corner of a key counts as a press. Nobody can see the difference, and everything between the keys, which is what
/// matters, still belongs to whatever is behind the window.
#[cfg(not(any(windows, target_os = "macos")))]
fn apply_hit_region(window: &tauri::WebviewWindow, rects: &[HitRect]) -> Result<(), tauri::Error> {
	use gtk::prelude::WidgetExt;

	let gtk_window = window.gtk_window()?;
	if rects.is_empty() {
		// Without any rectangles the window is left unshaped rather than being made entirely uninteractive.
		gtk_window.input_shape_combine_region(None);
		return Ok(());
	}

	// The rectangles arrive in the physical pixels that Windows wants; GTK works in the scaled pixels of the desktop.
	let scale = window.scale_factor()?;
	let region = cairo::Region::create();
	for rect in rects {
		let scaled = cairo::RectangleInt::new(
			(rect.x as f64 / scale).floor() as i32,
			(rect.y as f64 / scale).floor() as i32,
			(rect.width as f64 / scale).ceil() as i32,
			(rect.height as f64 / scale).ceil() as i32,
		);
		if let Err(error) = region.union_rectangle(&scaled) {
			log::warn!("Failed to add a rectangle to the deck window's shape: {error}");
		}
	}
	gtk_window.input_shape_combine_region(Some(&region));

	Ok(())
}

/// macOS has no way to shape what a window receives, so the deck falls back there to ignoring the cursor as a whole
/// whenever it is over the transparent parts of the window.
#[cfg(target_os = "macos")]
fn apply_hit_region(
	_window: &tauri::WebviewWindow,
	_rects: &[HitRect],
) -> Result<(), tauri::Error> {
	Ok(())
}
