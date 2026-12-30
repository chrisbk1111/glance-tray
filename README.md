# Glance Tray

**English** · [한국어](README.ko.md)

A small widget for the Windows taskbar. It shows what's playing and how your file copies are going, and lets you control both right there.

<img src="docs/images/light.png" width="370" alt="Light mode: the widget in the taskbar with the music panel open above it"> <img src="docs/images/dark.png" width="370" alt="Dark mode: file move progress with Pause and Cancel buttons">

(Light and dark mode. Example screens.)

> **This is a beta.** It was built and tested on a single Windows 11 PC set to Korean. There is code for Windows 10 22H2 and for English Windows, but neither has been tried on a real PC yet.

## What it does
- **Music and video:** Shows Spotify, browsers, video players and anything else Windows recognizes as playing. Play, pause, skip, seek, and change or mute the volume of each app.
- **Copying and moving files:** Shows File Explorer's progress, time left and speed, with Pause, Resume and Cancel. Other programs that show progress on their taskbar button appear as a percentage.
- **One spot for everything:** There is only ever one widget. Scroll over its icon to switch cards, or right-click to see them all.
- **Keeps out of the way:** When it meets app buttons or another program's taskbar display, the widget moves aside or shrinks, and goes back when there's room.
- **Tab by tab (optional):** With the browser extension connected, every tab that plays sound gets its own card and its own volume.

