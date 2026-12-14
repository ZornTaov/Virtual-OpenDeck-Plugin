const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const windows = window.__TAURI__.window;

const deck = windows.getCurrentWindow();

window.addEventListener("error", (event) => invoke("log", { message: `deck page error: ${event.message} (${event.filename}:${event.lineno})` }));
window.addEventListener("unhandledrejection", (event) => invoke("log", { message: `deck page rejection: ${event.reason}` }));
invoke("log", { message: "deck page loaded" });

// Layout, in CSS pixels before the zoom is applied.
const KEY = 96;
const GAP = 12;
const PAD = 8;
const HANDLE = 20;
// The menu is drawn inside the window, so the window is never smaller than the menu. Its size is measured rather than
// assumed, since it depends on the fonts the system ends up using.
let menuWidth = 248;
let menuHeight = 260;

let config = { rows: 3, columns: 5, encoders: 0, zoom: 1, hide_empty: false, placement: "cursor", last_position: null, last_key: null };
let images = {};
let oneShot = false;

// Keys with no action are still drawn as an outline, so an empty key is a transparent pixel rather than a missing image.
const BLANK = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

let windowPosition = { x: 0, y: 0 };
let windowScale = 1;

const menu = document.getElementById("menu");
const handle = document.getElementById("handle");
const grid = document.getElementById("grid");
const hideEmptyTick = document.getElementById("hide-empty-tick");

// --- the grid -------------------------------------------------------------------------------------------------------

function slotKey(controller, position) {
	return `${controller}.${position}`;
}

function buildGrid() {
	grid.style.setProperty("--key", `${KEY}px`);
	grid.style.setProperty("--gap", `${GAP}px`);
	grid.style.setProperty("--pad", `${PAD}px`);
	grid.replaceChildren();

	const keypad = document.createElement("div");
	keypad.className = "keypad";
	keypad.style.gridTemplateColumns = `repeat(${config.columns}, ${KEY}px)`;
	for (let position = 0; position < config.rows * config.columns; position++) {
		keypad.append(createKey("Keypad", position));
	}
	grid.append(keypad);

	if (config.encoders > 0) {
		const encoders = document.createElement("div");
		encoders.className = "encoders";
		for (let position = 0; position < config.encoders; position++) {
			encoders.append(createKey("Encoder", position));
		}
		grid.append(encoders);
	}

	applyImages();
}

function createKey(controller, position) {
	const key = document.createElement("img");
	key.className = controller == "Encoder" ? "key encoder" : "key";
	key.draggable = false;
	key.alt = `${controller} ${position + 1}`;
	key.dataset.controller = controller;
	key.dataset.position = position;

	// In one shot mode nothing is sent while the key is held: an action that types into the focused window would type
	// into the deck, which still has the focus. The whole press is sent by the applet once the deck is out of the way.
	key.addEventListener("mousedown", (event) => {
		if (event.button != 0) return;
		key.classList.add("pressed");
		if (!oneShot) invoke("press", { controller, position, pressed: true });
	});
	key.addEventListener("mouseup", (event) => {
		if (event.button != 0 || !key.classList.contains("pressed")) return;
		key.classList.remove("pressed");
		pressed(controller, position);

		if (!oneShot) return invoke("press", { controller, position, pressed: false });
		oneShot = false;
		closeMenu();
		invoke("press_after_hide", { controller, position });
	});
	key.addEventListener("mouseleave", () => {
		if (!key.classList.contains("pressed")) return;
		key.classList.remove("pressed");
		if (!oneShot) invoke("press", { controller, position, pressed: false });
	});
	if (controller == "Encoder") {
		// Turning an encoder is not a press: it never dismisses a one shot deck, since the point of turning one is to
		// watch what it changes, and each tick is reported as it happens rather than being held back.
		let turned = 0;
		key.addEventListener("wheel", (event) => {
			event.preventDefault();

			const delta = notches(event);
			// Turning back the other way starts over rather than having to undo the fraction of a notch already turned.
			if (delta * turned < 0) turned = 0;
			turned += delta;

			// Only whole notches are sent; what is left over is kept for the next event.
			const ticks = Math.trunc(turned);
			if (ticks == 0) return;
			turned -= ticks;
			invoke("rotate", { position, ticks: -ticks });
		});
	}

	return key;
}

