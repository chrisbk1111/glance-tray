"""README에 넣는 그림을 만든다. 앱을 켜지 않고 화면 파일의 미리보기를 창 없는 Edge에서 찍는다.
밝은 모드는 음악(실제 곡), 어두운 모드는 파일 복사(지어낸 파일).

앨범 표지와 Spotify 아이콘은 각각 주인이 있는 그림이라 저장소에 따로 두지 않는다. 저장소 옆 private/screenshots 폴더에
cover.png와 spotify.png가 있으면 그것을 쓰고, 없으면 앱에 든 기본 그림으로 찍는다.

    python scripts/screenshots.py"""
import base64, shutil, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tests"))
from _browser import Browser

PART = 0, 130, 370, 390
SONG, ARTIST, LENGTH, AT, VOLUME = "Flower In A Hurricane", "Justice", 219, 17, 39
PICTURES = ROOT.parent / "private/screenshots"
COPY = dict(title="Moving 412 items from Pictures to Backup", item="IMG_2114.HEIC", to="D:\\Backup\\Pictures", remaining="260 (782 MB)", timeLeft="About 9 seconds",
            speed="87.5MB/s", paused=False, canPause=True, canCancel=True, win=1, token="a", **{"from": "Pictures\\Winter 2026"})
JOB = {"key": "copy", "app": "C:\\Windows\\explorer.exe", "name": "File Explorer", "value": .37, "info": COPY}


def picture(name, kind):
    path = PICTURES / name
    return f"data:image/{kind};base64," + base64.b64encode(path.read_bytes()).decode() if path.is_file() else None


def example(folder):
    """화면 파일의 사본에서 미리보기의 곡만 바꾼다. 앱의 화면 파일은 그대로 둔다."""
    shutil.copytree(ROOT / "src", folder / "src")
    page = folder / "src/index.html"
    html = page.read_text(encoding="utf-8")
    for old, new in [("const songs = [[tr('preview.song-1'), tr('preview.artist-1'), 204]", f"const songs = [[{SONG!r}, {ARTIST!r}, {LENGTH}]"),
                     ("pos:48, playing:true, volume:{level:62,", f"pos:{AT}, playing:true, volume:{{level:{VOLUME},"),
                     ("if (pv.playing) pv.pos += .5;", ""),
                     ("return { act, onMedia, onJobs };", "return { act, onMedia, onJobs, onArt, onIcon };"),
                     ("window.showJobs = Master.onJobs;", "window.showJobs = Master.onJobs; window.showArt = Master.onArt; window.showIcon = Master.onIcon;")]:
        assert html.count(old) == 1, old
        html = html.replace(old, new)
    page.write_text(html, encoding="utf-8")
    return page.as_uri()


temp = tempfile.TemporaryDirectory()
address = example(Path(temp.name))
cover, icon = picture("cover.png", "png"), picture("spotify.png", "png")
browser = Browser("msedge")
try:
    for scheme in ("light", "dark"):
        page = browser.new_page(viewport={"width": 420, "height": 520}, color_scheme=scheme)
        page.send("Emulation.setDeviceMetricsOverride", {"width": 420, "height": 520, "deviceScaleFactor": 2, "mobile": False})
        page.goto(address + "?lang=en")
        page.wait_for_timeout(1500)
        if scheme == "dark":
            page.evaluate("j => showJobs([j])", JOB)
            page.wait_for_timeout(600)
        else:
            if icon:
                page.evaluate("url => showIcon({ app: 'Spotify.exe', url })", icon)
            if cover:
                page.evaluate("([key, art]) => showArt({ id: 'Spotify.exe#0', key, art })", ["Spotify.exe|" + SONG, cover])
        page.mouse.click(140, 499)
        page.wait_for_timeout(3000)
        x, y, w, h = PART
        data = page.send("Page.captureScreenshot", {"clip": {"x": x, "y": y, "width": w, "height": h, "scale": 1}})["data"]
        (ROOT / f"docs/images/{scheme}.png").write_bytes(base64.b64decode(data))
finally:
    browser.close()
    temp.cleanup()
