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


def test_clock_of_a_broadcast_is_not_elapsed_time(browser):
    """BBC 같은 생방송은 위치에 지금 시각(1970년부터 센 초)을 적는다. 497,000시간이라고 보여 주지 않는다."""
    w = opened(browser, SPOTIFY | {"duration": 0, "canSeek": False, "position": 1_798_580_769})
    assert w.panel.locator(".cur").inner_text() == ""
    w.media(SPOTIFY | {"key": "b", "duration": 0, "canSeek": False, "position": 100, "playing": False})
    w.settle()
    assert w.panel.locator(".cur").inner_text() == "1:40"
    assert not w.errors, w.errors


def test_close_button_fits_with_a_long_name(browser):
    """이름이 긴 프로그램의 끄기 버튼이 패널 밖으로 밀려나지 않는다. 다 들어가지 않으면 이름을 빼고 '끄기'만 쓴다."""
    fits = "e => e.scrollWidth <= e.clientWidth && e.getBoundingClientRect().right <= document.querySelector('#panel').getBoundingClientRect().right - 10"
    for name, short in ("Some Media Player With An Unusually Long Program Name", True), ("가나다라마바사 아자차카타파하 가나다라마바사 아자차", True), ("Windows PowerShell ISE", False):
        w = opened(browser, SPOTIFY | {"name": name})
        b = w.panel.locator(".foot [data-a=quit]")
        assert b.evaluate(fits), (name, b.inner_text())
        assert (name not in b.inner_text()) == short, b.inner_text()
        w = Windows(browser)
        w.fire(w.pill, "jobs", [{"key": "a", "app": "setup.exe", "name": name, "value": .4, "info": None}])
        w.settle()
        w.input("click")
        w.settle()
        w.panel.wait_for_timeout(500)
        b = w.panel.locator(".f-btns [data-a=quit]")
        assert b.evaluate(fits) and b.evaluate("e => e.scrollHeight <= e.clientHeight"), (name, b.inner_text())
        assert not w.errors, w.errors


def test_site_installed_as_an_app_says_whose_volume(browser):
    """앱으로 설치한 사이트의 음량은 브라우저 전체에 적용된다. 이름과 끄기는 앱의 것이다."""
    w = opened(browser, SPOTIFY | {"name": "YouTube Music", "within": "Chrome"})
    foot = w.panel.locator(".foot")
    assert foot.locator("span").inner_text() == "음량은 Chrome 전체에 적용돼요"
    assert foot.locator("span").evaluate("e => e.scrollWidth <= e.clientWidth")
    assert foot.locator("[data-a=quit]").inner_text() == "끄기"
    foot.locator("[data-a=quit]").click()
    w.settle()
    assert w.calls("close_cmd")[0]["appId"] == "Spotify"
    assert not w.errors, w.errors


def test_hint_for_hidden_app_is_not_cut(browser):
    """숨긴 앱을 되돌리는 곳은 1.8초만 보이므로 잘리면 안 된다. 그동안 끄기 버튼에서 앱 이름을 뺀다."""
    w = opened(browser, SPOTIFY | {"name": "Windows Media Player"})
    assert w.panel.locator(".foot [data-a=quit]").inner_text() == "Windows Media Player 끄기"
    w.panel.locator("#panel [data-a=hide]").click()
    w.settle(50)
    hint = w.panel.locator(".foot span")
    assert "알림 영역" in hint.inner_text() and hint.evaluate("e => e.scrollWidth <= e.clientWidth"), hint.inner_text()
    assert w.panel.locator(".foot [data-a=quit]").inner_text() == "끄기"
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
    main([test_height_follows_the_card_that_takes_the_first_place, test_time_runs_without_a_length, test_clock_of_a_broadcast_is_not_elapsed_time, test_close_button_fits_with_a_long_name, test_site_installed_as_an_app_says_whose_volume, test_hint_for_hidden_app_is_not_cut, test_app_waits_until_everything_listens, test_only_the_left_button_seeks])
