/// <reference lib="deno.ns" />
// deno-lint-ignore-file no-import-prefix

// Build the plugin for this machine, install it into the local OpenDeck's plugins folder, and have OpenDeck reload it:
// the OpenDeck counterpart of `streamdeck link` and `streamdeck restart`.
//
//   deno task dev              release build into OpenDeck's config folder
//   deno task dev --debug      debug build, which compiles faster
//   deno task dev --flatpak    into the OpenDeck Flatpak's config folder (Linux)
//   deno task dev --no-reload  install only

import { copy } from "jsr:@std/fs@^1.0";
import { join } from "jsr:@std/path@^1.0";

const UUID = "com.zorntaov.virtualdeck.sdPlugin";
const FLATPAK = "me.amankhanna.opendeck";

const args = new Set(Deno.args);
for (const arg of args) {
	if (!["--debug", "--flatpak", "--no-reload"].includes(arg)) {
		console.error(`unknown option ${arg}; options are --debug, --flatpak and --no-reload`);
		Deno.exit(1);
	}
}
const profile = args.has("--debug") ? "debug" : "release";
const flatpak = args.has("--flatpak");
const windows = Deno.build.os === "windows";

async function run(command: string, commandArgs: string[], quiet = false): Promise<{ ok: boolean; out: string }> {
	try {
		const output = await new Deno.Command(command, {
			args: commandArgs,
			stdout: quiet ? "piped" : "inherit",
			stderr: quiet ? "piped" : "inherit",
		}).output();
		return { ok: output.success, out: quiet ? new TextDecoder().decode(output.stdout) : "" };
	} catch (error) {
		if (error instanceof Deno.errors.NotFound) return { ok: false, out: "" };
		throw error;
	}
}

function home(): string {
	const dir = Deno.env.get(windows ? "USERPROFILE" : "HOME");
	if (!dir) throw new Error("no home folder in the environment");
	return dir;
}

/** Where OpenDeck keeps its plugins on this machine. */
function pluginsDir(): string {
	if (flatpak) return join(home(), ".var", "app", FLATPAK, "config", "opendeck", "plugins");
	switch (Deno.build.os) {
		case "windows":
			return join(Deno.env.get("APPDATA") ?? join(home(), "AppData", "Roaming"), "opendeck", "plugins");
		case "darwin":
			return join(home(), "Library", "Application Support", "opendeck", "plugins");
		default:
			return join(Deno.env.get("XDG_CONFIG_HOME") ?? join(home(), ".config"), "opendeck", "plugins");
	}
}

// The target triple of this machine, which is also how the manifest names the binary to run here.
const host = (await run("rustc", ["-vV"], true)).out.match(/^host: (\S+)$/m)?.[1];
if (!host) throw new Error("could not ask rustc for this machine's target");
const manifest = JSON.parse(await Deno.readTextFile("assets/manifest.json"));
const codePath: string | undefined = manifest.CodePaths?.[host];
if (!codePath) throw new Error(`the manifest has no binary for ${host}`);

const buildArgs = ["build", "--target", host];
if (profile === "release") buildArgs.push("--release");
if (!(await run("cargo", buildArgs)).ok) Deno.exit(1);

const binaryName = "opendeck-virtualdeck" + (windows ? ".exe" : "");
const built = join("target", host, profile, binaryName);
const dest = join(pluginsDir(), UUID);

// Windows will not replace a running executable, so the deck is stopped first. Elsewhere the old file is unlinked and
// the running deck keeps it until the reload below replaces it.
if (windows) await run("taskkill", ["/F", "/IM", binaryName], true);

// taskkill returns before Windows lets go of the stopped executable, so removing it is retried for a few seconds.
for (let attempt = 1;; attempt++) {
	try {
		await Deno.remove(dest, { recursive: true });
		break;
	} catch (error) {
		if (error instanceof Deno.errors.NotFound) break;
		if (!(error instanceof Deno.errors.PermissionDenied) || attempt === 25) throw error;
		await new Promise((resolve) => setTimeout(resolve, 200));
	}
}
await Deno.mkdir(pluginsDir(), { recursive: true });
await copy("assets", dest);
await Deno.mkdir(join(dest, codePath, ".."), { recursive: true });
await Deno.copyFile(built, join(dest, codePath));
if (!windows) await Deno.chmod(join(dest, codePath), 0o755);
console.log(`installed the ${profile} build into ${dest}`);

if (args.has("--no-reload")) Deno.exit(0);

async function openDeckRunning(): Promise<boolean> {
	if (windows) return (await run("tasklist", ["/FI", "IMAGENAME eq opendeck.exe", "/NH"], true)).out.includes("opendeck.exe");
	return (await run("pgrep", ["-x", "opendeck"], true)).ok;
}

if (!(await openDeckRunning())) {
	console.log("OpenDeck is not running, so there is nothing to reload; it loads the plugin when it starts");
	Deno.exit(0);
}

// The running OpenDeck hears about the reload from a second instance started with the flag, wherever it is installed.
const reload = ["--reload-plugin", UUID];
const candidates: [string, string[]][] = flatpak
	? [["flatpak", ["run", FLATPAK, ...reload]]]
	: [
		["opendeck", reload],
		...(windows
			? [[join(Deno.env.get("LOCALAPPDATA") ?? "", "OpenDeck", "opendeck.exe"), reload] as [string, string[]]]
			: []),
		...(Deno.build.os === "darwin" ? [["/Applications/OpenDeck.app/Contents/MacOS/opendeck", reload] as [string, string[]]] : []),
	];
for (const [command, commandArgs] of candidates) {
	if ((await run(command, commandArgs)).ok) {
		console.log("asked OpenDeck to reload the plugin");
		Deno.exit(0);
	}
}
console.error("could not find OpenDeck's executable to ask for a reload; restart OpenDeck or reload the plugin by hand");
Deno.exit(1);
