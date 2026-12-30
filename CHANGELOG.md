# Changelog

## 0.2.0-beta.22
- When you skip to the next or previous track, the play button no longer blinks as paused while the next one loads.
- A finished task's card waits while the pointer is on it, so a click on **Dismiss** no longer lands on the card behind it.
- A sleep timer keeps running if File Explorer restarts and the widget has to start again with it.
- In **On screen** mode, a full-screen video or game on another monitor no longer hides the widget.
- Tapping a touchpad outside the panel closes it every time.
- Quick clicks on the buttons no longer queue up one after another.
- The seek bar, volume bar and panel outline are visible in Windows high-contrast themes.
- A program that starts slowly gets its icon a little later instead of never.
- Turning Windows animation effects on or off no longer leaves the widget's shape out of step until a restart.
- Sites installed as apps from Chrome or Edge, such as YouTube Music, show their own name and icon, and their volume and close buttons work.
- Apps that draw their window with Microsoft's WebView2 show their own name and icon instead of "msedgewebview2", and changing their volume no longer changes every other app of that kind.
- The close button no longer runs off the panel when the app has a long name, and the hint after hiding an app isn't cut off.
- Live radio that reports the time of day as its position no longer shows hundreds of thousands of hours.
- Browser extension 0.1.14, which reaches you when the extension itself is updated:
  - The title and album cover no longer blink out between tracks on YouTube, SoundCloud and similar sites.
  - A YouTube live stream no longer looks like a video that is many hours long.
  - A video that the site removed from the page no longer keeps its card or starts playing out of sight.
  - Album covers made by the page itself are shown, and a cover that failed to load is tried again.
  - More embedded players are recognized, and paused tabs keep their cards when the browser puts the extension to sleep.
  - A tab you muted or turned down to 0% keeps its card when you move to another site and back, so you can always turn the sound on again.
  - Pages that make sound with Web Audio get a card even if they also hold a silent video, such as many browser games.
  - Turning off or removing the extension returns tabs to their own volume after about 20 seconds.
  - It tries to reach the app less often when the app isn't running.

## 0.2.0-beta.21
- You can open the settings from the widget. When nothing is playing, right-click it. When cards are showing, right-click to open the list and click the gear in the corner. The tray icon still works as before.
- If the card on screen is paused and you start playing something else, the widget switches to it. It doesn't if you chose **Stay on the current card** in the menu.
- The card no longer changes while you're using the panel or the pointer is on the widget. It could change just before a click, so you might have cancelled a copy by mistake.
- Programs that list a short decorative video as media, such as the Riot Client, no longer get a card unless something actually plays.
- Apps installed in Program Files now show their own icon and can be closed from the panel when they show progress in the taskbar.
- A task that doesn't say how far along it is shows "In progress" instead of 0%.
- When a copy finishes while you're looking at another card, its edge flashes.
- Apps are recognized by their exact names, so an app with a similar name no longer gets another app's name or button.
- If the app has closed, the browser extension no longer hands tab titles to another program that happens to use the same local port.

## 0.2.0-beta.20
- The widget tells you when a new version is out. Click **Update** and the app downloads it from GitHub, installs it and starts again. Nothing is downloaded or installed until you click. To check, the app now contacts GitHub shortly after starting and once a day. Turn off **Tell me about new versions** in the menu to stop that.
- Browser extension 0.1.13 tells the app only which website a tab is on (such as example.com). Earlier versions sent the full address of the page, although the app only used the website.
- Hovering a thumbnail on YouTube no longer puts its preview in the widget, and a video you paused in the mini player keeps its own title and buttons. This part needs browser extension 0.1.12 or later.

## 0.2.0-beta.19
- **About** in the menu now has links to support the project on GitHub Sponsors and Buy Me a Coffee. They only open in your browser when you click them.

## 0.2.0-beta.18
- After the PC wakes from sleep, the elapsed time no longer jumps ahead by the time it slept.
- Opening the panel or the list again just as it closes no longer leaves it hidden now and then.
- Browser extension 0.1.11: paused downloads no longer count as in progress. This part reaches you when the extension itself is updated.

