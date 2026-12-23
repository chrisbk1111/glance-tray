"""사이트 아이콘과 큰 그림이 깨졌거나 비었을 때의 화면 시험. Windows 앱에 연결하지 않는다."""
import base64
import struct
import zlib
from pathlib import Path
from _browser import main

PAGE = (Path(__file__).resolve().parents[1] / "src/index.html").as_uri()
MOCK = """
const handlers = {};
window.fire = (name,payload) => handlers[name]?.({payload});
window.sent = []; window.asked = []; window.saved = [];
window.__TAURI__ = {
  webviewWindow:{ getCurrentWebviewWindow: () => ({label:'LABEL'}) },
  event:{listen:(e,f) => handlers[e] = f, emit:(e,p) => sent.push([e,p])},
  core:{invoke:async (cmd,args) => {
    if (cmd === 'site_icons'){ asked.push(args); return saved; }
    if (cmd === 'get_settings') return {place:'tray', ui:'ko'};
  }}
};
"""


def data(kind, body):
    return f"data:image/{kind};base64," + base64.b64encode(body).decode()


def png_bytes(size, pixel):
    """pixel(x, y) → (r, g, b, a)"""
    raw = b"".join(b"\0" + b"".join(bytes(pixel(x, y)) for x in range(size)) for y in range(size))
    part = lambda name, body: struct.pack(">I", len(body)) + name + body + struct.pack(">I", zlib.crc32(name + body))
    return (b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + part(b"IDAT", zlib.compress(raw)) + part(b"IEND", b""))


def disc(color):
    return lambda x, y: (*color, 255) if (x - 15.5) ** 2 + (y - 15.5) ** 2 < 140 else (0, 0, 0, 0)


def ico(images, sizes):
    """PNG를 담은 ICO. sizes는 목차에 적는 크기."""
    at, head, body = 6 + 16 * len(images), struct.pack("<HHH", 0, 1, len(images)), b""
    for image, size in zip(images, sizes):
        head += struct.pack("<BBBBHHII", size, size, 0, 0, 1, 32, len(image), at + len(body))
        body += image
    return data("x-icon", head + body)


