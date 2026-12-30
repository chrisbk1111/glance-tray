"""목록 펼치기·탭별 음량·끄기 버튼 화면 시험. Windows 앱이나 실제 음량에 연결하지 않는다."""
import json
from pathlib import Path
from _browser import main

PAGE = (Path(__file__).resolve().parents[1] / "src/index.html").as_uri()
MOCK = """
const handlers = {};
window.fire = (name,payload) => handlers[name]?.({payload});
window.sent = []; window.calls = []; window.answer = {};
window.__TAURI__ = {
  webviewWindow:{ getCurrentWebviewWindow: () => ({label:'LABEL'}) },
  event:{listen:(e,f) => handlers[e] = f, emit:(e,p) => sent.push([e,p])},
  core:{invoke:async (cmd,args) => {
    calls.push([cmd,args]);
    if (cmd === 'volume_cmd') setTimeout(() => fire('volume-result', [args.appId,args.seq,true]));
    return cmd === 'get_settings' ? {place:'tray', ui:'ko'} : answer[cmd];
  }}
};
"""


def media(id, name, title, site=None, tab=False, level=60):
    return {
        "id": id, "key": id + title, "app": name, "name": name, "browser": bool(site), "youtube": site == "youtube.com",
        "site": site, "volume": {"level": level, "muted": False}, "title": title, "artist": "", "playing": True,
        "position": 10, "duration": 200, "canSeek": True, "tab": tab, "buttons": [False, True, True] if tab else None,
    }


SPOTIFY = media("Spotify.exe#0", "Spotify", "밤 산책")
YOUTUBE = media("tab:1:11", "Zen", "겨울 숲", "youtube.com", True, 80)
TWITCH = media("tab:1:12", "Zen", "새벽 방송", "twitch.tv", True, 40)
LECTURE = media("Chrome#0", "Chrome", "3강", "player.hotmart.com")


class Windows:
    """상태창 창과 패널 창을 따로 띄우고 앱 대신 이벤트를 옮긴다."""

    def __init__(self, browser, extra=""):
        self.errors = []
        self.extra = extra
        self.pill = self.open(browser, "pill", 280, 40)
        self.panel = self.open(browser, "panel", 360, 560)
        self.moved = {"ui-sync": 0, "ui-action": 0, "calls": 0}

    def open(self, browser, label, w, h):
        page = browser.new_page(viewport={"width": w, "height": h})
        page.on("pageerror", lambda e: self.errors.append(e))
        page.add_init_script(MOCK.replace("LABEL", label) + self.extra)
        page.goto(PAGE)
        return page

    def fire(self, page, name, payload):
        page.evaluate("([n,p]) => fire(n,p)", [name, payload])

    def media(self, *items):
        self.fire(self.pill, "media", items)

    def input(self, kind, x=120, dy=0):
        self.fire(self.pill, "pill-input", {"kind": kind, "x": x, "y": 20, "dy": dy})

    def settle(self, ms=150):
        """두 창이 주고받은 것을 옮긴다."""
        self.pill.wait_for_timeout(ms)
        for name, p in self.panel.evaluate("sent.splice(0)"):
            if name == "ui-action":
                self.fire(self.pill, name, p)
        self.pill.wait_for_timeout(60)
        events = [e for e in self.pill.evaluate("sent.splice(0)") if e[0] in ("ui-sync", "ui-close")]
        for cmd, a in self.pill.evaluate("calls.filter(c => c[0] === 'panel_show').splice(-1)"):
            if a["open"] and a != getattr(self, "shown", None):
                events.append(["ui-open", {"view": a["view"], "x": 40, "room": 900}])
            self.shown = a
        # 앱에서처럼 잇달아 보낸다. 하나씩 보내면 PC가 바쁠 때 닫기와 열기 사이가 벌어진다.
        self.panel.evaluate("es => es.forEach(([n,p]) => fire(n,p))", events)
        self.pill.evaluate("calls = calls.filter(c => c[0] !== 'panel_show')")

    def calls(self, cmd):
        return [a for c, a in self.pill.evaluate("calls") if c == cmd]


def card(w, i):
    return w.panel.locator(".card").nth(i)