## Install
1. Download `Glance.Tray_…_x64-setup.exe` from [Releases](https://github.com/chrisbk1111/glance-tray/releases) and run it. Click "Next" to install. You don't need administrator rights.
2. The app isn't signed yet, so you may see **"Windows protected your PC"**. Check that the file's SHA-256 matches the one in the release notes, then choose "More info" > "Run anyway". You can get the value in PowerShell with `Get-FileHash filename`.
3. Click "Finish" and the app starts. The widget appears to the left of the system tray (the icons next to the clock). Later, open **Glance Tray** from the Start menu.

**Updates:** When a new version is out, a card appears in the widget. Click **Update** and the app downloads the installer from GitHub, checks it, installs it and starts again. Nothing is downloaded or installed until you click. Versions up to 0.2.0-beta.19 don't have this, so update those once by hand.

If it's already installed, the installer updates it right away without asking and keeps your settings. If you have Taskbar Status (its old name), your settings are moved over and the old app is removed. The installer closes any copy that's running, so there's only ever one widget.

The app draws its interface with Microsoft WebView2. If it's missing or too old, the installer gets it from Microsoft. Windows 11 usually has it already.

## How to use it
| To | Do this |
|---|---|
| Switch cards | Scroll over the icon on the far left |
| Open or close the panel | Click the title |
| Change the volume | Scroll over the title |
| Mute | Middle-click the title |
| See all cards | Right-click the widget |
| Hide an app's cards | Click the crossed-out eye at the bottom of the panel. Bring it back from "Hidden apps" in the menu |
| Set a sleep timer | Choose 15 minutes to 2 hours under "Sleep timer" in the menu. Click the time left in the panel to turn it off |
| Move it | Set Position to "On screen" or "Desktop widget" in the menu, then drag it |
| Change settings or quit | Right-click the icon in the system tray, or right-click the widget and click the gear. When nothing is playing, right-clicking the widget opens the menu directly |

Hiding an app's cards doesn't affect what it plays. When the **sleep timer** runs out, it pauses whatever is playing, once. It leaves hidden apps alone, and it's gone if you restart the widget.

The menu also lets you choose what happens when a new task starts, whether the widget stays when nothing is playing, whether it starts with Windows, whether it tells you about new versions, the language, and whether to keep a troubleshooting log. The language follows Windows by default: Korean on Korean Windows, English everywhere else.

The panel's **Close** button closes that tab or window the normal way, so check for unsaved work first. **Cancel** on a file copy may take effect without asking, and files that were already copied may stay.

## Browser extension (optional)
The app works without it, but then the volume applies to every tab in that browser. Choose **Connect a browser extension…** in the menu to see the browsers on your PC. Pick one and click **Install the extension**. The window also shows whether that browser is connected.

- Tested with Chrome, Edge, Firefox and Zen. Brave, Vivaldi, Opera, Whale, Arc and others are supported in code but haven't been tested.
- Chrome, Edge and other Chromium browsers install it from the [Chrome Web Store](https://chromewebstore.google.com/detail/ffkblppohckobpbckhmldkmknifgalgk). If that page doesn't open, the same window shows how to load the extension by hand.
- Firefox and Zen install a copy signed by Mozilla that comes with the app.
- It asks for access to all sites so it can find the tabs that are playing sound. In Chrome, Edge and other Chromium browsers it sends nothing to the app until you agree on the page that opens after installing.

## Privacy
The full text is in the [privacy policy](PRIVACY.md).

- There is no server, account or analytics. Nothing about what you play or how you use the app is sent to the developer or anyone else. What the extension finds is only passed to the app on this PC.
- Once a day, and shortly after it starts, the app asks GitHub for the list of releases to see if there's a new version. GitHub sees your IP address, as with any download, but the app sends nothing about you, your PC or the version you have. To stop this, turn off **Tell me about new versions** in the menu.
- The extension downloads album art and site icons from the addresses the pages give, so they can be shown. The websites that host those pictures see a normal picture request, without cookies.
- The interface is drawn with Microsoft's WebView2. This app doesn't control what WebView2 itself exchanges with Microsoft.
- To find site names and icons, the app reads the browser's address bar, tab names, history and icon files on this PC. It never changes, stores or sends them.
- The troubleshooting log is off by default. Even when it's on, it doesn't record titles, addresses or file names.

## Known issues
- On Windows in a language other than Korean or English, file copies don't get a Pause button.
- With several monitors, the widget only appears on the main monitor's taskbar.
- If even the narrow widget doesn't fit in the taskbar, it floats just next to the taskbar instead.
- It can't detect things another program draws inside the taskbar without a window (some Windhawk mods), or on a see-through window that covers more than half of the taskbar, so it may overlap them. Try Nudge left / Nudge right or "On screen".
- Windows has no official way to put something like this in the taskbar. An update to Windows may hide the widget or stop it from reading progress.
- A file copy that ends very quickly may disappear without showing "Done".
- On YouTube, Previous and Next work only in playlists unless you connect the extension. With it, a Short can be skipped only while its tab is in view.
- In Firefox and Zen without the extension, heavy pages that never stop changing may use more CPU in the browser.

## If something goes wrong
Turn on **Keep a troubleshooting log** in the menu and make the problem happen again. Then [open an issue](https://github.com/chrisbk1111/glance-tray/issues) with the app version (**About** in the menu), your Windows version, what you were doing, and `taskbar-status.log` from your `%TEMP%` folder.

## Uninstall
Quit the widget, then remove **Glance Tray** in Windows Settings > Apps > Installed apps. Choose the option to delete the application data if you want your settings gone too. Remove the browser extension from the browser itself.

## Build it yourself
You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++".
```
npm install
npm run build
```
The installer ends up in `src-tauri/target/release/bundle/nsis`. `npm test` runs all the tests and also needs Python 3.10 or later and Edge or Chrome.

How everything works, how the code is organized and how to run the tests is described in [the detailed notes](docs/자세한%20안내.md) (in Korean).

## Support the project
Glance Tray is free. If you find it useful, you can support its development.

<a href="https://github.com/sponsors/chrisbk1111"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/sponsor-dark.svg"><img src="docs/images/sponsor-light.svg" height="40" alt="GitHub Sponsors"></picture></a>&nbsp;
<a href="https://buymeacoffee.com/chrisbk"><img src="docs/images/coffee.svg" height="40" alt="Buy Me a Coffee"></a>

## License
[MIT](LICENSE). The third-party code it includes keeps its own licenses, listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). Spotify, YouTube and other names and trademarks belong to their owners, and this program isn't affiliated with them. The album cover and the logo in the picture above also belong to their owners and aren't covered by the MIT license.
