"""확장 프로그램 아이콘과 스토어에 넣을 그림을 만든다. 앱을 켜지 않고 화면 파일의 미리보기를 창 없는 Edge에서 찍는다.
곡, 사이트, 아이콘은 모두 지어낸 것이다. 상표가 있는 그림은 넣지 않는다.

    python scripts/store_images.py            # extension/icons 와 release/chrome-edge/그림
    python scripts/store_images.py icons      # 아이콘만
    python scripts/store_images.py firefox    # release/mozilla/그림 (Mozilla 부가 기능 사이트)"""
import base64, html, json, shutil, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tests"))
from _browser import Browser

LOGO = (ROOT / "src-tauri/icons/icon.svg").read_text(encoding="utf-8")
OUT = ROOT / "release/chrome-edge/그림"
FONT = '"Segoe UI Variable Display","Segoe UI","Malgun Gothic",sans-serif'

TEXT = {
    "en": dict(tabs="A card for every tab that plays sound", tabs2="See what is playing without looking for the tab.",
               volume="A separate volume for each tab", volume2="Turn one tab down and leave the others alone. Pause, skip, mute or close it from the taskbar.",
               consent="Nothing is sent until you agree", consent2="Tab information goes only to the Glance Tray app on your own PC.",
               app="Works with the free Glance Tray app for Windows",
               songs=[("Night Walk", "Paper Lanterns"), ("Window Rain", "Quiet Room"), ("Lecture 3: Waves", "Open Physics")]),
    "ko": dict(tabs="소리 나는 탭마다 카드 하나", tabs2="탭을 찾아가지 않아도 무엇이 재생 중인지 보입니다.",
               volume="탭마다 따로 정하는 음량", volume2="한 탭만 줄이고 나머지는 그대로 둡니다. 작업 표시줄에서 멈추고, 넘기고, 음소거하고, 닫습니다.",
               consent="동의하기 전에는 보내지 않습니다", consent2="탭 정보는 같은 PC의 Glance Tray 앱으로만 보냅니다.",
               app="Windows용 무료 앱 Glance Tray와 함께 씁니다",
               songs=[("밤 산책", "종이등"), ("창가의 빗소리", "조용한 방"), ("3강. 파동", "열린 물리학")]),
}
SITES = [("tunes.example", "#0f9d74", "M20 44V22l24-5v22M20 44a5 5 0 1 1-5-5h5M44 39a5 5 0 1 1-5-5h5"),
         ("rain.example", "#3b7dd8", "M20 18l-5 12M33 18l-5 12M46 18l-5 12M26 36l-5 12M39 36l-5 12"),
         ("learn.example", "#c25a2b", "M12 20h40v22H12zM24 50h16")]


def shot(page, path, w, h, x=0, y=0):
    data = page.send("Page.captureScreenshot", {"clip": {"x": x, "y": y, "width": w, "height": h, "scale": 1}, "captureBeyondViewport": False})["data"]
    if path:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(base64.b64decode(data))
    return "data:image/png;base64," + data


def open_page(browser, w, h, dpr=1):
    page = browser.new_page(viewport={"width": w, "height": h})
    page.send("Emulation.setDeviceMetricsOverride", {"width": w, "height": h, "deviceScaleFactor": dpr, "mobile": False})
    return page


def show(page, folder, body, style=""):
    file = folder / "picture.html"
    file.write_text(f'<!DOCTYPE html><meta charset="utf-8"><style>*{{box-sizing:border-box}}body{{margin:0;font-family:{FONT};word-break:keep-all}}{style}</style>{body}', encoding="utf-8")
    page.goto(file.as_uri())
    page.wait_for_function("[...document.images].every(i => i.complete)")
    page.wait_for_timeout(200)


def logo(size):
    return f'<img src="data:image/svg+xml;base64,{base64.b64encode(LOGO.encode()).decode()}" style="display:block;width:{size}px;height:{size}px">'


