# Virtual Deck

An OpenDeck plugin that registers a virtual device and shows it on screen as a frameless, always on top applet, so a
deck can be used without any hardware.

The plugin runs as its own process, as every OpenDeck plugin does, and talks to OpenDeck over the plugin WebSocket:

- it registers a virtual device in the `vd` device namespace, which OpenDeck then shows alongside any hardware, so
  actions are assigned to it in the OpenDeck window as usual;
- OpenDeck renders the keys of that device and sends their images to this plugin, which is what the applet draws;
- clicking a key sends a press back to OpenDeck, which runs the action just as a physical key would.

OpenDeck itself needs no changes: this is a plugin like any other, built and installed on its own.

## The applet

The deck window has no title bar. A small handle sits above the first key:

- **drag** it to move the window;
- **right click** it (or focus it and press Enter) for the menu.

The menu holds the settings window, a toggle to hide keys with no action assigned, the zoom controls
(also `Ctrl +`, `Ctrl -` and `Ctrl 0`), Minimize, and Exit.

Encoders, if the virtual device has any, are drawn below the keypad as a strip like the touchstrip of a Stream Deck+,
one 2:1 segment per encoder, since that is the shape OpenDeck renders their images in and plugins design them for.
The segments stretch to the keypad's width, and when there are too many to fit without shrinking, the strip wraps onto
more rows. Clicking a segment presses its encoder, and the scroll wheel over one turns it.

Clicks only land on the keys, the handle and the menu; anywhere else they pass through to whatever is behind the
window. On Windows the window's input region is shaped to the keys, and on other platforms the window ignores the
cursor while it is over its transparent parts.

Pressing a key does not move the focus either. The window cannot be focused, much as a physical deck cannot be, so an
action that simulates input sends it to the window that is actually in front. The handle's menu is the exception, since
it is used with the keyboard as well as the mouse: opening it takes the focus, and the next key press hands it back
before OpenDeck is told about the press.

The deck never appears on the taskbar. It lives in the system tray (the menu bar on macOS): clicking the tray icon shows
or hides the deck, and its menu also opens the settings or exits. OpenDeck starts the applet whenever it starts itself,
so the deck begins hidden rather than on top of whatever is being done, until a shortcut, the gear, or the tray icon
brings it up.

Closing the window hides it rather than quitting. **Exit** in the handle's menu or the tray menu closes the applet: its
windows go away and OpenDeck loses the virtual device, but the plugin itself keeps running, with its tray icon, so that
it can be opened again. The plugin quits on its own when OpenDeck does, or when the computer shuts down or signs out.

To open it again, click the tray icon, press the gear beside Virtual Deck in OpenDeck's plugin manager, or use the
shortcut that shows the deck. The gear opens the applet if it is closed and then shows the settings window.

## Settings

The settings window is opened from the handle menu and holds:

- the size of the virtual device (rows, columns and encoders), which registers the device again when it changes;
- where the deck window appears when it is shown: centred on the cursor, with the last pressed key under the cursor,
  where it was last, or wherever the system puts it;
- the zoom and whether empty keys are hidden;
- an optional background behind the keys, like the body of a physical deck: a colour, an image over it, and an opacity
  for both. The image is read from wherever it was chosen each time the deck loads it, rather than copied; if the file
  is missing or unreadable, a warning goes to the plugin's log and the colour is shown on its own. Turning the
  background off and on again reads the file anew. While the background is on, clicks between the keys land on the
  deck instead of passing through to what is behind it;
- two global shortcuts: one that shows or hides the deck, and one that shows it until a key or Escape is pressed.

One shot mode is the one mode that takes the focus, because Escape dismisses it. A key or encoder pressed in it is
reported to OpenDeck only once the deck has gone away and the focus is back where it was. Turning an encoder is not a
press: it is reported as it happens and leaves the deck where it is.

Settings are stored as this plugin's global settings in OpenDeck, so they follow the plugin rather than the machine.

The settings window is also what the gear beside this plugin in OpenDeck's plugin manager opens; that gear appears
because the manifest declares `HasSettingsInterface`, and OpenDeck then sends the plugin a `showSettingsInterface`
event when it is pressed.

## Installing

