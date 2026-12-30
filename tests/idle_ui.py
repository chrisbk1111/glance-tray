"""보여 줄 작업이 없을 때의 안내 시험: 처음부터 빈 때, 마지막 작업이 사라질 때, 작업이 생길 때, 잠깐 빈 때, 안내 상태의 입력.
창을 띄우고 숨기는 일은 앱(desk.rs)이 하므로 명령을 보냈는지만 확인한다."""
import json
from _browser import main
from list_ui import Windows, SPOTIFY, YOUTUBE
from desk_ui import JOB, drag, shown

TEXT = "재생 중인 미디어가 없어요"
# 화면에 나온 것을 프레임마다 적는다. 앱 코드가 프레임을 몇 번 요청했는지도 센다.
WATCH = """
window.frames = 0; window.seen = [];
const raf = window.requestAnimationFrame.bind(window);
window.requestAnimationFrame = f => { frames++; return raf(f); };
const alpha = e => e && getComputedStyle(e).visibility !== 'hidden' ? +getComputedStyle(e).opacity : 0;
window.look = () => {
  const pill = document.querySelector('#pill'), p = alpha(pill);
  return { idle: p * alpha(pill.querySelector('#idle')), card: p * Math.max(0, ...[...pill.querySelectorAll('.layer')].map(alpha)) };
};
window.firstIdle = null;   // 안내가 처음 보인 때(페이지를 연 뒤 ms). 시험하는 PC가 느려도 달라지지 않는다.
const each = () => { if (document.querySelector('#pill')){ const s = look(); seen.push(s); if (s.idle > 0) firstIdle ??= performance.now(); } raf(each); };
raf(each);
"""


class Idle(Windows):
    def __init__(self, browser, place="tray", extra="", **settings):
        super().__init__(browser, WATCH + f"""
const invoke = __TAURI__.core.invoke;
__TAURI__.core.invoke = async (cmd, a) => {{ const r = await invoke(cmd, a); return cmd === 'get_settings' ? {json.dumps(dict(settings, place=place, ui="ko"))} : r; }};
""" + extra)

    def look(self):
        return self.pill.evaluate("look()")

    def wait_idle(self, timeout=3000):
        self.pill.wait_for_function("look().idle > .99 && !document.getAnimations().length", timeout=timeout)
        assert self.pill.locator("#idle").inner_text().strip() == TEXT

    def wait_card(self, text):
        self.pill.wait_for_function("look().card > .99 && look().idle === 0", timeout=3000)
        assert text in shown(self)

    def forget(self):
        self.pill.evaluate("seen.length = 0")

    def seen(self, key, pick):
        return self.pill.evaluate(f"Math.{pick}(...seen.map(s => s.{key}))")


def test_empty_from_start(browser):
    for place in ("tray", "desk", "widget"):
        w = Idle(browser, place)
        w.media()
        w.wait_idle()
        # 켜자마자 뜨지 않는다. 미디어를 아직 못 읽었을 수 있다.
        assert w.pill.evaluate("firstIdle") > 900
        assert w.calls("set_pill_visible")[-1] == {"visible": True}
        # 상태창은 같은 크기이고 글자는 잘리지 않으며, 버튼·막대·점이 없다
        assert w.pill.locator("#pill").bounding_box() == {"x": 0, "y": 0, "width": 280, "height": 40}
        assert w.pill.evaluate("[...document.querySelectorAll('#idle span')].every(e => e.scrollWidth <= e.clientWidth)")
        assert w.pill.locator("#pill button, #pill .bar, #pill-dots *").count() == 0
        assert not w.errors, w.errors


def test_first_media_at_start(browser):
    # 페이지 안에서 시간을 재어 보낸다. 밖에서 기다렸다 보내면 PC가 바쁠 때 안내가 먼저 뜬다.
    w = Idle(browser, extra=f"setTimeout(() => fire('media', [{json.dumps(SPOTIFY)}]), 400);")
    w.wait_card("밤 산책")
    w.pill.wait_for_timeout(1200)
    assert w.seen("idle", "max") == 0
    assert not w.errors, w.errors


def test_last_one_leaves(browser):
    w = Idle(browser)
    w.media(SPOTIFY, YOUTUBE)
    w.pill.wait_for_timeout(500)
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(1200)
    assert w.look()["idle"] == 0
    w.media()
    w.wait_idle()
    assert w.pill.locator(".layer").count() == 0
    assert {"visible": False} not in w.calls("set_pill_visible")
    assert not w.errors, w.errors