def test_list(browser):
    w = Windows(browser)
    w.media(SPOTIFY, YOUTUBE, TWITCH, LECTURE)
    w.pill.wait_for_timeout(100)
    w.input("right")
    w.settle(50)
    w.panel.wait_for_timeout(700)
    assert w.panel.locator(".card").count() == 4 and w.panel.locator("#panel").is_hidden()
    boxes = [card(w, i).bounding_box() for i in range(4)]
    assert all(b["x"] == 40 and b["width"] == 280 for b in boxes)
    assert [b["y"] for b in boxes] == sorted(b["y"] for b in boxes) and boxes[-1]["y"] + 40 == 552

    # 탭마다 음량이 따로
    card(w, 1).hover(position={"x": 120, "y": 20})
    w.panel.mouse.wheel(0, -100)
    w.settle()
    assert w.calls("volume_cmd")[-1] | {"seq": 0} == {"id": "tab:1:11", "appId": "tab:1:11", "level": 82, "muted": None, "seq": 0}
    assert "YouTube" in card(w, 1).locator(".vol-peek").inner_text() and "82%" in card(w, 1).locator("output").inner_text()
    assert "40%" in card(w, 2).locator("output").inner_text()
    # 아이콘 쪽 휠은 음량을 바꾸지 않는다
    n = len(w.calls("volume_cmd"))
    card(w, 1).hover(position={"x": 25, "y": 20})
    w.panel.mouse.wheel(0, -100)
    w.settle()
    assert len(w.calls("volume_cmd")) == n

    # 탭이 닫히면 카드도 빠진다
    w.media(SPOTIFY, YOUTUBE, LECTURE)
    w.settle()
    assert w.panel.locator(".card").count() == 3

    # 카드를 누르면 상태창이 그 카드로 바뀌고 목록이 접힌다
    card(w, 2).click(position={"x": 120, "y": 20})
    w.settle()
    w.panel.wait_for_timeout(400)
    assert w.panel.locator("#list").is_hidden()
    assert w.panel.evaluate("calls.filter(c => c[0] === 'panel_show').at(-1)[1].open") is False
    w.pill.wait_for_timeout(500)
    w.input("wheel", dy=100)
    w.pill.wait_for_timeout(100)
    assert w.calls("volume_cmd")[-1]["appId"] == "Chrome"
    assert "Hotmart" in w.pill.locator(".show-volume .vol-label").inner_text()
    assert not w.errors, w.errors


def test_settings_button(browser):
    many = [media(f"tab:1:{i}", "Zen", f"영상 {i}", "youtube.com", True) for i in range(20)]
    for items, below in (([SPOTIFY], False), ([SPOTIFY, YOUTUBE, TWITCH], False), (many, False), ([SPOTIFY, YOUTUBE], True), (many, True)):
        w = Windows(browser)
        w.media(*items)
        w.pill.wait_for_timeout(100)
        assert w.panel.locator("#gear").is_hidden()
        w.input("right")
        w.settle()
        assert not w.calls("show_menu")
        if below:
            w.fire(w.panel, "ui-move", {"x": 40, "room": 900, "below": True})
        w.panel.wait_for_timeout(700)
        gear, cards = w.panel.locator("#gear").bounding_box(), [card(w, i).bounding_box() for i in range(len(items))]
        assert gear["x"] + gear["width"] == 320, "카드의 오른쪽 끝에 맞춘다"
        # 상태창에서 먼 쪽 끝, 카드와 겹치지 않고 창 밖으로 나가지 않는 자리
        assert 0 <= gear["y"] and gear["y"] + gear["height"] <= 560, gear
        if len(items) < 10:
            gap = gear["y"] - cards[-1]["y"] - 40 if below else cards[0]["y"] - gear["y"] - gear["height"]
            assert gap == 6, gap
        # 이 자리도 마우스를 받는다
        x, y, *size = w.panel.evaluate("calls.filter(c => c[0] === 'set_hit_rects').at(-1)[1].rects[1]")
        assert (x, y, size) == (gear["x"], gear["y"], [26, 26])
        assert (w.panel.locator("#gear").get_attribute("aria-label"), w.panel.locator("#gear").get_attribute("title")) == ("설정", "설정")
        w.panel.locator("#gear").click()
        w.settle()
        assert len(w.calls("show_menu")) == 1 and w.panel.locator("#list").is_visible(), "메뉴가 떠 있는 동안 목록은 그대로"
        # 메뉴가 닫히면 목록도 접힌다
        w.fire(w.pill, "menu-closed", None)
        w.settle()
        w.panel.wait_for_timeout(500)
        assert w.panel.locator("#list").is_hidden() and w.panel.locator("#gear").is_hidden()
        assert not w.errors, w.errors


