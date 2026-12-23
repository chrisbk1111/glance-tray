"""작업 표시줄에 자리가 모자라 상태창이 좁아졌을 때(place.rs)의 화면 시험.
폭 132~280px에서 아이콘·제목·재생 버튼이 온전한지, 휠과 클릭이 맞는 곳에 가는지, 목록이 화면 밖으로 나가지 않는지 본다."""
from _browser import main
from list_ui import Windows, SPOTIFY, YOUTUBE
from desk_ui import JOB

LONG = dict(SPOTIFY, title="아주 길어서 도저히 한 번에 다 들어가지 않는 노래 제목", artist="이름이 긴 가수와 함께 부른 다른 가수들")
LEAST = 132      # lib.rs의 PILL_LEAST

# 보이는 카드의 각 부분 자리. 버튼은 보이는 것만.
PARTS = """(() => {
  const at = e => { const r = e.getBoundingClientRect(); return [r.left, r.right]; };
  const c = [...document.querySelectorAll('#pill .layer')].find(e => !e.classList.contains('off'));
  return { pill: at(document.querySelector('#pill')), ico: at(c.querySelector('.ico')), txt: at(c.querySelector('.txt')), bar: at(c.querySelector('.bar')),
    buttons: [...c.querySelectorAll('.ctl button')].filter(e => e.offsetWidth).map(e => [e.dataset.a, ...at(e)]) };
})()"""


def resize(w, width, height=40):
    w.pill.set_viewport_size({"width": width, "height": height})
    w.pill.wait_for_timeout(60)
    # 버튼이 접히고 펴지는 움직임이 끝날 때까지
    w.pill.wait_for_function("() => !document.querySelector('#pill').getAnimations({ subtree: true }).some(a => a.transitionProperty && a.playState === 'running')")


def test_everything_fits(browser):
    w = Windows(browser)
    w.media(LONG)
    w.pill.wait_for_timeout(500)
    for height in (40, 30):
        for width in (280, 260, 230, 229, 187, 150, LEAST):
            resize(w, width, height)
            p = w.pill.evaluate(PARTS)
            what = f"{width}x{height} {p}"
            assert p["pill"] == [0, width], what
            assert p["ico"][0] >= 10 and p["ico"][1] <= p["txt"][0], what
            assert p["txt"][1] - p["txt"][0] >= 40, f"제목이 너무 좁다 {what}"
            assert p["txt"][1] <= p["buttons"][0][1], what
            assert all(b[2] - b[1] == 28 and b[2] <= width for b in p["buttons"]), what
            assert [b[0] for b in p["buttons"]] == (["prev", "play", "next"] if width >= 230 else ["play"]), what
            assert p["bar"][1] <= width - 10, what
    assert not w.errors, w.errors


def test_progress_bar_length(browser):
    w = Windows(browser)
    w.media(dict(LONG, position=100, duration=200, playing=False))
    w.pill.wait_for_timeout(500)
    for width in (280, 187, 280, 150):
        resize(w, width)
        w.pill.wait_for_timeout(200)
        # 절반까지 재생했으면 막대도 절반 (폭이 바뀐 뒤에도)
        got = w.pill.evaluate("(b => b.querySelector('i').getBoundingClientRect().width / b.getBoundingClientRect().width)(document.querySelector('#pill .bar'))")
        assert abs(got - .5) < .02, (width, got)


def test_input_goes_to_the_right_place(browser):
    w = Windows(browser)
    w.media(dict(SPOTIFY, buttons=None), YOUTUBE)
    w.pill.wait_for_timeout(500)
    resize(w, 187)
    shown = lambda: w.pill.evaluate("[...document.querySelectorAll('#pill .layer:not(.off)')].map(e => e.dataset.id)")
    first = shown()
    volume = lambda: len(w.calls("volume_cmd"))
    # 제목 위 휠은 음량
    w.input("wheel", x=100, dy=-100)
    w.pill.wait_for_timeout(50)
    assert volume() == 1
    # 재생 버튼 위 휠은 아무 일도 없다
    w.input("wheel", x=187 - 20, dy=-100)
    w.pill.wait_for_timeout(50)
    assert volume() == 1
    # 재생 버튼
    w.input("click", x=187 - 20)
    w.pill.wait_for_timeout(50)
    assert [c["action"] for c in w.calls("media_cmd")] == ["toggle"]
    # 아이콘 위 휠은 카드 넘기기
    for dy in (-100, 100):
        w.input("wheel", x=20, dy=dy)
        w.pill.wait_for_timeout(900)
        if shown() != first:
            break
    assert shown() != first and volume() == 1
    # 온전한 크기에서는 그대로: 세 버튼의 왼쪽까지가 제목
    resize(w, 280)
    w.input("wheel", x=185, dy=-100)
    w.pill.wait_for_timeout(50)
    assert volume() == 2
    w.input("wheel", x=192, dy=-100)
    w.pill.wait_for_timeout(50)
    assert volume() == 2
    assert not w.errors, w.errors