def test_paused_media_stays(browser):
    w = Idle(browser)
    w.media(dict(SPOTIFY, playing=False))
    w.wait_card("밤 산책")
    w.forget()                                   # PC가 느려 첫 미디어를 늦게 보냈으면 그 전에 안내가 떴을 수 있다
    w.pill.wait_for_timeout(1300)
    w.wait_card("밤 산책")
    assert w.seen("idle", "max") == 0
    assert not w.errors, w.errors


def test_short_gap(browser):
    w = Idle(browser)
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(500)
    w.forget()
    w.pill.evaluate("m => { fire('media', []); setTimeout(() => fire('media', [m]), 350); }", dict(SPOTIFY, id="Spotify.exe#1", title="다음 곡"))
    w.pill.wait_for_timeout(1600)
    # 안내도 빈 상태창도 보이지 않고 앞 카드에서 바로 이어진다
    assert w.seen("idle", "max") == 0 and w.seen("card", "min") > .99
    assert "다음 곡" in shown(w) and w.pill.locator(".layer").count() == 1
    assert not w.errors, w.errors


def test_buttons_of_gone_card(browser):
    w = Idle(browser)
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(300)
    w.media()
    # 사라진 카드가 잠깐 남아 있는 동안 눌러도 명령을 보내지 않는다
    x = w.pill.locator("[data-a=play]").bounding_box()["x"] + 14
    w.input("click", x)
    w.input("wheel", 120, 100)
    w.wait_idle()
    assert not w.calls("media_cmd") and not w.calls("volume_cmd")
    assert not w.errors, w.errors


def test_card_arrives(browser):
    for mode in "ABC":
        w = Idle(browser)
        w.fire(w.pill, "settings", {"place": "tray", "mode": mode})
        w.wait_idle()
        w.forget()
        # 안내는 작업이 아니므로 첫 작업은 '새 작업'으로 알리지 않고, 안내로 되돌아가지도 않는다
        w.fire(w.pill, "jobs", JOB)
        w.wait_card("압축")
        # 한 번에 바뀌지 않고 겹치며 넘어간다
        assert w.pill.evaluate("seen.some(s => s.idle > .05 && s.idle < .95) && seen.some(s => s.card > .05 && s.card < .95)")
        w.pill.wait_for_timeout(2000)
        w.wait_card("압축")
        assert not w.pill.evaluate("document.querySelector('#pill').matches('.arrive, .multi')")
        assert w.pill.locator("#pill-dots *").count() == 0
        w.input("right")
        w.settle()
        w.panel.wait_for_timeout(400)
        assert w.panel.locator(".card").count() == 1
        assert not w.errors, w.errors


def test_dismissed_job(browser):
    w = Idle(browser)
    w.fire(w.pill, "jobs", [dict(JOB[0], value=1.0)])
    w.fire(w.pill, "jobs", [])
    w.pill.wait_for_timeout(300)
    assert w.look()["idle"] == 0          # 완료 표시는 그대로 보여 준다
    w.pill.locator("[data-a=dismiss]").dispatch_event("click")
    w.wait_idle(600)                      # 직접 치운 것은 기다리지 않는다
    assert not w.errors, w.errors


def opened(w):
    w.settle()
    return [a for a in w.calls("panel_show") if a["open"]] or [s for s in ("panel", "list") if w.panel.locator("#" + s).is_visible()]


def test_inputs_in_tray(browser):
    w = Idle(browser)
    w.wait_idle()
    for kind in ("move", "click", "right", "middle"):
        for x in (20, 120, 240):
            w.input(kind, x)
            assert not opened(w), (kind, x)
    # 오른쪽 클릭은 설정 메뉴를 바로 연다. 메뉴는 앱(desk.rs)이 띄운다.
    assert len(w.calls("show_menu")) == 3
    # 누르면 작업 표시줄이 활성 창이 된다. 쓰던 창으로 돌려놓지 않으면 자동 숨김이 멈춘 채로 남는다.
    w.pill.evaluate("calls.length = 0")
    w.input("click")
    w.pill.wait_for_timeout(50)
    assert w.calls("panel_show") == [{"open": False}]
    for x in (20, 120):
        for dy in (100, -100, 100):
            w.input("wheel", x, dy)
    assert not opened(w) and not w.calls("volume_cmd")
    w.wait_idle()
    w.input("leave")
    # 휠을 굴린 뒤에 온 첫 카드도 제자리에 멈춘다
    w.media(SPOTIFY)
    w.wait_card("밤 산책")
    assert not w.errors, w.errors