// How far a wheel event turned an encoder, in notches. A wheel with notches reports one of them at a time, but touchpads
// and free spinning wheels report much smaller amounts far more often, and those add up to a notch instead of each being
// one. What the amount counts is up to the device: pixels, lines of text, or whole pages.
function notches(event) {
	const perNotch = event.deltaMode == 0 ? 100 : event.deltaMode == 1 ? 3 : 1;
	return event.deltaY / perNotch;
}

function pressed(controller, position) {
	config.last_key = slotKey(controller, position);
	invoke("remember", { position: null, key: config.last_key });
}

function applyImages() {
	for (const key of grid.querySelectorAll(".key")) {
		const image = images[slotKey(key.dataset.controller, key.dataset.position)];
		key.src = image || BLANK;
		key.classList.toggle("empty", !image);
		key.classList.toggle("hidden", !image && config.hide_empty);
	}
	scheduleRegion();
}

// --- window size, placement and shaping -----------------------------------------------------------------------------

async function refreshGeometry() {
	try {
		const [position, scale] = await Promise.all([deck.innerPosition(), deck.scaleFactor()]);
		windowPosition = position;
		windowScale = scale;
	} catch {}
}

function gridSize() {
	const width = config.columns * KEY + (config.columns - 1) * GAP + 2 * PAD;
	let height = config.rows * KEY + (config.rows - 1) * GAP + 2 * PAD;
	if (config.encoders > 0) height += KEY + GAP;
	return { width, height };
}

// The menu is laid out but never painted here: the measurement and the hiding happen within the same frame.
function measureMenu() {
	const wasHidden = menu.hidden;
	menu.hidden = false;
	const rect = menu.getBoundingClientRect();
	menu.hidden = wasHidden;

	if (rect.width <= 0 || rect.height <= 0) return false;
	const width = Math.ceil(rect.left + rect.width + 8);
	const height = Math.ceil(rect.top + rect.height + 8);
	const changed = width != menuWidth || height != menuHeight;
	menuWidth = width;
	menuHeight = height;
	return changed;
}

async function resize() {
	const size = gridSize();
	grid.style.transform = `scale(${config.zoom})`;

	const width = Math.max(size.width * config.zoom, menuWidth);
	const height = Math.max(size.height * config.zoom + HANDLE, menuHeight);
	try {
		await deck.setSize(new windows.LogicalSize(Math.min(width, screen.availWidth), Math.min(height, screen.availHeight)));
	} catch {}
	await refreshGeometry();
	scheduleRegion();
}

