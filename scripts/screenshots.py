"""README에 넣는 그림을 만든다. 앱을 켜지 않고 화면 파일의 미리보기를 창 없는 Edge에서 찍는다.
밝은 모드는 음악, 어두운 모드는 파일 복사. 곡과 파일은 모두 지어낸 것이다.

    python scripts/screenshots.py"""
import base64, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tests"))
from _browser import Browser

PART = 0, 130, 370, 390
COPY = dict(title="Moving 412 items from Pictures to Backup", item="IMG_2114.HEIC", to="D:\\Backup\\Pictures", remaining="260 (782 MB)", timeLeft="About 9 seconds",
            speed="87.5MB/s", paused=False, canPause=True, canCancel=True, win=1, token="a", **{"from": "Pictures\\Winter 2026"})
JOB = {"key": "copy", "app": "C:\\Windows\\explorer.exe", "name": "File Explorer", "value": .37, "info": COPY}

browser = Browser("msedge")
try:
    for scheme in ("light", "dark"):
        page = browser.new_page(viewport={"width": 420, "height": 520}, color_scheme=scheme)
        page.send("Emulation.setDeviceMetricsOverride", {"width": 420, "height": 520, "deviceScaleFactor": 2, "mobile": False})
        page.goto((ROOT / "src/index.html").as_uri() + "?lang=en")
        page.wait_for_timeout(1500)
        if scheme == "dark":
            page.evaluate("j => showJobs([j])", JOB)
            page.wait_for_timeout(600)
        page.mouse.click(140, 499)
        page.wait_for_timeout(3000)
        x, y, w, h = PART
        data = page.send("Page.captureScreenshot", {"clip": {"x": x, "y": y, "width": w, "height": h, "scale": 1}})["data"]
        (ROOT / f"docs/images/{scheme}.png").write_bytes(base64.b64decode(data))
finally:
    browser.close()
