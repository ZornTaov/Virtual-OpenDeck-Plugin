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

Encoders, if the virtual device has any, are drawn as round keys below the keypad. Clicking one presses it, and the
scroll wheel over one turns it.

Clicks only land on the keys, the handle and the menu; anywhere else they pass through to whatever is behind the
window. On Windows the window's input region is shaped to the keys, and on other platforms the window ignores the
cursor while it is over its transparent parts.

Pressing a key does not move the focus either. The window cannot be focused, much as a physical deck cannot be, so an
action that simulates input sends it to the window that is actually in front. The handle's menu is the exception, since
it is used with the keyboard as well as the mouse: opening it takes the focus, and the next key press hands it back
before OpenDeck is told about the press.

Closing the window minimizes it rather than quitting, so it can be brought back from the taskbar. **Exit** in the menu
closes the applet: its windows go away and OpenDeck loses the virtual device, but the plugin itself keeps running so
that it can be opened again.

To open it again, press the gear beside Virtual Deck in OpenDeck's plugin manager, or use the shortcut that shows the
deck. The gear opens the applet if it is closed and then shows the settings window.

## Settings

The settings window is opened from the handle menu and holds:

- the size of the virtual device (rows, columns and encoders), which registers the device again when it changes;
- where the deck window appears when it is shown: centred on the cursor, with the last pressed key under the cursor,
  where it was last, or wherever the system puts it;
- the zoom and whether empty keys are hidden;
- two global shortcuts: one that shows or hides the deck, and one that shows it until a key or Escape is pressed.

One shot mode is the one mode that takes the focus, because Escape dismisses it. A key or encoder pressed in it is
reported to OpenDeck only once the deck has gone away and the focus is back where it was. Turning an encoder is not a
press: it is reported as it happens and leaves the deck where it is.

Settings are stored as this plugin's global settings in OpenDeck, so they follow the plugin rather than the machine.

The settings window is also what the gear beside this plugin in OpenDeck's plugin manager opens; that gear appears
because the manifest declares `HasSettingsInterface`, and OpenDeck then sends the plugin a `showSettingsInterface`
event when it is pressed.

## Building

The plugin builds like OpenDeck's starter pack, into a folder OpenDeck can load:

```sh
deno run -A build.ts <output directory> <target triple>
```

That folder is the plugin as OpenDeck wants it: the manifest and icons beside a folder per target triple holding the
binary. Installing it means putting that folder, named `com.zorntaov.virtualdeck.sdPlugin`, in the `plugins` directory
of OpenDeck's configuration, or handing a zip of it to OpenDeck's plugin installer.

The applet is a Tauri application, so its frontend (`ui/`) is embedded into the binary at compile time and the usual
webview runtime for the platform is required: WebView2 on Windows, WebKitGTK on Linux, WKWebView on macOS.

OpenDeck replaces an installed plugin with a newly given one only when the new version is the newer of the two, so the
last number of `Version` in the manifest is the build number and goes up with every change to the plugin. Leaving it
alone means OpenDeck keeps running the copy it installed earlier, however often the plugin is rebuilt, until that copy
is deleted from its plugins directory by hand. A build number cannot be a fourth number (`0.1.0.1` is not a version
OpenDeck can read, and it gives up on a plugin whose version it cannot read) nor build metadata (`0.1.0+2`, which
versions are defined to be equal regardless of).

The OpenAction protocol is spoken directly rather than through the `openaction` crate, because this plugin needs the
`showSettingsInterface` event, which the crate does not know about and drops along with everything else it does not
recognise.

## Platform notes

- Window shaping is Windows only; elsewhere the window falls back to ignoring the cursor as a whole, which needs a
  cursor position from the window system. Wayland does not report one, so there the window stays solid and clicks do
  not pass through it.
- Global shortcuts are unavailable on Wayland, and transparency on Linux needs a running compositor.
- Handing the focus back to the window that had it is Windows only. Elsewhere a press waits up to half a second for the
  focus to move on its own, which only matters after the handle's menu has been used, since nothing else about the deck
  takes the focus in the first place.