def test_job_keeps_its_first_button(browser):
    w = Windows(browser)
    w.fire(w.pill, "jobs", [dict(JOB[0], info=dict(win=1, token="1:t", title="옮기는 중", item="", itemPath="", to="", remaining="", timeLeft="",
                                                speed="", paused=False, canPause=True, canCancel=True, **{"from": ""}))])
    w.pill.wait_for_timeout(600)
    for width, buttons in ((280, ["pause", "cancel"]), (187, ["pause"]), (LEAST, ["pause"])):
        resize(w, width)
        p = w.pill.evaluate(PARTS)
        assert [b[0] for b in p["buttons"]] == buttons, (width, p)
        assert p["txt"][1] - p["txt"][0] >= 40, (width, p)


def test_idle_text_is_not_cut(browser):
    w = Windows(browser)
    w.media()
    w.pill.wait_for_timeout(1500)
    for ui in ("ko", "en"):
        w.fire(w.pill, "settings", {"place": "tray", "ui": ui})
        says = {"ko": ("재생 중인 미디어가 없어요", "재생 없음"), "en": ("Nothing is playing", "No media")}[ui]
        for width in (280, 215, 200, 187, 150, LEAST, 280):
            resize(w, width)
            s = w.pill.evaluate("(e => [e.textContent, e.scrollWidth, e.clientWidth])(document.querySelector('#idle span'))")
            assert s[1] <= s[2] and s[0] in says, (ui, width, s)
            assert s[0] == says[0] or width < 230, "자리가 있으면 온전한 문구"
        assert s[0] == says[0], "다시 넓어지면 온전한 문구"


def test_list_opens_over_the_pill_and_stays_inside(browser):
    w = Windows(browser)
    w.media(SPOTIFY, YOUTUBE)
    w.pill.wait_for_timeout(300)
    w.input("right")
    w.settle(50)
    w.panel.wait_for_timeout(700)      # 펼쳐지는 동안에는 카드가 작다
    # at: 상태창이 패널 창(360px) 안에서 어디에 얼마나 넓게 있는지
    for at, left in (({"x": 86.5, "w": 187}, 40), ({"x": 114, "w": 132}, 40), ({"x": 40, "w": 280}, 40), ({"x": 80, "w": 280}, 80), ({"x": 0, "w": 280}, 0),
                     ({"x": 173, "w": 187}, 80), ({"x": 0, "w": 187}, 0)):
        w.panel.evaluate("p => fire('ui-move', p)", {**at, "room": 900, "below": False})
        b = w.panel.locator(".card").first.bounding_box()
        assert b["x"] == left and b["width"] == 280, (at, b)


def test_beside_the_taskbar_it_is_opaque(browser):
    w = Windows(browser)
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(300)
    solid = lambda: w.pill.evaluate("+getComputedStyle(document.querySelector('#pill')).backgroundColor.split(',')[3].replace(')','')")
    assert solid() < .5
    # 작업 표시줄에 자리가 없어 그 옆에 떠 있을 때. 입력은 여전히 앱이 넘겨 준 것만 쓴다.
    w.fire(w.pill, "pill-away", True)
    w.pill.wait_for_timeout(400)
    assert solid() > .9
    w.fire(w.pill, "settings", {"place": "tray", "ui": "ko"})
    assert solid() > .9
    w.fire(w.pill, "pill-away", False)
    w.pill.wait_for_timeout(400)
    assert solid() < .5


if __name__ == "__main__":
    main([test_everything_fits, test_progress_bar_length, test_input_goes_to_the_right_place, test_job_keeps_its_first_button, test_idle_text_is_not_cut,
          test_list_opens_over_the_pill_and_stays_inside, test_beside_the_taskbar_it_is_opaque])