## 0.2.0-beta.17
- Long titles no longer stay blank now and then after you switch cards. The site or artist line was there, but the title line was empty until it was drawn again.

## 0.2.0-beta.16
- The tray icon is added again if File Explorer was too busy to take it, for example right after you sign in. Without the icon there was no way to open the menu.
- App icons and album covers sent while the widget is still loading are no longer lost.
- Turning Windows animation effects on or off applies right away, without restarting the app.

## 0.2.0-beta.15
- Closing a tab from the panel only closes a tab whose title or channel matches. If the app can't tell which tab it is, it says so and closes nothing.
- The sleep timer asks again for a few seconds if an app doesn't accept the pause, for example between two songs.
- Large album covers (over 4 MB) are shown, scaled down, instead of being left out.
- Live streams that report a made-up length no longer show an absurd remaining time.
- An app that is slow to hand over its cover no longer loses its card.
- Pressing the right or middle mouse button in another window and releasing it over the pill no longer leaves that button stuck there.
- Only the left mouse button moves the seek bar.
- Starting the app again right after quitting it no longer does nothing.
- Browser extension 0.1.10: tabs you turned down return to their own volume when the app quits or you stop sending. Cards no longer disappear after going back to a page, and a video that is seeking or loading still counts as playing. This part reaches you when the extension itself is updated.

## 0.2.0-beta.14
- The seek bar no longer freezes until the next track if seeking becomes unavailable while you drag it, for example when an ad starts.
- Changing the volume of an app with several audio outputs no longer reports a failure when only one of them is gone.
- A private-window video longer than an hour, played with the extension connected, no longer makes its card come and go.
- If a message to the browser extension is cut off halfway, the app drops the connection so the extension can connect again.
- App and browser icons no longer go missing now and then because Windows was still loading them.
- App names no longer keep ".EXE" at the end when the file name is in capitals.
- The app asks Windows for the media list again if the list stops working.
- Browser extension 0.1.9: updating the extension no longer makes the volume of open tabs jump back and forth, and tabs keep the volume you set. This part reaches you when the extension itself is updated.

## 0.2.0-beta.13
- Installing the extension is now one button. Chrome, Edge and other Chromium browsers open its Chrome Web Store page. Firefox and Zen install a copy signed by Mozilla that comes with the app, and keep it after a restart.
- If the store page isn't available yet, the steps for loading the extension by hand are one click away in the same window.
- The app accepts the extension installed from the Chrome Web Store.

## 0.2.0-beta.12
- "Connect a browser extension…" now opens a window that lists the browsers on your PC, shows whether each one is connected, and walks you through installing the extension for that browser.
- The app now registers itself with your browsers when it starts, so an installed extension connects without opening the menu first.
- The browser extension (0.1.8) now opens a page that shows what it sends to the app. In Chrome, Edge and other Chromium browsers it sends nothing until you agree there. If you already use the extension, you will be asked once after the update.
- Click the extension's icon to open that page again, to stop sending, or to allow download progress.
- The extension has its own icon.

## 0.2.0-beta.11
- With the browser extension (0.1.7), Previous and Next now work on YouTube Shorts and on ordinary YouTube videos, not only in playlists. Previous goes back to the video you came from.
- Pausing a Short right after moving to it is no longer ignored.
- Without the extension, Previous and Next are dimmed when the browser can't skip. They used to look available and do nothing.
- Reload the extension in your browser and refresh open YouTube tabs to get these fixes.

## 0.2.0-beta.10
- Installing for the first time now has a "Next" button to start and a "Finish" button to close. Nothing is installed if you cancel on the first page.
- Updates still install right away without asking and start the app again.

## 0.2.0-beta.9
The first version prepared for GitHub.

- Shows music, videos and file copies in one small widget on the Windows taskbar, with controls and per-app volume.
- An optional extension for Chrome, Edge, Firefox and Zen gives every tab its own card and volume.
- Available in English and Korean.
- Earlier test versions are updated in place and keep their settings.
