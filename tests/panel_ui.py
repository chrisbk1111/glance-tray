"""패널에서 드물게 어긋나던 것들. Windows 앱에 연결하지 않는다."""
from list_ui import SPOTIFY, Windows
from _browser import main

HEIGHT = "[parseFloat(document.querySelector('#panel-stack').style.height), [...document.querySelectorAll('.pl:not(.off)')].map(e => e.offsetHeight + 10)]"


def opened(browser, *items):
    w = Windows(browser)
    w.media(*items)
    w.pill.wait_for_timeout(100)
    w.input("click")
    w.settle()
    w.panel.wait_for_timeout(500)
    return w


def test_height_follows_the_card_that_takes_the_first_place(browser):
    """맨 앞 카드가 사라지면 뒤의 카드가 같은 자리로 온다. 자리 번호는 같아도 높이는 새 카드에 맞춰야 한다."""
    w = opened(browser, SPOTIFY)
    w.fire(w.pill, "jobs", [{"key": "a", "app": "copy.exe", "name": "복사", "value": .4, "info": None}])
    w.settle()
    w.input("wheel", x=20, dy=-100)             # 새 작업이 나와 있으므로 음악으로 돌아간다
    w.settle()
    w.panel.wait_for_timeout(700)
    before = w.panel.evaluate(HEIGHT)
    w.media()
    w.settle()
    w.panel.wait_for_timeout(700)
    w.settle()
    after = w.panel.evaluate(HEIGHT)
    assert after[1] and after[0] == after[1][-1], (before, after)
    assert before[0] != after[0], "두 카드의 높이가 같으면 시험이 되지 않는다"
    assert not w.errors, w.errors


def test_time_runs_without_a_length(browser):
    """길이를 모르는 생방송도 흐른 시간은 고르게 센다"""
    w = opened(browser, SPOTIFY | {"duration": 0, "canSeek": False, "position": 100})
    w.pill.wait_for_timeout(3000)
    w.settle()
    now = w.panel.locator(".cur").inner_text()
    assert now in ("1:43", "1:44", "1:45", "1:46"), now
    assert w.panel.locator(".len").inner_text() == ""
    assert not w.errors, w.errors


SLOW = """
window.waiting = 0; window.told = null;
{ const listen = __TAURI__.event.listen, invoke = __TAURI__.core.invoke;
  __TAURI__.event.listen = async (e, f) => { waiting++; await new Promise(ok => setTimeout(ok, 400)); listen(e, f); waiting--; };
  __TAURI__.core.invoke = async (cmd, a) => { if (cmd === 'screen_ready') told = waiting; return invoke(cmd, a); }; }
"""


def test_app_waits_until_everything_listens(browser):
    """아이콘과 그림은 한 번만 온다. 들을 준비가 다 된 뒤에 앱에 알려야 켠 직후의 것을 놓치지 않는다."""
    w = Windows(browser, SLOW)
    w.pill.wait_for_function("told !== null")
    assert w.pill.evaluate("told") == 0
    w.panel.wait_for_timeout(600)
    assert w.panel.evaluate("told") is None, "패널 창은 알리지 않는다"
    assert not w.errors, w.errors


def test_only_the_left_button_seeks(browser):
    w = opened(browser, SPOTIFY)
    bar = w.panel.locator(".s-track").bounding_box()
    at = {"clientX": bar["x"] + bar["width"] * .8, "clientY": bar["y"] + 1, "bubbles": True, "pointerId": 1}
    press = """([at, button]) => { const b = document.querySelector('.s-track'); b.setPointerCapture = () => {};
      b.dispatchEvent(new PointerEvent('pointerdown', { ...at, button })); b.dispatchEvent(new PointerEvent('lostpointercapture', { ...at, button })); }"""
    seeks = lambda: [c["value"] for c in w.calls("media_cmd") if c["action"] == "seek"]
    for button in (2, 1):
        w.panel.evaluate(press, [at, button])
        w.settle()
        assert not seeks(), button
    w.panel.evaluate(press, [at, 0])
    w.settle()
    assert len(seeks()) == 1 and abs(seeks()[0] - 160) < 1, seeks()
    assert not w.errors, w.errors


if __name__ == "__main__":
    main([test_height_follows_the_card_that_takes_the_first_place, test_time_runs_without_a_length, test_app_waits_until_everything_listens, test_only_the_left_button_seeks])
