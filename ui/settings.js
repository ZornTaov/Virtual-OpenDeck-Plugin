const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const settingsWindow = window.__TAURI__.window.getCurrentWindow();

window.addEventListener("error", (event) => invoke("log", { message: `settings page error: ${event.message} (${event.filename}:${event.lineno})` }));
window.addEventListener("unhandledrejection", (event) => invoke("log", { message: `settings page rejection: ${event.reason}` }));
invoke("log", { message: "settings page loaded" });

let config = null;

const fields = {
	rows: document.getElementById("rows"),
	columns: document.getElementById("columns"),
	encoders: document.getElementById("encoders"),
	placement: document.getElementById("placement"),
	zoom: document.getElementById("zoom"),
	hideEmpty: document.getElementById("hide-empty"),
};
const zoomValue = document.getElementById("zoom-value");
const status = document.getElementById("status");

function show(next) {
	config = next;
	fields.rows.value = config.rows;
	fields.columns.value = config.columns;
	fields.encoders.value = config.encoders;
	fields.placement.value = config.placement;
	fields.zoom.value = config.zoom;
	fields.hideEmpty.checked = config.hide_empty;
	zoomValue.textContent = `${Math.round(config.zoom * 100)}%`;
	showShortcut("toggle_shortcut");
	showShortcut("one_shot_shortcut");
}

let saving = null;
async function save() {
	if (!config) return;
	// Editing while a save is in flight would race it, so saves are queued instead.
	if (saving) return (saving = saving.then(save));
	status.textContent = "Saved";
	saving = invoke("set_config", { config }).finally(() => (saving = null));
	await saving;
}

for (const [name, field] of [
	["rows", fields.rows],
	["columns", fields.columns],
	["encoders", fields.encoders],
]) {
	field.addEventListener("change", () => {
		const value = parseInt(field.value, 10);
		if (Number.isNaN(value)) return;
		config[name] = value;
		save();
	});
}

fields.placement.addEventListener("change", () => {
	config.placement = fields.placement.value;
	save();
});

fields.zoom.addEventListener("input", () => {
	config.zoom = parseFloat(fields.zoom.value);
	zoomValue.textContent = `${Math.round(config.zoom * 100)}%`;
	save();
});

fields.hideEmpty.addEventListener("change", () => {
	config.hide_empty = fields.hideEmpty.checked;
	save();
});

// --- shortcut recording ---------------------------------------------------------------------------------------------

const MODIFIER_CODES = ["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight"];
const shortcutButtons = {
	toggle_shortcut: document.getElementById("toggle-shortcut"),
	one_shot_shortcut: document.getElementById("one-shot-shortcut"),
};

// `CommandOrControl+Shift+KeyD` reads better as `Ctrl + Shift + D`.
function display(shortcut) {
	return shortcut
		.split("+")
		.map((part) => (part == "CommandOrControl" ? "Ctrl" : part.replace(/^(Key|Digit|Numpad|Arrow)/, "")))
		.join(" + ");
}

function showShortcut(name, recording = false) {
	const button = shortcutButtons[name];
	button.classList.toggle("recording", recording);
	button.classList.toggle("unset", !recording && !config[name]);
	button.textContent = recording ? "Press a shortcut…" : config[name] ? display(config[name]) : "None";
}

let recording = null;

function stopRecording() {
	if (!recording) return;
	const name = recording;
	recording = null;
	showShortcut(name);
}

for (const [name, button] of Object.entries(shortcutButtons)) {
	button.addEventListener("click", () => {
		if (recording == name) return stopRecording();
		stopRecording();
		recording = name;
		showShortcut(name, true);
	});
	button.addEventListener("blur", stopRecording);
}

document.getElementById("toggle-shortcut-clear").addEventListener("click", () => {
	config.toggle_shortcut = "";
	showShortcut("toggle_shortcut");
	save();
});
document.getElementById("one-shot-shortcut-clear").addEventListener("click", () => {
	config.one_shot_shortcut = "";
	showShortcut("one_shot_shortcut");
	save();
});

document.addEventListener("keydown", (event) => {
	if (!recording) return;
	event.preventDefault();
	event.stopPropagation();

	if (event.key == "Escape") return stopRecording();
	// Wait for a key to be pressed alongside the modifiers.
	if (MODIFIER_CODES.includes(event.code)) return;

	const parts = [];
	if (event.ctrlKey || event.metaKey) parts.push("CommandOrControl");
	if (event.altKey) parts.push("Alt");
	if (event.shiftKey) parts.push("Shift");
	parts.push(event.code);

	const name = recording;
	config[name] = parts.join("+");
	recording = null;
	showShortcut(name);
	save();
});

document.getElementById("close").addEventListener("click", () => settingsWindow.close());

// The deck window edits the same configuration, so follow along with whatever it changes.
listen("config", ({ payload }) => {
	if (recording) return;
	show(payload);
});

(async () => show(await invoke("get_config")))();