def icons(browser, folder):
    """128은 Chrome 웹 스토어의 규칙대로 그림을 96으로 줄이고 둘레를 비운다. 작은 것은 꽉 채운다."""
    for size, art, path in [(16, 16, "16"), (32, 32, "32"), (48, 48, "48"), (128, 100, "128"), (300, 280, None)]:
        page = open_page(browser, size, size)
        page.send("Emulation.setDefaultBackgroundColorOverride", {"color": {"r": 0, "g": 0, "b": 0, "a": 0}})
        show(page, folder, logo(art), "body{display:grid;place-items:center;height:100vh}")
        shot(page, ROOT / f"extension/icons/{path}.png" if path else OUT / "edge-logo-300.png", size, size)
        page.close()


def widget(browser, folder, lang, what, app="Chrome"):
    """상태창과 패널을 두 배로 찍는다. what: list 또는 panel"""
    page_file = folder / "src/index.html"
    if not page_file.exists():
        shutil.copytree(ROOT / "src", folder / "src")
        text = page_file.read_text(encoding="utf-8")
        for old, new in [("setTimeout(() => { tick(); setInterval(tick, 500); }, 0);", ""),
                         ("return { act, onMedia, onJobs };", "return { act, onMedia, onJobs, onSite };"),
                         ("window.showJobs = Master.onJobs;", "window.showMedia = Master.onMedia; window.showSite = Master.onSite;")]:
            assert text.count(old) == 1, old
            text = text.replace(old, new)
        page_file.write_text(text, encoding="utf-8")
    page = open_page(browser, 420, 520, 2)
    page.goto(page_file.as_uri() + "?lang=" + lang)
    page.wait_for_function("!!window.showMedia")
    cards = []
    for i, ((site, color, path), (title, artist)) in enumerate(zip(SITES, TEXT[lang]["songs"])):
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64"><rect width="64" height="64" rx="14" fill="{color}"/><path d="{path}" fill="none" stroke="#fff" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/></svg>'
        page.evaluate("p => showSite(p)", {"site": site, "url": "data:image/svg+xml;base64," + base64.b64encode(svg.encode()).decode()})
        cards.append({"id": f"tab:1:{i}", "key": f"tab:1:{i}{title}", "app": app.lower() + ".exe", "name": app, "browser": True, "youtube": False, "site": site,
                      "volume": {"level": [70, 25, 90][i], "muted": False}, "title": title, "artist": artist, "playing": i != 2, "position": [64, 1830, 915][i],
                      "duration": [204, 7200, 2710][i], "canSeek": True, "tab": True, "buttons": [True, True, True]})
    # 마지막에 온 카드가 앞에 나온다
    order = cards if what == "list" else [cards[1]]
    for n in range(len(order)):
        page.evaluate("list => showMedia(list.map(m => ({ ...m, updated: Date.now() })))", order[:n + 1])
        page.wait_for_timeout(300)
    page.wait_for_timeout(2500)
    page.mouse.click(140, 499, button="right" if what == "list" else "left")
    page.wait_for_timeout(2500)
    top = 285 if what == "list" else 115       # 빈 바탕은 잘라 낸다
    image = shot(page, None, 372, 520 - top, 0, top)
    page.close()
    return image


