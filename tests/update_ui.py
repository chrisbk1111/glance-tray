"""새 버전 알림 시험: 알림 카드, 패널의 버튼, 받는 중·설치·실패, 음악과 함께 있을 때.
새 버전을 찾고 받는 일은 앱(update.rs)이 하므로 명령을 보냈는지만 확인한다."""
from _browser import main
from idle_ui import Idle
from lang_ui import Lang
from list_ui import SPOTIFY, YOUTUBE, card
from narrow_ui import resize


def new(step="new", done=0.0, version="0.2.0-beta.20"):
    return {"version": version, "step": step, "done": done}


class Update(Idle):
    def update(self, *args, **kw):
        self.fire(self.pill, "update", new(*args, **kw))

    def open_panel(self):
        self.input("click")
        self.settle()
        self.still()

    def still(self):
        self.panel.wait_for_function("!document.getAnimations().some(a => a.playState === 'running')")

    def on(self, title):
        """지금 보는 카드가 이것이 될 때까지 기다린다"""
        self.pill.wait_for_function("t => { const e = document.querySelector('.layer:not(.off) .t1'); return document.querySelectorAll('.layer:not(.off)').length === 1 && e.textContent === t; }",
                                    arg=title, timeout=4000)

    def buttons(self):
        return self.panel.evaluate("[...document.querySelectorAll('#panel .pl:not(.off) button')].filter(b => b.checkVisibility()).map(b => b.dataset.a)")

    def press(self, a):
        self.panel.locator(f"#panel [data-a={a}]").click()
        self.settle()

    def asked(self):
        return [c["action"] for c in self.calls("update_cmd")]


NEW = "새 버전이 나왔어요"


def test_told_when_nothing_plays(browser):
    for show_idle in (True, False):
        w = Update(browser, show_idle=show_idle)
        w.media()
        w.pill.wait_for_timeout(1200)
        w.update()
        w.wait_card(NEW)
        w.on(NEW)
        assert w.pill.locator(".layer .t2").inner_text() == "버전 0.2.0-beta.20"
        # 안내를 꺼 두어 숨어 있던 상태창도 알릴 때는 나온다
        assert w.calls("set_pill_visible")[-1] == {"visible": True}
        assert w.pill.locator(".layer .bar").is_hidden(), "받기 전에는 진행 막대가 없다"
        assert not w.asked(), "누르기 전에는 아무것도 하지 않는다"
        # 나중에: 앱이 카드를 거둔다
        w.fire(w.pill, "update", None)
        w.pill.wait_for_timeout(600)
        assert w.pill.locator(".layer").count() == 0
        assert w.calls("set_pill_visible")[-1] == {"visible": show_idle}
        assert not w.errors, w.errors


def test_later_from_the_taskbar(browser):
    # 작업 표시줄 안에서는 앱이 넘겨 준 입력으로 누른다
    w = Update(browser)
    w.media()
    w.update()
    w.wait_card(NEW)
    w.pill.wait_for_timeout(500)
    b = w.pill.locator(".layer [data-a=later]").bounding_box()
    w.input("click", b["x"] + b["width"] / 2)
    assert w.asked() == ["later"]
    assert not w.errors, w.errors


def test_panel(browser):
    w = Update(browser)
    w.media()
    w.update()
    w.wait_card(NEW)
    w.open_panel()
    text = w.panel.locator("#panel").inner_text()
    assert "Glance Tray" in text and NEW in text and "0.2.0-beta.20" in text and "설정은 그대로" in text, text
    assert w.buttons() == ["notes", "later", "start"]
    w.press("notes")
    # 답이 오기 전에 두 번 눌러도 한 번만 시킨다
    id = w.panel.locator("#panel .pl").get_attribute("data-id")
    for _ in range(2):
        w.fire(w.pill, "ui-action", {"id": id, "a": "start"})
    assert w.asked() == ["notes", "start"]
    # 받는 중: 누를 것이 없고 얼마나 받았는지 보인다
    w.update("getting", .43)
    w.settle()
    w.still()
    assert "새 버전을 받는 중" in w.panel.locator("#panel").inner_text() and "43%" in w.panel.locator("#panel").inner_text()
    assert w.buttons() == [] and w.panel.locator("#panel .f-track").is_visible()
    assert w.pill.locator(".layer .t2").inner_text() == "43%" and w.pill.locator(".layer .bar").is_visible()
    assert w.pill.locator(".layer .ctl button").count() == 0
    w.update("starting", 1.0)
    w.settle()
    assert "설치하는 중" in w.panel.locator("#panel").inner_text() and w.buttons() == []
    # 안 되면 다시 하거나 직접 받게 한다
    w.update("failed")
    w.settle()
    w.still()
    assert "업데이트하지 못했어요" in w.panel.locator("#panel").inner_text()
    assert w.buttons() == ["notes", "later", "start"]
    assert w.panel.locator("#panel [data-a=start]").inner_text() == "다시 하기"
    assert w.panel.locator("#panel [data-a=notes]").inner_text() == "GitHub에서 받기"
    w.press("start")
    assert w.asked() == ["notes", "start", "start"]
    assert w.panel.evaluate("document.querySelector('#panel-stack').offsetHeight >= document.querySelector('#panel .pl').offsetHeight + 8"), "패널 높이"
    assert not w.errors, w.errors


