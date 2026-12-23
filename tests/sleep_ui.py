"""잠들기 타이머의 화면 시험: 남은 시간이 보이는지, 패널에서 끌 수 있는지. 시간을 재고 재생을 멈추는 것은 앱(sleep.rs, media.rs)이 하고 app_test.py가 본다."""
from _browser import main
from list_ui import SPOTIFY, YOUTUBE, Windows, media

FOOT = "[...document.querySelectorAll('#panel .foot')].find(e => e.checkVisibility({ opacityProperty:true, visibilityProperty:true }))"


class Sleep(Windows):
    def timer(self, seconds):
        self.fire(self.pill, "sleep", seconds)

    def open_panel(self, *items):
        self.media(*items)
        self.settle()
        self.input("click")
        self.settle()
        self.panel.wait_for_function("!document.getAnimations().some(a => a.playState === 'running')")

    def foot(self, js):
        return self.panel.evaluate(f"(foot => {js})({FOOT})")

    def subtitle(self):
        return self.pill.evaluate("[...document.querySelectorAll('.layer:not(.off) .t2')].at(-1).textContent")


NAP = "(b => b && !b.hidden ? b.textContent.trim() : '')(foot.querySelector('[data-a=wake]'))"


def test_time_left_in_the_panel(browser):
    w = Sleep(browser)
    w.open_panel(YOUTUBE)
    assert w.foot(NAP) == ""
    w.timer(30 * 60)
    w.settle()
    assert w.foot(NAP) == "30분 뒤 일시정지"
    w.timer(29 * 60 - 5)
    w.settle()
    assert w.foot(NAP) == "29분 뒤 일시정지"
    # 다 들어간다. 숨기기와 끄기도 그대로 있다.
    assert w.foot("foot.scrollWidth <= foot.clientWidth && [...foot.children].every(e => e.scrollWidth <= e.clientWidth + 1)")
    assert w.foot("[...foot.querySelectorAll('button')].filter(b => !b.hidden).map(b => b.dataset.a)") == ["wake", "hide", "quit"]
    w.timer(None)
    w.settle()
    assert w.foot(NAP) == ""
    assert not w.errors, w.errors


def test_turn_off_from_the_panel(browser):
    w = Sleep(browser)
    w.open_panel(YOUTUBE)
    w.timer(15 * 60)
    w.settle()
    w.panel.locator("#panel [data-a=wake]").click()
    w.settle()
    assert w.calls("sleep_cmd") == [{"minutes": 0}] and w.foot(NAP) == ""
    assert not w.calls("media_cmd"), "타이머만 끈다"
    assert not w.errors, w.errors


def test_long_app_name_still_fits(browser):
    w = Sleep(browser)
    w.open_panel(media("P#0", "아주 긴 이름의 동영상 재생 프로그램 플레이어", "노래"))
    w.timer(120 * 60)
    w.settle()
    assert w.foot(NAP) == "120분 뒤 일시정지"
    assert w.foot("foot.scrollWidth <= foot.clientWidth"), "끄기 버튼이 밀려나지 않는다"
    assert not w.errors, w.errors


def test_last_minute_shows_in_the_taskbar(browser):
    w = Sleep(browser)
    w.media(dict(SPOTIFY, artist="가수"))
    w.settle()
    w.timer(62)
    w.pill.wait_for_timeout(300)
    assert w.subtitle() == "가수"
    w.pill.wait_for_function("[...document.querySelectorAll('.layer .t2')].some(e => /^5\\d초 뒤 일시정지$/.test(e.textContent))", timeout=5000)
    # 이미 멈춘 카드에는 알릴 것이 없다
    w.media(dict(SPOTIFY, artist="가수", playing=False))
    w.pill.wait_for_timeout(200)
    assert w.subtitle() == "가수"
    w.media(dict(SPOTIFY, artist="가수"))
    w.timer(None)
    w.pill.wait_for_timeout(300)
    assert w.subtitle() == "가수"
    assert not w.errors, w.errors


def test_goes_back_to_normal_when_time_is_up(browser):
    w = Sleep(browser)
    w.media(dict(SPOTIFY, artist="가수"))
    w.settle()
    w.timer(1)
    w.pill.wait_for_function("[...document.querySelectorAll('.layer .t2')].some(e => e.textContent === '1초 뒤 일시정지')", timeout=3000)
    # 앱이 멈췄다고 알리기 전에 0초나 음수를 보여 주지 않는다
    w.pill.wait_for_timeout(1500)
    assert w.subtitle() == "1초 뒤 일시정지"
    w.media(dict(SPOTIFY, artist="가수", playing=False))
    w.timer(None)
    w.pill.wait_for_timeout(200)
    assert w.subtitle() == "가수"
    assert not w.errors, w.errors


TESTS = [test_time_left_in_the_panel, test_turn_off_from_the_panel, test_long_app_name_still_fits, test_last_minute_shows_in_the_taskbar, test_goes_back_to_normal_when_time_is_up]

if __name__ == "__main__":
    main(TESTS)