def test_settings_button_follows_the_cards(browser):
    w = Windows(browser)
    w.media(SPOTIFY, YOUTUBE)
    w.pill.wait_for_timeout(100)
    w.input("right")
    w.settle()
    w.panel.wait_for_timeout(500)
    before = w.panel.locator("#gear").bounding_box()["y"]
    w.media(SPOTIFY, YOUTUBE, TWITCH)
    w.settle()
    w.panel.wait_for_timeout(700)
    assert before - w.panel.locator("#gear").bounding_box()["y"] == 46
    # 자세히 보기로 바꾸면 같이 사라진다
    card(w, 0).click(position={"x": 120, "y": 20})
    w.settle()
    w.input("click")
    w.settle(500)
    assert w.panel.locator("#panel").is_visible() and w.panel.locator("#gear").is_hidden()
    assert not w.errors, w.errors


def test_switch_from_panel(browser):
    w = Windows(browser)
    w.media(SPOTIFY, YOUTUBE)
    w.pill.wait_for_timeout(100)
    w.input("click")
    w.settle()
    assert w.panel.locator("#panel").is_visible()
    w.input("right")
    w.settle()
    w.panel.wait_for_timeout(500)   # 접히던 패널이 뒤늦게 목록까지 숨기면 안 된다
    assert w.panel.locator("#list").is_visible() and w.panel.locator("#panel").is_hidden()
    assert not w.panel.evaluate("calls.filter(c => c[0] === 'panel_show').length")
    assert not w.errors, w.errors


def test_quit(browser):
    w = Windows(browser)
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(100)
    w.input("click")
    w.settle()
    w.panel.wait_for_timeout(500)
    foot = w.panel.locator(".foot")
    assert foot.locator("[data-a=quit]").inner_text() == "Spotify 끄기"
    # 닫지 못하면 이유만 알려 준다. 강제로 끄는 버튼은 없다.
    for answer, text in [("unknown", "어느 창인지"), ("confirm", "앱에서 닫을지"), ("playing", "아직 재생 중"), ("nowindow", "열린 창이 없어")]:
        w.pill.evaluate("a => { answer.close_cmd = a; calls = [] }", answer)
        foot.locator("[data-a=quit]").click()
        w.settle(50)
        w.settle(50)
        assert len(w.calls("close_cmd")) == 1 and w.calls("close_cmd")[0]["waitOpen"] is False
        assert text in foot.inner_text() and foot.locator("[data-a=quit]").inner_text() == "끄기" and "강제" not in w.panel.content()
        assert foot.locator("span").evaluate("e => e.scrollWidth <= e.clientWidth"), text
    w.pill.evaluate("answer.close_cmd = 'done'")
    foot.locator("[data-a=quit]").click()
    w.settle(50)
    w.settle(50)
    assert w.calls("close_cmd")[-1] == {"id": "Spotify.exe#0", "appId": "Spotify", "title": "밤 산책", "artist": "", "playing": True, "waitOpen": False}
    assert foot.locator("[data-a=quit]").is_disabled()

    w.media(LECTURE)
    w.settle()
    w.settle()
    foot = w.panel.locator(".pl", has_text="3강").locator(".foot")
    assert foot.locator("[data-a=quit]").inner_text() == "탭 닫기" and "Chrome 전체에 적용" in foot.inner_text()
    w.pill.evaluate("answer.close_cmd = 'missing'")
    foot.locator("[data-a=quit]").click()
    w.settle(50)
    w.settle(50)
    assert "탭을 닫지 못했어요" in foot.inner_text()
    # 접힌 사이드바: 안내를 띄우고 펼칠 때까지 기다리는 명령을 한 번 더 보낸다. 이유가 있으면 그 이유를 보여 준다.
    for answer, text in [("hidden", "사이드바가 접혀"), ("essential", "필수 탭은"), ("away", "다른 공간"), ("unsure", "확실하지 않아")]:
        w.pill.wait_for_timeout(2600 if answer == "hidden" else 4100)
        w.settle(50)
        w.pill.evaluate("a => { answer.close_cmd = a; calls = [] }", answer)
        foot.locator("[data-a=quit]").click()
        w.settle(50)
        w.settle(50)
        assert [c["waitOpen"] for c in w.calls("close_cmd")] == ([False, True] if answer == "hidden" else [False])
        assert text in foot.inner_text(), foot.inner_text()
    w.media(YOUTUBE)
    w.settle()
    assert "전체" not in w.panel.locator(".pl", has_text="겨울 숲").locator(".foot").inner_text()
    assert not w.errors, w.errors