BLUE = png_bytes(32, disc((0, 70, 136)))
GOOD = data("png", BLUE)
OTHER = data("png", png_bytes(32, disc((200, 40, 40))))
WHITE = data("png", png_bytes(32, disc((255, 255, 255))))
BLACK = data("png", png_bytes(32, disc((20, 20, 24))))
CLEAR = data("png", png_bytes(32, lambda x, y: (0, 0, 0, 0)))
BLANK = data("png", png_bytes(32, lambda x, y: (255, 255, 255, 255)))
BROKEN = data("png", BLUE[:60])
SVG = data("svg+xml", b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="3" fill="#08c"/></svg>')
# Zen은 여러 크기를 하나로 묶으며 목차의 크기를 전부 0(256px)으로 적는다. WebView2는 이런 ICO를 빈 그림으로 그린다.
ZEN_ICO = ico([png_bytes(16, lambda x, y: (0, 70, 136, 255) if x > y else (0, 0, 0, 0)), BLUE], [0, 0])
BROWSER = data("png", png_bytes(32, disc((240, 120, 20))))


class Windows:
    """상태창 창과 패널 창을 따로 띄우고 앱 대신 이벤트를 옮긴다. 패널은 처음부터 열어 둔다."""

    def __init__(self, browser, theme="light"):
        self.errors = []
        self.pill = self.open(browser, "pill", 280, 40, theme)
        self.panel = self.open(browser, "panel", 360, 560, theme)

    def open(self, browser, label, w, h, theme):
        page = browser.new_page(viewport={"width": w, "height": h}, color_scheme=theme)
        page.on("pageerror", lambda e: self.errors.append(e))
        page.add_init_script(MOCK.replace("LABEL", label))
        page.goto(PAGE)
        page.evaluate("document.body.style.background = matchMedia('(prefers-color-scheme:dark)').matches ? '#202024' : '#eef0f3'")
        return page

    def fire(self, name, payload):
        self.pill.evaluate("([n,p]) => fire(n,p)", [name, payload])

    def start(self, browser_icon=BROWSER):
        self.fire("media-icon", {"app": "Zen", "url": browser_icon})
        self.fire("media", [{
            "id": "tab:1:11", "key": "k", "app": "Zen", "name": "Zen", "browser": True, "youtube": False,
            "site": "class.example.com", "volume": {"level": 60, "muted": False}, "title": "3강", "artist": "",
            "playing": True, "position": 10, "duration": 200, "canSeek": True, "tab": True, "buttons": [False, True, False],
        }])
        self.pill.wait_for_selector(".music-text")
        self.fire("pill-input", {"kind": "click", "x": 120, "y": 20, "dy": 0})
        self.panel.evaluate("fire('ui-open', {view:'panel', x:40, room:900})")

    def sync(self):
        for name, p in self.pill.evaluate("sent.splice(0)"):
            if name in ("ui-sync", "ui-assets"):
                self.panel.evaluate("([n,p]) => fire(n,p)", [name, p])

    def shown(self):
        """상태창 아이콘, 패널 위쪽 아이콘, 큰 그림 자리의 그림 주소. 음표처럼 앱에 든 그림이면 "svg"."""
        self.sync()
        src = "s => { const e = document.querySelector(s); return e?.querySelector('img')?.src ?? (e?.querySelector('svg') ? 'svg' : null) }"
        return [self.pill.evaluate(src, ".ico"), self.panel.evaluate(src, ".app-ico"), self.panel.evaluate(src, ".art")]

    def until(self, check, what):
        """화면이 바뀔 때까지 기다린다."""
        for _ in range(100):
            if check():
                return
            self.pill.wait_for_timeout(50)
        raise AssertionError(f"{what}: {[str(s)[:60] for s in self.shown()]}")

    def icon(self, url):
        self.fire("site-icon", {"site": "class.example.com", "url": url})

    def art(self, url):
        self.fire("media-art", {"id": "tab:1:11", "key": "k", "art": url})

    def background(self):
        self.sync()
        return self.panel.evaluate("document.querySelector('.art').style.backgroundImage")

    def contrast(self, page, selector):
        """아이콘 자리에서 실제로 보이는 가장 밝은 곳과 어두운 곳의 차이 (0~255)"""
        shot = data("png", page.locator(selector).first.screenshot())
        return page.evaluate("""async url => {
          const i = new Image(); i.src = url; await i.decode();
          const c = document.createElement('canvas'); c.width = i.width; c.height = i.height;
          const g = c.getContext('2d'); g.drawImage(i, 0, 0);
          const d = g.getImageData(0, 0, c.width, c.height).data; let lo = 255, hi = 0;
          for (let k = 0; k < d.length; k += 4){ const v = (d[k]+d[k+1]+d[k+2])/3; lo = Math.min(lo, v); hi = Math.max(hi, v); }
          return hi - lo;
        }""", shot)


def test_usable_icons(browser):
    for url in (GOOD, SVG):
        w = Windows(browser)
        w.start()
        w.icon(url)
        w.until(lambda: w.shown() == [url] * 3, "멀쩡한 아이콘")
        assert not w.pill.evaluate("asked.length") and not w.errors, w.errors


def test_repairs_zen_ico(browser):
    w = Windows(browser)
    w.start()
    w.icon(ZEN_ICO)
    w.until(lambda: all((s or "").startswith("data:image/x-icon") for s in w.shown()), "Zen이 묶은 ICO")
    assert w.pill.evaluate("document.querySelector('.ico img').naturalWidth") == 32
    for page, where in ((w.pill, ".ico"), (w.panel, ".app-ico"), (w.panel, ".art")):
        w.until(lambda: w.contrast(page, where) > 80, "눈에 보이는 그림")
    assert not w.pill.evaluate("asked.length") and not w.errors, w.errors


def test_bad_icons_fall_back(browser):
    for bad in (BROKEN, CLEAR, BLANK):
        # 브라우저에 저장된 아이콘 중 처음으로 쓸 만한 것
        w = Windows(browser)
        w.start()
        w.pill.evaluate("s => { saved = s }", [bad, CLEAR, OTHER, GOOD])
        w.icon(bad)
        w.until(lambda: w.shown() == [OTHER] * 3, "저장된 아이콘")
        assert w.pill.evaluate("asked") == [{"id": "tab:1:11", "appId": "Zen", "site": "class.example.com"}]
        # 뒤늦게 온 멀쩡한 아이콘
        w.icon(GOOD)
        w.until(lambda: w.shown() == [GOOD] * 3, "새로 온 아이콘")
        # 이미 멀쩡한 것이 있으면 못 쓰는 것이 와도 그대로
        w.icon(bad)
        w.pill.wait_for_timeout(300)
        assert w.shown() == [GOOD] * 3 and not w.errors, w.errors
    # 저장된 것도 없으면 브라우저 아이콘, 그것도 못 쓰면 음표
    for own, expected in ((BROWSER, BROWSER), (CLEAR, "svg")):
        w = Windows(browser)
        w.start(own)
        w.icon(BROKEN)
        w.until(lambda: w.pill.evaluate("asked.length") > 0, "저장된 아이콘 묻기")
        w.until(lambda: w.shown() == [expected] * 3, "마지막 대체 아이콘")
        assert not w.errors, w.errors


def test_faint_icons_stay_visible(browser):
    for theme, url in (("light", WHITE), ("dark", BLACK), ("light", BLACK), ("dark", WHITE)):
        w = Windows(browser, theme)
        w.start()
        w.icon(url)
        w.until(lambda: w.shown() == [url] * 3, "흐린 아이콘")
        w.panel.wait_for_timeout(700)   # 패널이 다 펼쳐진 뒤
        for page, where in ((w.pill, ".ico"), (w.panel, ".app-ico"), (w.panel, ".art")):
            w.until(lambda: w.contrast(page, where) > 80, f"눈에 보이는 그림 {theme} {where}")
        assert not w.errors, w.errors


def test_broken_art(browser):
    for bad in (BROKEN, CLEAR):
        w = Windows(browser)
        w.start()
        w.icon(GOOD)
        w.art(bad)
        w.until(lambda: w.shown() == [GOOD] * 3, "깨진 큰 그림 대신 사이트 아이콘")
        w.pill.wait_for_timeout(200)
        assert w.background() == "" and w.shown()[2] == GOOD
        w.art(OTHER)
        w.until(lambda: OTHER in w.background(), "새로 온 큰 그림")
        assert w.panel.evaluate("document.querySelector('.art img') === null")
        w.art(bad)
        w.until(lambda: w.background() == "" and w.shown()[2] == GOOD, "다시 깨진 큰 그림")
        # 먼저 온 그림을 확인하는 사이에 온 것이 이긴다
        w.pill.evaluate("([a,b]) => { for (const art of [a,b]) fire('media-art', {id:'tab:1:11', key:'k', art}) }", [bad, OTHER])
        w.until(lambda: OTHER in w.background(), "나중에 온 큰 그림")
        assert not w.errors, w.errors


TESTS = [test_usable_icons, test_repairs_zen_ico, test_bad_icons_fall_back, test_faint_icons_stay_visible, test_broken_art]

if __name__ == "__main__":
    main(TESTS)