// Where the window should be when it is shown, according to the placement setting.
async function place() {
	try {
		if (config.placement == "system") return;

		if (config.placement == "last" && config.last_position) {
			const [x, y] = config.last_position;
			if (await windows.monitorFromPoint(x, y)) return await deck.setPosition(new windows.PhysicalPosition(x, y));
		}

		// Not every window system tells a window where the cursor is; Wayland does not, and asking there fails rather
		// than answering, so the deck goes to the middle of the monitor it is on instead of onto the cursor.
		const cursor = await windows.cursorPosition().catch(() => null);
		const cursorMonitor = cursor ? await windows.monitorFromPoint(cursor.x, cursor.y) : null;
		const monitor = cursorMonitor ?? (await windows.currentMonitor());
		const size = await deck.innerSize();

		const anchor = cursorMonitor
			? cursor
			: monitor
				? { x: monitor.position.x + monitor.size.width / 2, y: monitor.position.y + monitor.size.height / 2 }
				: cursor;
		// With neither a cursor nor a monitor to go by there is nowhere to put the window but where it already is.
		if (!anchor) return;

		// The window is padded out to fit the menu, so the grid is centred rather than the window.
		const bounds = gridSize();
		let offsetX = ((bounds.width * config.zoom) / 2) * windowScale;
		let offsetY = (HANDLE + (bounds.height * config.zoom) / 2) * windowScale;

		if (config.placement == "cursor_key" && config.last_key) {
			const key = document.querySelector(
				`.key[data-controller="${CSS.escape(config.last_key.split(".")[0])}"][data-position="${CSS.escape(config.last_key.split(".")[1])}"]`,
			);
			if (key) {
				const rect = key.getBoundingClientRect();
				offsetX = (rect.left + rect.width / 2) * windowScale;
				offsetY = (rect.top + rect.height / 2) * windowScale;
			}
		}

		let x = Math.round(anchor.x - offsetX);
		let y = Math.round(anchor.y - offsetY);
		if (monitor) {
			x = Math.max(Math.min(x, monitor.position.x + monitor.size.width - size.width), monitor.position.x);
			y = Math.max(Math.min(y, monitor.position.y + monitor.size.height - size.height), monitor.position.y);
		}
		await deck.setPosition(new windows.PhysicalPosition(x, y));
	} catch (error) {
		invoke("log", { message: `Failed to position the deck window: ${error}` });
	} finally {
		await refreshGeometry();
	}
}

async function reveal(shot) {
	oneShot = shot;
	closeMenu();
	await resize();
	await place();
	try {
		await deck.show();
		// Only one shot mode takes the focus, since it is dismissed with Escape; the deck is otherwise no more focusable
		// than a physical one, so that pressing a key leaves the focus with whatever the user is working in.
		if (oneShot) await deck.setFocus();
	} catch {}
}

async function putAway() {
	oneShot = false;
	closeMenu();
	invoke("hide_deck");
}

// Only the handle, the menu and the keys catch the cursor; everything else belongs to whatever is behind the window.
// Where the platform can shape a window's input region (Windows) the system does the hit testing, and where it cannot
// the cursor is polled and the window is made solid whenever the cursor is over something visible.
// Which of the two applies is known from the snapshot, before either is used, and only one of them ever runs.
let regionSupported = false;
let regionBusy = false;
let regionDirty = false;
let lastRects = "";

function solidRects() {
	const rects = [];
	for (const element of document.querySelectorAll("[data-solid], .key")) {
		if (element.hidden || element.offsetParent == null || getComputedStyle(element).visibility == "hidden") continue;
		const rect = element.getBoundingClientRect();
		if (rect.width <= 0 || rect.height <= 0) continue;

		// The computed radius is the one before the zoom is applied, and a fully round shape is half of the shorter side.
		const style = getComputedStyle(element);
		const layoutWidth = element.offsetWidth || rect.width;
		const scale = rect.width / layoutWidth;
		const radius = Math.min((parseFloat(style.borderTopLeftRadius) || 0) * scale, Math.min(rect.width, rect.height) / 2);

		rects.push({
			x: Math.floor(rect.left * windowScale),
			y: Math.floor(rect.top * windowScale),
			width: Math.ceil(rect.width * windowScale),
			height: Math.ceil(rect.height * windowScale),
			radius: Math.round(radius * windowScale),
		});
	}
	return rects;
}

function updateRegion() {
	if (!regionSupported) return;
	// A region update is in flight; note that another one is due once it finishes.
	if (regionBusy) {
		regionDirty = true;
		return;
	}

	// The flag is raised before the work starts rather than after, because the work below can finish synchronously,
	// and lowering a flag that had not been raised yet would leave it raised forever.
	regionBusy = true;
	(async () => {
		try {
			const rects = JSON.stringify(solidRects());
			// Reshaping the window redraws it, so don't do it when nothing about the layout actually moved.
			if (rects == lastRects) return;
			lastRects = rects;

			await invoke("set_hit_region", { rects: JSON.parse(rects) });
		} catch (error) {
			// The window has no visible console, so failures go to the log OpenDeck keeps for this plugin.
			invoke("log", { message: `Failed to shape the deck window: ${error}` });
		} finally {
			regionBusy = false;
			if (regionDirty) {
				regionDirty = false;
				updateRegion();
			}
		}
	})();
}