def test_inputs_on_desk(browser):
    for place in ("desk", "widget"):
        w = Idle(browser, place)
        w.wait_idle()
        for x in (20, 120, 240):
            w.pill.mouse.click(x, 20)
            w.pill.mouse.click(x, 20, button="right")
            w.pill.mouse.click(x, 20, button="middle")
            w.pill.mouse.wheel(0, 100)
            assert not opened(w), x
        w.wait_idle()
        assert not w.calls("panel_show") and not w.calls("volume_cmd") and not w.calls("pill_drag")
        assert len(w.calls("show_menu")) == 3
        # 안내를 잡고도 끌어서 옮긴다
        drag(w.pill, (120, 20), (127, 21), (160, 30))
        w.pill.mouse.up()
        assert w.calls("pill_drag") == [{"x": 120, "y": 20}] and not opened(w)
        assert not w.errors, w.errors


def test_quiet(browser):
    w = Idle(browser)
    w.wait_idle()
    w.pill.wait_for_timeout(500)
    w.pill.evaluate("""() => { frames = 0; window.changes = 0;
      new MutationObserver(m => changes += m.length).observe(document, {subtree:true, childList:true, attributes:true, characterData:true}); }""")
    w.pill.wait_for_timeout(1000)
    assert w.pill.evaluate("[frames, changes, document.getAnimations().length]") == [0, 0, 0]
    assert not w.errors, w.errors


def hidden(w):
    """상태창이 통째로 사라졌는지: 화면에서 흐려진 뒤 창도 숨긴다"""
    w.pill.wait_for_function("getComputedStyle(document.querySelector('#pill')).opacity === '0' && calls.findLast(c => c[0] === 'set_pill_visible')?.[1].visible === false", timeout=3000)


def test_can_hide_when_empty(browser):
    w = Idle(browser, show_idle=False)
    w.media()
    w.pill.wait_for_timeout(1500)
    assert w.seen("idle", "max") == 0 and {"visible": True} not in w.calls("set_pill_visible")
    w.media(SPOTIFY)
    w.wait_card("밤 산책")
    assert w.calls("set_pill_visible")[-1] == {"visible": True}
    # 곡 사이에 잠깐 비는 동안에는 숨지 않는다
    w.pill.evaluate("calls.length = 0")
    w.pill.evaluate("m => { fire('media', []); setTimeout(() => fire('media', [m]), 350); }", dict(SPOTIFY, id="Spotify.exe#1", title="다음 곡"))
    w.pill.wait_for_timeout(1600)
    assert {"visible": False} not in w.calls("set_pill_visible") and "다음 곡" in shown(w)
    w.media()
    hidden(w)
    assert w.seen("idle", "max") == 0 and w.pill.locator(".layer").count() == 0
    # 숨어 있다가 온 작업도 제자리에 멈춘다
    w.fire(w.pill, "jobs", JOB)
    w.wait_card("압축")
    assert w.calls("set_pill_visible")[-1] == {"visible": True}
    assert not w.errors, w.errors


def test_switching_the_option(browser):
    w = Idle(browser)
    w.wait_idle()
    w.fire(w.pill, "settings", {"place": "tray", "mode": "C", "show_idle": False})
    hidden(w)
    w.fire(w.pill, "settings", {"place": "tray", "mode": "B", "show_idle": False})   # 다른 설정을 바꿔도 그대로
    w.pill.wait_for_timeout(300)
    hidden(w)
    w.fire(w.pill, "settings", {"place": "tray", "mode": "B", "show_idle": True})
    w.wait_idle()
    assert w.calls("set_pill_visible")[-1] == {"visible": True}
    # 카드가 떠 있을 때 바꾸면 카드는 그대로
    w.media(SPOTIFY)
    w.wait_card("밤 산책")
    w.fire(w.pill, "settings", {"place": "tray", "mode": "B", "show_idle": False})
    w.pill.wait_for_timeout(300)
    w.wait_card("밤 산책")
    assert not w.errors, w.errors


def test_small_taskbar(browser):
    w = Idle(browser)
    w.pill.set_viewport_size({"width": 280, "height": 30})
    w.wait_idle()
    box = w.pill.locator("#idle span").bounding_box()
    assert box["y"] >= 0 and box["y"] + box["height"] <= 30, box
    assert not w.errors, w.errors


TESTS = [test_empty_from_start, test_first_media_at_start, test_last_one_leaves, test_paused_media_stays, test_short_gap, test_buttons_of_gone_card, test_card_arrives,
         test_dismissed_job, test_inputs_in_tray, test_inputs_on_desk, test_quiet, test_can_hide_when_empty, test_switching_the_option, test_small_taskbar]

if __name__ == "__main__":
    main(TESTS)