def screenshots(browser, folder):
    style = """body{width:1280px;height:800px;overflow:hidden;background:#e8eefb;color:#16233f;position:relative}
.words{position:absolute;left:84px;top:0;width:500px;height:800px;display:flex;flex-direction:column;justify-content:center}
h1{margin:28px 0 18px;font-size:50px;line-height:1.2;font-weight:650;text-wrap:balance}p{margin:0;font-size:22px;line-height:1.55;color:#42506e}
.app{margin-top:36px;font-size:17px;color:#5b6a8a}.shot{position:absolute;right:60px;top:50%;width:560px;transform:translateY(-50%);border-radius:18px;box-shadow:0 24px 60px rgba(40,60,110,.22)}"""
    for lang, t in TEXT.items():
        words = lambda key: f'<div class="words">{logo(76)}<h1>{html.escape(t[key])}</h1><p>{html.escape(t[key + "2"])}</p><p class="app">{html.escape(t["app"])}</p></div>'
        for n, (key, image) in enumerate([("tabs", widget(browser, folder, lang, "list")), ("volume", widget(browser, folder, lang, "panel")), ("consent", welcome(browser, folder, lang))], 1):
            page = open_page(browser, 1280, 800)
            show(page, folder, words(key) + f'<img class="shot" src="{image}">', style)
            shot(page, OUT / f"screenshot-{lang}-{n}.png", 1280, 800)
            page.close()


def welcome(browser, folder, lang, scheme="chrome-extension"):
    words = json.loads((ROOT / f"extension/_locales/{lang}/messages.json").read_text(encoding="utf-8"))
    page = open_page(browser, 700, 860, 2)
    page.add_init_script(f"""const words = {json.dumps(words)}, hear = {{ addListener(){{}} }};
window.chrome = {{ runtime: {{ getURL: p => '{scheme}://id/' + p }}, i18n: {{ getMessage: k => words[k].message, getUILanguage: () => '{lang}' }},
  storage: {{ local: {{ get: async () => ({{}}), set: async () => {{}} }}, onChanged: hear }}, permissions: {{ contains: async () => false }} }};""")
    page.goto((ROOT / "extension/welcome.html").as_uri())
    page.wait_for_function("document.body.dataset.ready")
    page.wait_for_timeout(300)
    image = shot(page, None, 700, 700)
    page.close()
    return image


def firefox(browser, folder):
    """Mozilla는 그림을 한 벌만 받고 설명만 언어별로 넣는다. 그림 안에 글을 넣지 말라고 권해서 화면만 크게 놓는다."""
    out = ROOT / "release/mozilla/그림"
    style = """body{width:1280px;height:800px;overflow:hidden;background:#e8eefb;display:grid;place-items:center}
img{border-radius:22px;box-shadow:0 24px 60px rgba(40,60,110,.22)}"""
    for n, (image, size) in enumerate([(widget(browser, folder, "en", "list", "Firefox"), "width:1000px"), (widget(browser, folder, "en", "panel", "Firefox"), "height:720px"),
                                       (welcome(browser, folder, "en", "moz-extension"), "height:720px")], 1):
        page = open_page(browser, 1280, 800)
        show(page, folder, f'<img style="{size}" src="{image}">', style)
        shot(page, out / f"screenshot-{n}.png", 1280, 800)
        page.close()
    page = open_page(browser, 128, 128)
    page.send("Emulation.setDefaultBackgroundColorOverride", {"color": {"r": 0, "g": 0, "b": 0, "a": 0}})
    show(page, folder, logo(128), "body{display:grid;place-items:center;height:100vh}")
    shot(page, out / "icon-128.png", 128, 128)
    page.close()


def tile(browser, folder):
    """작은 홍보 타일. 언어마다 따로 넣을 수 없어 이름과 로고만 넣는다."""
    page = open_page(browser, 440, 280)
    show(page, folder, f'{logo(104)}<b>Glance Tray</b>',
         "body{height:280px;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:18px;background:#dfe8fb;color:#16233f;font-size:36px}")
    shot(page, OUT / "promo-440x280.png", 440, 280)
    page.close()


if __name__ == "__main__":
    browser = Browser("msedge")
    try:
        with tempfile.TemporaryDirectory() as temp:
            if "firefox" in sys.argv[1:]:
                firefox(browser, Path(temp))
            else:
                icons(browser, Path(temp))
            if not sys.argv[1:]:
                screenshots(browser, Path(temp))
                tile(browser, Path(temp))
    finally:
        browser.close()