// Anything that changes what the window draws changes which parts of it should be clickable: opening the menu, hiding
// empty keys, a new key image, a different zoom. Rather than remembering to ask for an update at each of those points,
// the document is watched for changes and the region is updated once per frame after them.
let regionFrame = null;
function scheduleRegion() {
	if (regionFrame != null) return;
	regionFrame = requestAnimationFrame(() => {
		regionFrame = null;
		updateRegion();
	});
}

new MutationObserver(scheduleRegion).observe(document.documentElement, {
	subtree: true,
	childList: true,
	attributes: true,
	attributeFilter: ["hidden", "class", "style", "src"],
});

let ignoringCursor = false;
async function setIgnoreCursor(ignore) {
	if (ignore == ignoringCursor) return;
	ignoringCursor = ignore;
	try {
		await deck.setIgnoreCursorEvents(ignore);
	} catch {}
}

// Becoming solid is immediate so that clicks are never missed; going back to ignoring the cursor waits for the cursor to
// stay over transparent parts, so sweeping across the gaps between keys does not flip the window's style back and forth.
const TRANSPARENT_TICKS = 2;
const CURSOR_TOLERANCE = 64;
let transparentTicks = 0;
let lastPointer = null;
let cursorInterval = null;

async function updateCursorPassthrough() {
	try {
		const cursor = await windows.cursorPosition();
		// The polling may have stopped while this was waiting, and a late answer must not make the window ignore the cursor
		// with nothing left running to undo it.
		if (cursorInterval == null) return;
		const x = (cursor.x - windowPosition.x) / windowScale;
		const y = (cursor.y - windowPosition.y) / windowScale;

		// Where the polled position disagrees with the mouse events this page receives, the window system does not report a
		// usable cursor position, and the window stays solid rather than becoming impossible to click.
		if (
			lastPointer &&
			performance.now() - lastPointer.at < 500 &&
			(Math.abs(x - lastPointer.x) > CURSOR_TOLERANCE || Math.abs(y - lastPointer.y) > CURSOR_TOLERANCE)
		) {
			console.warn("The cursor position reported by the window system is unusable; the deck window will not let clicks through.");
			clearInterval(cursorInterval);
			cursorInterval = null;
			await setIgnoreCursor(false);
			return;
		}

		const element = document.elementFromPoint(x, y);
		const solid = !!element && (element.classList.contains("key") || !!element.closest("[data-solid]"));

		if (solid) {
			transparentTicks = 0;
			await setIgnoreCursor(false);
		} else if (++transparentTicks >= TRANSPARENT_TICKS) {
			await setIgnoreCursor(true);
		}
	} catch {}
}

// --- the handle and its menu ----------------------------------------------------------------------------------------

function closeMenu() {
	menu.hidden = true;
	scheduleRegion();
}

function openMenu() {
	// The menu is used with the keyboard as well as the mouse, and closes when the window loses the focus, so this is
	// the one part of the deck that takes it.
	invoke("take_focus");
	menu.hidden = false;
	hideEmptyTick.classList.toggle("on", config.hide_empty);
	// The window must be large enough to hold the menu, or the part of it that sticks out is clipped away.
	if (measureMenu()) resize();
	menu.hidden = false;
	scheduleRegion();
	menu.querySelector("button")?.focus();
}

handle.addEventListener("mousedown", (event) => {
	if (event.button != 0) return;
	closeMenu();
	deck.startDragging();
});
handle.addEventListener("contextmenu", (event) => {
	event.preventDefault();
	event.stopPropagation();
	if (menu.hidden) openMenu();
	else closeMenu();
});
handle.addEventListener("keydown", (event) => {
	if (event.key == "Enter" || event.key == " ") {
		event.preventDefault();
		if (menu.hidden) openMenu();
		else closeMenu();
	}
});