def test_store_app(browser):
    app = "18496Starpine.Screenbox_rm8wvch11q4my!App"
    one, two = media(app + "#0", "Screenbox 미디어 플레이어", "여름 바다"), media(app + "#1", "Screenbox 미디어 플레이어", "겨울 숲")
    for m in (one, two):
        m["app"] = app
    w = Windows(browser)
    w.media(two, one)
    w.pill.wait_for_timeout(100)
    # 가운데 3분의 1에만 그려진 로고는 여백을 잘라 다른 아이콘만 하게, 꽉 찬 것은 그대로
    draw = """s => { const c = document.createElement('canvas'); c.width = c.height = 300;
      const g = c.getContext('2d'); g.fillStyle = '#1560c0'; g.fillRect(150-s/2, 150-s/2, s, s); return c.toDataURL('image/png'); }"""
    seen = """async url => { const i = new Image(); i.src = url; await i.decode();
      const c = document.createElement('canvas'); c.width = i.naturalWidth; c.height = i.naturalHeight;
      const g = c.getContext('2d'); g.drawImage(i, 0, 0); const d = g.getImageData(0, 0, c.width, c.height).data; let n = 0;
      for (let k = 3; k < d.length; k += 4) if (d[k] > 24) n++; return Math.sqrt(n / (c.width*c.height)); }"""
    shown = "document.querySelector('.ico img').src"
    small, full = w.pill.evaluate(draw, 100), w.pill.evaluate(draw, 280)
    assert w.pill.evaluate(seen, small) < .35
    for url in (full, small):
        w.fire(w.pill, "media-icon", {"app": app, "url": url})
        w.pill.wait_for_selector(".ico img")
        w.pill.wait_for_timeout(200)
        assert w.pill.evaluate(seen, w.pill.evaluate(shown)) > .85
        assert (w.pill.evaluate(shown) == url) is (url == full)
    # 카드마다 자기 제목으로 닫는다. 하나가 꺼져도 남은 카드는 그대로다.
    w.input("click")
    w.settle()
    w.panel.wait_for_timeout(500)
    foot = w.panel.locator(".pl", has_text="여름 바다").locator(".foot")
    assert foot.locator("[data-a=quit]").inner_text() == "Screenbox 미디어 플레이어 끄기"
    w.pill.evaluate("answer.close_cmd = 'done'")
    foot.locator("[data-a=quit]").click()
    w.settle(50)
    assert [(c["id"], c["title"]) for c in w.calls("close_cmd")] == [(app + "#0", "여름 바다")]
    w.media(two)
    w.settle()
    w.settle()
    foot = w.panel.locator(".pl", has_text="겨울 숲").locator(".foot")
    assert foot.locator("[data-a=quit]").is_enabled()
    foot.locator("[data-a=quit]").click()
    w.settle(50)
    assert (w.calls("close_cmd")[-1]["id"], w.calls("close_cmd")[-1]["title"]) == (app + "#1", "겨울 숲")
    # 이름을 못 받아도 "App"이라고 하지 않는다
    w.media(two | {"name": None, "title": "노을", "key": "노을"})
    w.settle()
    w.settle()
    assert "Screenbox" in w.panel.locator(".pl", has_text="노을").inner_text()
    assert "App" not in w.panel.locator(".pl", has_text="노을").inner_text()
    assert not w.errors, w.errors


def test_late_hide_names_the_opening(browser):
    """닫히며 창을 숨기려는 순간 다시 열면, 늦게 닿은 숨기기가 새로 연 것을 숨기면 안 된다. 어느 때 연 것을 숨기려는지 함께 알린다."""
    w = Windows(browser)
    w.media(SPOTIFY, YOUTUBE)
    w.settle(50)
    for n, view in [(4, "panel"), (5, "list")]:
        w.fire(w.panel, "ui-sync", {"view": view, "tasks": [], "target": 0})
        w.fire(w.panel, "ui-open", {"view": view, "x": 40, "room": 900, "n": n})
        w.fire(w.panel, "ui-close", None)
        w.panel.wait_for_timeout(600)
        assert w.panel.evaluate("calls.filter(c => c[0] === 'panel_show').at(-1)[1]") == {"open": False, "opened": n}
    assert not w.errors, w.errors


if __name__ == "__main__":
    main([test_list, test_settings_button, test_settings_button_follows_the_cards, test_switch_from_panel, test_quit, test_store_app, test_late_hide_names_the_opening])
