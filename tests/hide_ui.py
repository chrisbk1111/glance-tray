"""앱 카드 숨기기 시험: 패널에서 숨기기, 숨긴 앱만 재생 중일 때의 안내, 메뉴에서 다시 보이기(설정이 바뀌어 온다). 재생에는 손대지 않는다."""
import json
from _browser import main
from desk_ui import JOB
from idle_ui import Idle
from list_ui import LECTURE, SPOTIFY, TWITCH, YOUTUBE

ONLY_HIDDEN = "숨긴 앱만 재생 중이에요"
PIXEL = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHdpZHRoPSc5JyBoZWlnaHQ9JzknPjxyZWN0IHdpZHRoPSc5JyBoZWlnaHQ9JzknIGZpbGw9JyMwYTcnLz48cmVjdCB3aWR0aD0nNCcgaGVpZ2h0PSc5JyBmaWxsPScjYTA3Jy8+PC9zdmc+"


class Hide(Idle):
    def hide(self, *apps):
        """메뉴나 패널이 바꾼 설정이 앱에서 온다"""
        self.fire(self.pill, "settings", {"place": "tray", "ui": "ko", "hidden": [{"app": a, "name": n} for a, n in apps]})

    def open_panel(self):
        self.input("click")
        self.settle()
        self.panel.wait_for_function("!document.getAnimations().some(a => a.playState === 'running')")

    def shows(self, *titles):
        """카드가 이것뿐일 때까지 기다린다 (사라지는 카드는 흐려진 뒤에 없어진다)"""
        self.pill.wait_for_function("t => JSON.stringify([...document.querySelectorAll('.layer .t1')].map(e => e.textContent).sort()) === t",
                                    arg=json.dumps(sorted(titles), ensure_ascii=False, separators=(",", ":")), timeout=3000)

    def idle_says(self, text):
        self.pill.wait_for_function("t => look().idle > .99 && document.querySelector('#idle').innerText.trim() === t", arg=text, timeout=3000)


def test_hide_from_the_panel(browser):
    # 안내를 읽을 시간은 시험이 정한다. PC가 느려도 달라지지 않게.
    w = Hide(browser, extra="const later = setTimeout; window.setTimeout = (f, ms, ...a) => ms === 1800 ? (window.read = f, 0) : later(f, ms, ...a);")
    w.media(SPOTIFY, LECTURE)
    w.settle()
    w.open_panel()
    b = w.panel.locator('#panel [data-a=hide][title="Chrome 숨기기"]')
    assert b.get_attribute("aria-label") == "Chrome 숨기기"
    b.click()
    w.settle()
    # 되돌리는 곳을 먼저 알려 주고 조금 뒤에 숨긴다
    assert "알림 영역 메뉴" in w.panel.evaluate("[...document.querySelectorAll('.foot span')].map(e => e.textContent).join()") and not w.calls("hide_app")
    assert b.is_hidden(), "안내가 나오는 동안에는 자리를 비운다"
    w.pill.evaluate("read()")
    assert w.calls("hide_app") == [{"appId": "Chrome", "name": "Chrome"}]
    w.hide(("Chrome", "Chrome"))
    w.settle()
    w.shows("밤 산책")
    # 패널은 남은 카드로 이어지고, 재생은 건드리지 않는다
    assert w.panel.locator("#panel").is_visible() and not w.calls("media_cmd") and not w.calls("close_cmd")
    assert not w.errors, w.errors


def test_close_instead_of_hide(browser):
    # 숨기려다 끄기를 누르면 끄기만 한다
    w = Hide(browser)
    w.media(SPOTIFY)
    w.settle()
    w.open_panel()
    w.panel.locator("#panel [data-a=hide]").click()
    w.settle()
    w.panel.locator("#panel [data-a=quit]").click()
    w.settle()
    w.pill.wait_for_timeout(2500)
    assert len(w.calls("close_cmd")) == 1 and not w.calls("hide_app")
    assert not w.errors, w.errors


def test_only_hidden_apps_play(browser):
    w = Hide(browser, hidden=[{"app": "Spotify", "name": "Spotify"}])
    w.media(SPOTIFY)
    w.idle_says(ONLY_HIDDEN)
    w.shows()
    # 멈춰 있거나 꺼지면 평소 안내
    w.media(dict(SPOTIFY, playing=False))
    w.idle_says("재생 중인 미디어가 없어요")
    w.media(SPOTIFY)
    w.idle_says(ONLY_HIDDEN)
    w.media()
    w.idle_says("재생 중인 미디어가 없어요")
    # 다른 앱과 파일 작업은 그대로 보인다
    w.media(SPOTIFY, LECTURE)
    w.wait_card("3강")
    w.shows("3강")
    w.fire(w.pill, "jobs", [dict(JOB[0], app="Spotify")])
    w.shows("3강", "압축 작업 중")
    assert not w.errors, w.errors


def test_hidden_app_leaves_no_window(browser):
    # '재생 중이 아닐 때도 보이기'를 껐으면 숨긴 앱만 있을 때도 상태창이 숨는다
    w = Hide(browser, show_idle=False, hidden=[{"app": "Spotify", "name": "Spotify"}])
    w.media(SPOTIFY)
    w.pill.wait_for_function("calls.some(c => c[0] === 'set_pill_visible' && !c[1].visible)", timeout=4000)
    assert not w.errors, w.errors


def test_show_again(browser):
    w = Hide(browser)
    w.media(SPOTIFY, LECTURE)
    w.fire(w.pill, "media-art", {"id": SPOTIFY["id"], "key": SPOTIFY["key"], "art": PIXEL})
    w.settle()
    w.hide(("Spotify", "Spotify"))
    w.media(SPOTIFY, LECTURE)
    w.shows("3강")
    w.hide()
    w.shows("3강", "밤 산책")
    # 앱은 그림을 바뀔 때만 보내므로, 숨어 있는 동안에도 갖고 있어야 한다
    w.pill.evaluate("fire('ui-action', { id: [...document.querySelectorAll('.layer')].find(e => e.textContent.includes('밤 산책')).dataset.id, a: 'goto' })")
    w.pill.wait_for_timeout(500)
    w.input("click")
    w.settle()
    assets = w.pill.evaluate("(fire('ui-hello'), sent.filter(e => e[0] === 'ui-assets').at(-1)[1])")
    assert assets["arts"][SPOTIFY["id"]]["url"].startswith("data:image/")
    assert not w.errors, w.errors


def test_browser_hides_all_its_tabs(browser):
    # 확장 프로그램이 알려 준 탭과 Windows가 알려 준 재생은 앱 ID가 다르지만 같은 브라우저다
    w = Hide(browser)
    w.media(SPOTIFY, YOUTUBE, TWITCH, dict(LECTURE, id="F0DC#0", app="F0DC", name="Zen"))
    w.settle()
    w.hide(("C:\\Zen\\zen.exe", "Zen"))
    w.shows("밤 산책")
    assert not w.errors, w.errors


TESTS = [test_hide_from_the_panel, test_close_instead_of_hide, test_only_hidden_apps_play, test_hidden_app_leaves_no_window, test_show_again, test_browser_hides_all_its_tabs]

if __name__ == "__main__":
    main(TESTS)