document.addEventListener("click", (event) => {
	if (!menu.contains(event.target)) closeMenu();
});
document.addEventListener("contextmenu", (event) => event.preventDefault());
document.addEventListener("pointermove", (event) => (lastPointer = { x: event.clientX, y: event.clientY, at: performance.now() }));

// --- configuration --------------------------------------------------------------------------------------------------

async function saveConfig() {
	await invoke("set_config", { config });
}

async function setZoom(zoom) {
	config.zoom = Math.min(Math.max(Math.round(zoom / 0.25) * 0.25, 0.5), 3);
	await resize();
	await saveConfig();
}

document.getElementById("menu-settings").addEventListener("click", () => {
	closeMenu();
	invoke("open_settings");
});
document.getElementById("menu-hide-empty").addEventListener("click", async () => {
	config.hide_empty = !config.hide_empty;
	hideEmptyTick.classList.toggle("on", config.hide_empty);
	applyImages();
	await saveConfig();
});
document.getElementById("menu-zoom-in").addEventListener("click", () => setZoom(config.zoom + 0.25));
document.getElementById("menu-zoom-out").addEventListener("click", () => setZoom(config.zoom - 0.25));
document.getElementById("menu-zoom-reset").addEventListener("click", () => setZoom(1));
document.getElementById("menu-minimize").addEventListener("click", putAway);
document.getElementById("menu-exit").addEventListener("click", () => invoke("exit_applet"));

document.addEventListener("keydown", (event) => {
	if (event.key == "Escape") {
		if (!menu.hidden) return closeMenu();
		if (oneShot) putAway();
		return;
	}
	if (!event.ctrlKey && !event.metaKey) return;
	if (event.key == "+" || event.key == "=") setZoom(config.zoom + 0.25);
	else if (event.key == "-" || event.key == "_") setZoom(config.zoom - 0.25);
	else if (event.key == "0") setZoom(1);
	else return;
	event.preventDefault();
});

// --- events from the applet -----------------------------------------------------------------------------------------

listen("image", ({ payload }) => {
	if (payload.image) images[payload.key] = payload.image;
	else delete images[payload.key];
	applyImages();
});

listen("images", () => {
	images = {};
	applyImages();
});

listen("config", async ({ payload }) => {
	const resized = payload.rows != config.rows || payload.columns != config.columns || payload.encoders != config.encoders;
	config = payload;
	hideEmptyTick.classList.toggle("on", config.hide_empty);
	if (resized) buildGrid();
	else applyImages();
	await resize();
});

listen("shown", ({ payload }) => reveal(!!payload));

let rememberPosition = null;
deck.onMoved(({ payload }) => {
	windowPosition = payload;
	clearTimeout(rememberPosition);
	rememberPosition = setTimeout(() => invoke("remember", { position: [payload.x, payload.y], key: null }), 500);
});
deck.onResized(refreshGeometry);
deck.onScaleChanged(({ payload }) => (windowScale = payload.scaleFactor));
deck.onFocusChanged(({ payload }) => {
	if (!payload) closeMenu();
});

(async () => {
	const snapshot = await invoke("get_snapshot");
	config = snapshot.config;
	images = snapshot.images;
	oneShot = snapshot.one_shot;
	regionSupported = snapshot.hit_region_supported;
	if (!regionSupported) cursorInterval = setInterval(updateCursorPassthrough, 50);

	await refreshGeometry();
	buildGrid();
	measureMenu();

	// OpenDeck starts this applet whenever it starts itself, which is nobody asking to see a deck, so the window stays
	// hidden until the tray icon or a shortcut asks for it. It is sized anyway, so that it is ready when that happens.
	if (snapshot.start_hidden) {
		await resize();
	} else {
		await reveal(oneShot);
	}
})();