Every tagged version is packaged by CI into `com.zorntaov.virtualdeck.sdPlugin.zip` on the
[releases page](https://github.com/ZornTaov/Virtual-OpenDeck-Plugin/releases), holding the applet built for Windows,
macOS (Intel and Apple silicon) and Linux (x86_64 and arm64). Give that zip to OpenDeck under **Plugins**, with the
button for installing a plugin from a file, and it picks the binary for the machine it is running on.

Building it is only necessary to change it.

## Building

Building needs Rust and Deno, and on Linux the development packages a webview needs, which
[`.github/workflows/build.yml`](.github/workflows/build.yml) lists.

While working on the plugin, build it into the OpenDeck on the same machine with:

```sh
deno task dev               # release build
deno task dev --debug       # debug build, which compiles faster
deno task dev --flatpak     # into the OpenDeck Flatpak (Linux)
deno task dev --no-reload   # install without reloading
```

This builds for the machine's own target, replaces `com.zorntaov.virtualdeck.sdPlugin` in the `plugins` directory of
OpenDeck's configuration (`%APPDATA%\opendeck`, `~/.config/opendeck`, or `~/Library/Application Support/opendeck`)
with the manifest, the icons and the new binary, and then has a running OpenDeck reload the plugin with
`opendeck --reload-plugin com.zorntaov.virtualdeck.sdPlugin`. On Windows the running deck is stopped first, since an
executable in use cannot be replaced.

A plugin folder of its own, for a given target, comes from:

```sh
deno run -A build.ts <output directory> <target triple>
```

That folder is the plugin as OpenDeck wants it: the manifest and icons beside a folder per target triple holding the
binary. Installing it means putting that folder, named `com.zorntaov.virtualdeck.sdPlugin`, in OpenDeck's `plugins`
directory, or handing a zip of it to OpenDeck's plugin installer.

Only one target can be built per machine, so the package holding all of them is assembled by CI: tagging a commit
`v<the manifest version>` builds every target, merges them into one plugin folder, and attaches the zip of it to the
release for that tag.

The applet is a Tauri application, so its frontend (`ui/`) is embedded into the binary at compile time and the usual
webview runtime for the platform is required: WebView2 on Windows, WebKitGTK on Linux, WKWebView on macOS.

`Version` in the manifest goes up with each release. It has three numbers: OpenDeck reads versions as semantic
versions, so a fourth build number (`0.1.0.1`) is not one it can compare.

The OpenAction protocol is spoken directly rather than through the `openaction` crate, because this plugin needs the
`showSettingsInterface` event, which the crate does not know about and drops along with everything else it does not
recognise.

## Platform notes

Every platform OpenDeck runs on runs this, and what differs between them is what each lets a window do.

**Windows.** The keys, the handle and the menu become the window's input region, corners and all, so the system itself
decides what the window receives. The window is unfocusable, and when it has taken the focus for its menu it hands it
back to exactly the window that had it before.

**Linux.** The keys become the window's input shape, which GTK applies on X11 and Wayland alike. A shape is made of
rectangles, so the corners of round keys catch the cursor where they would not on Windows; everything between the keys,
which is what matters, still belongs to whatever is behind the window. Nothing can hand the focus to a particular
window, so after the menu has been used the next press waits for the focus to move on its own, up to half a second.
Transparency needs a running compositor. Wayland has no way for a window to ask to be kept on top, to be given a global
shortcut, or to be told where the cursor is, so none of those work in a Wayland session: the deck sits in the normal
stacking order, its shortcuts do nothing, and it opens in the middle of the monitor rather than under the cursor.

**macOS.** Nothing can shape what a window receives, so the window ignores the cursor as a whole whenever the cursor is
over its transparent parts, which is what the deck falls back to there. Transparency uses private APIs kept behind
Tauri's `macos-private-api` feature; that rules out the App Store, which is no loss for a plugin. macOS also makes an
application active when a window of it is clicked, whatever that window can do with the keyboard, and simulated input
goes to the active application, so the applet gives up being active rather than handing the focus to a window.

Only Windows has been used by hand. Every commit is built for all five targets the manifest declares — see
[`.github/workflows/build.yml`](.github/workflows/build.yml) — and the differences above are handled where they are
known, but nobody has yet sat in front of this deck on a Mac or a Linux desktop.