def test_music_comes_first(browser):
    # 알림만 있다가 음악이 나오면 음악을 보여 준다. 알림은 옆 카드로 남는다.
    w = Update(browser)
    w.media()
    w.update()
    w.wait_card(NEW)
    w.media(SPOTIFY)
    w.on("밤 산책")
    assert w.pill.locator(".layer").count() == 2
    w.media(SPOTIFY, YOUTUBE)
    w.pill.wait_for_timeout(400)
    w.on("밤 산책")
    w.media()
    w.on(NEW)
    assert not w.errors, w.errors


def test_music_does_not_take_what_you_read(browser):
    # 알림 패널을 열어 두었거나 받는 중이면 그대로 둔다
    w = Update(browser)
    w.media()
    w.update()
    w.wait_card(NEW)
    w.open_panel()
    w.media(SPOTIFY)
    w.settle(700)
    w.on(NEW)
    assert not w.errors, w.errors
    w = Update(browser)
    w.media()
    w.update("getting", .1)
    w.wait_card("새 버전을 받는 중")
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(700)
    w.on("새 버전을 받는 중")
    assert not w.errors, w.errors


def test_shown_for_a_moment(browser):
    # 음악을 보던 중이면 잠깐 보여 주고 돌아온다. 끝날 때까지 보여 주는 설정(A)이어도 알림은 끝이 없으므로 같다.
    for mode in ("C", "A"):
        w = Update(browser, mode=mode)
        w.media(SPOTIFY)
        w.wait_card("밤 산책")
        w.update()
        w.on(NEW)
        w.on("밤 산책")
        assert w.pill.locator(".layer").count() == 2
        assert not w.errors, w.errors
    w = Update(browser, mode="B")
    w.media(SPOTIFY)
    w.wait_card("밤 산책")
    w.update()
    w.pill.wait_for_timeout(700)
    w.on("밤 산책")
    assert w.pill.locator(".seg-i.new").count() == 1
    # 받는 정도가 바뀌어도 보던 카드를 바꾸지 않는다
    w.update("getting", .5)
    w.pill.wait_for_timeout(500)
    w.on("밤 산책")
    assert not w.errors, w.errors


def test_in_the_list(browser):
    w = Update(browser)
    w.media(SPOTIFY)
    w.wait_card("밤 산책")
    w.update()
    w.input("right")
    w.settle(300)
    assert w.panel.locator(".card").count() == 2
    assert NEW in card(w, 1).inner_text()
    card(w, 1).locator("[data-a=later]").click()
    w.settle()
    assert w.asked() == ["later"]
    # 휠은 음량이 아니다
    card(w, 1).hover()
    w.panel.mouse.wheel(0, 100)
    w.settle()
    assert not w.calls("volume_cmd")
    assert not w.errors, w.errors


def test_narrow(browser):
    w = Update(browser)
    w.media()
    w.update()
    w.wait_card(NEW)
    resize(w, 132)
    w.pill.wait_for_timeout(400)
    b = w.pill.locator(".layer [data-a=later]").bounding_box()
    assert b["width"] == 28 and b["x"] + b["width"] <= 132, b
    assert not w.errors, w.errors


def test_both_languages(browser):
    for ui, words in {"ko": (NEW, "업데이트", "나중에", "바뀐 점 보기"), "en": ("A new version is out", "Update", "Later", "What's new")}.items():
        w = Lang(browser, ui)
        w.media()
        w.fire(w.pill, "update", new())
        w.pill.wait_for_timeout(800)
        w.input("click")
        w.check("새 버전", *words)
        for step in ("getting", "starting", "failed"):
            w.fire(w.pill, "update", new(step, .5))
            w.check(step)
        assert not w.clipped, w.clipped
        assert not w.errors, w.errors


TESTS = [test_told_when_nothing_plays, test_later_from_the_taskbar, test_panel, test_music_comes_first, test_music_does_not_take_what_you_read,
         test_shown_for_a_moment, test_in_the_list, test_narrow, test_both_languages]

if __name__ == "__main__":
    main(TESTS)
