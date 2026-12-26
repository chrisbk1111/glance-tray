# Changelog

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
