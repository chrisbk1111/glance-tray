# Privacy policy

[한국어](#개인정보-처리방침)

Last updated: December 30, 2026. This covers the **Glance Tray browser extension** and the **Glance Tray app for Windows** that it works with.

**In short:** the extension tells the Glance Tray app on your own PC which tabs are playing, so the app can show and control them. Nothing is sent to the developer. There is no server, account, analytics or advertising.

## What the extension reads and sends to the app
- For tabs that have played sound: the tab's title, website (such as example.com) and site icon, the title, artist and artwork of what is playing, whether it is playing, its position and length, and the volume. Versions of the extension before 0.1.13 sent the full address of the page instead of only the website.
- Only if you separately allow access to downloads: the combined progress of running downloads. File names and addresses are not included, and neither are downloads in private windows.

In Chrome, Edge and other Chromium browsers, nothing is sent until you choose **Agree and connect** on the page that opens after installing. Click the extension's icon to open that page again and choose **Stop sending** at any time. In Firefox, the browser shows the same information and asks when you install the extension.

## Why
To show one card for each tab, and to play, pause, skip, seek, mute, change the volume of or close that tab when you use the app.

## Where it goes and how long it is kept
- It goes only to the Glance Tray app on the same PC, through the browser's native messaging. It is not sent to the developer or to any other server, and it is not sold or shared with anyone.
- The app keeps it in memory while it runs and does not save it to a file.
- The extension remembers the volume you set for each tab, and when that tab last played sound, until you close the browser. It remembers whether you agreed until you remove the extension.

## Other connections
To show artwork and site icons, the extension may load the picture again from the address given by the website, without cookies. The website that hosts the picture sees a normal picture request.

Versions of the app after 0.2.0-beta.19 ask GitHub for this project's list of releases shortly after starting and then once a day, to tell you about new versions. If you click **Update**, the app downloads the installer from GitHub. GitHub sees your IP address and the app's name, as with any web request. The app does not send who you are, which version you have, or anything about what you play. To stop these requests, turn off **Tell me about new versions** in the app's menu. GitHub handles them under its [privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## What the app reads by itself
Without the extension, the app uses the media information that Windows provides. To find site names and icons, it reads the browser's address bar, tab names, history and icon files on this PC. It does not change, store or send them. The troubleshooting log is off by default and does not record titles, addresses or file names. The app draws its interface with Microsoft's WebView2, and this app does not control what WebView2 itself exchanges with Microsoft.

## Limited use
The use of information received from Google APIs will adhere to the [Chrome Web Store User Data Policy](https://developer.chrome.com/docs/webstore/program-policies/user-data-faq), including the Limited Use requirements. The information above is used only for the features described here. It is not used for advertising, for deciding creditworthiness or lending, or for anything unrelated, and no person reads it.

## Turning it off
Choose **Stop sending**, or turn off or remove the extension on your browser's extensions page.

## Questions
Please [open an issue](https://github.com/chrisbk1111/glance-tray/issues).

---

# 개인정보 처리방침

마지막 수정: 2026년 12월 30일. **Glance Tray 브라우저 확장 프로그램**과 함께 쓰는 **Windows용 Glance Tray 앱**에 적용됩니다.

**요약:** 확장 프로그램은 어떤 탭이 재생 중인지 같은 PC의 Glance Tray 앱에 알려 줍니다. 앱은 그것으로 탭을 보여 주고 조작합니다. 개발자에게는 아무것도 보내지 않습니다. 서버, 계정, 사용 통계, 광고가 없습니다.

## 확장 프로그램이 읽어서 앱으로 보내는 정보
- 소리가 난 적 있는 탭: 탭의 제목·사이트(예: example.com)·사이트 아이콘, 재생 중인 것의 제목·아티스트·그림, 재생 여부, 재생 위치와 길이, 음량. 0.1.13보다 오래된 확장 프로그램은 사이트 대신 페이지 주소 전체를 보냈습니다.
- 다운로드 접근을 따로 허용한 경우에만: 진행 중인 다운로드를 합친 진행률. 파일 이름과 주소, 시크릿 창의 다운로드는 보내지 않습니다.

Chrome, Edge 등 Chromium 계열 브라우저에서는 설치한 뒤 열리는 화면에서 **동의하고 연결하기**를 누르기 전까지 아무것도 보내지 않습니다. 확장 프로그램 아이콘을 누르면 그 화면이 다시 열리고, 언제든 **그만 보내기**를 고를 수 있습니다. Firefox에서는 설치할 때 브라우저가 같은 내용을 보여 주고 동의를 받습니다.

## 보내는 이유
탭마다 카드를 하나씩 보여 주고, 앱에서 그 탭을 재생·일시정지하고, 넘기고, 위치와 음량을 바꾸고, 음소거하고, 닫기 위해서입니다.

## 보내는 곳과 보관
- 브라우저의 네이티브 메시징으로 같은 PC의 Glance Tray 앱에만 보냅니다. 개발자나 다른 서버로 보내지 않고, 누구에게도 팔거나 나누지 않습니다.
- 앱은 켜져 있는 동안 메모리에만 두고 파일로 저장하지 않습니다.
- 확장 프로그램은 탭마다 정한 음량과 그 탭에서 마지막으로 소리가 난 시각을 브라우저를 닫을 때까지, 동의 여부를 확장 프로그램을 제거할 때까지 기억합니다.

## 다른 접속
그림과 사이트 아이콘을 보여 주기 위해, 웹사이트가 알려 준 주소에서 쿠키 없이 그림을 다시 받을 수 있습니다. 그림이 있는 사이트에는 평범한 그림 요청으로 보입니다.

0.2.0-beta.19보다 새로운 앱은 새 버전을 알려 주기 위해, 켜진 직후와 그 뒤 하루에 한 번 GitHub에서 이 프로젝트의 릴리스 목록을 받습니다. **업데이트**를 누르면 GitHub에서 설치 파일을 받습니다. 모든 웹 요청처럼 GitHub에는 IP 주소와 앱 이름이 보입니다. 앱은 사용자가 누구인지, 어떤 버전을 쓰는지, 무엇을 재생하는지 보내지 않습니다. 앱 메뉴의 **새 버전이 나오면 알려 주기**를 끄면 접속하지 않습니다. GitHub는 이 요청을 [GitHub 개인정보 처리방침](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)에 따라 다룹니다.

## 앱이 스스로 읽는 정보
확장 프로그램이 없으면 앱은 Windows가 주는 미디어 정보를 씁니다. 사이트 이름과 아이콘을 찾기 위해 브라우저의 주소창, 탭 이름, 방문 기록과 아이콘 파일을 이 PC에서 읽기만 하고, 바꾸거나 저장하거나 보내지 않습니다. 문제 기록은 기본으로 꺼져 있고, 켜도 제목, 주소, 파일 이름은 적지 않습니다. 화면을 그리는 Microsoft의 WebView2가 스스로 Microsoft와 주고받는 정보는 이 앱이 정하지 않습니다.

## 제한적 사용
Google API에서 받은 정보는 제한적 사용 요건을 포함한 [Chrome 웹 스토어 사용자 데이터 정책](https://developer.chrome.com/docs/webstore/program-policies/user-data-faq)에 따라 사용합니다. 위 정보는 여기 적은 기능에만 씁니다. 광고, 신용 평가나 대출, 관련 없는 목적에 쓰지 않고, 사람이 읽지 않습니다.

## 끄기
**그만 보내기**를 누르거나, 브라우저의 확장 프로그램 화면에서 끄거나 제거하면 됩니다.

## 문의
[이슈](https://github.com/chrisbk1111/glance-tray/issues)를 남겨 주세요.
