const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const windows = window.__TAURI__.window;

const deck = windows.getCurrentWindow();

// Layout, in CSS pixels before the zoom is applied.
const KEY = 96;
const GAP = 12;
const PAD = 8;
const HANDLE = 20;
// The menu is drawn inside the window, so the window is never smaller than the menu.
const MENU_WIDTH = 8 + 232 + 8;
const MENU_HEIGHT = 250;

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

	key.addEventListener("mousedown", (event) => {
		if (event.button != 0) return;
		key.classList.add("pressed");
		invoke("press", { controller, position, pressed: true });
	});
	key.addEventListener("mouseup", (event) => {
		if (event.button != 0 || !key.classList.contains("pressed")) return;
		key.classList.remove("pressed");
		invoke("press", { controller, position, pressed: false });
		pressed(controller, position);
	});
	key.addEventListener("mouseleave", () => {
		if (!key.classList.contains("pressed")) return;
		key.classList.remove("pressed");
		invoke("press", { controller, position, pressed: false });
	});
	if (controller == "Encoder") {
		key.addEventListener("wheel", (event) => {
			event.preventDefault();
			invoke("rotate", { position, ticks: event.deltaY > 0 ? -1 : 1 });
		});
	}

	return key;
}

function pressed(controller, position) {
	config.last_key = slotKey(controller, position);
	invoke("remember", { position: null, key: config.last_key });
	if (oneShot) putAway();
}

function applyImages() {
	for (const key of grid.querySelectorAll(".key")) {
		const image = images[slotKey(key.dataset.controller, key.dataset.position)];
		key.src = image || BLANK;
		key.classList.toggle("empty", !image);
		key.classList.toggle("hidden", !image && config.hide_empty);
	}
	updateRegion();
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

async function resize() {
	const size = gridSize();
	grid.style.transform = `scale(${config.zoom})`;

	const width = Math.max(size.width * config.zoom, MENU_WIDTH);
	const height = Math.max(size.height * config.zoom + HANDLE, MENU_HEIGHT);
	try {
		await deck.setSize(new windows.LogicalSize(Math.min(width, screen.availWidth), Math.min(height, screen.availHeight)));
	} catch {}
	await refreshGeometry();
	updateRegion();
}

// Where the window should be when it is shown, according to the placement setting.
async function place() {
	try {
		if (config.placement == "system") return;

		if (config.placement == "last" && config.last_position) {
			const [x, y] = config.last_position;
			if (await windows.monitorFromPoint(x, y)) return await deck.setPosition(new windows.PhysicalPosition(x, y));
		}

		const cursor = await windows.cursorPosition();
		const cursorMonitor = await windows.monitorFromPoint(cursor.x, cursor.y);
		const monitor = cursorMonitor ?? (await windows.currentMonitor());
		const size = await deck.innerSize();

		// Not every window system reports a usable cursor position (Wayland does not); centre on the monitor when it is unusable.
		const anchor = cursorMonitor || !monitor ? cursor : { x: monitor.position.x + monitor.size.width / 2, y: monitor.position.y + monitor.size.height / 2 };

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
		console.error("Failed to position the deck window:", error);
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
		await deck.setFocus();
	} catch {}
}

async function putAway() {
	oneShot = false;
	closeMenu();
	invoke("minimize_deck");
}

// Only the handle, the menu and the keys catch the cursor; everything else belongs to whatever is behind the window.
// Where the platform can shape a window's input region (Windows) the system does the hit testing, and where it cannot
// the cursor is polled and the window is made solid whenever the cursor is over something visible.
let regionSupported = null;
let regionUpdate = null;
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
	if (regionSupported === false) return;
	if (regionUpdate) {
		regionDirty = true;
		return;
	}
	regionUpdate = (async () => {
		try {
			const rects = JSON.stringify(solidRects());
			// Reshaping the window redraws it, so don't do it when nothing about the layout actually moved.
			if (rects == lastRects) return;
			lastRects = rects;

			const supported = await invoke("set_hit_region", { rects: JSON.parse(rects) });
			if (regionSupported === null) {
				regionSupported = supported;
				if (supported) {
					clearInterval(cursorInterval);
					await setIgnoreCursor(false);
				}
			}
		} catch {
		} finally {
			regionUpdate = null;
			if (regionDirty) {
				regionDirty = false;
				updateRegion();
			}
		}
	})();
}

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

async function updateCursorPassthrough() {
	if (regionSupported) return;
	try {
		const cursor = await windows.cursorPosition();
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

const cursorInterval = setInterval(updateCursorPassthrough, 50);

// --- the handle and its menu ----------------------------------------------------------------------------------------

function closeMenu() {
	menu.hidden = true;
	updateRegion();
}

function openMenu() {
	menu.hidden = false;
	hideEmptyTick.classList.toggle("on", config.hide_empty);
	updateRegion();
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
	if (!snapshot.hit_region_supported) regionSupported = false;

	await refreshGeometry();
	buildGrid();
	await reveal(oneShot);
})();
