"""자리에 다 들어가지 않는 제목과 가수가 천천히 흘러가는지. 들어가면 가만히 있고, 보이지 않는 곳에서는 멈춘다."""
from _browser import main
from list_ui import SPOTIFY, YOUTUBE, Windows, media
from ride_ui import STILL
from title_ui import ARABIC

TITLE, ARTIST = "아주 길어서 도저히 한 번에 다 들어가지 않는 노래 제목 🌧️ (Live at Somewhere)", "이름이 긴 가수와 함께 부른 다른 가수들 그리고 또 다른 가수"
LONG = dict(SPOTIFY, title=TITLE, artist=ARTIST)
# 줄 하나의 모습: 옮긴 거리, 첫 글자가 보이는지, 흐르는 중인지
LINE = """e => {
  const box = e.getBoundingClientRect(), span = e.firstElementChild, text = span.firstChild, r = document.createRange();
  const at = i => { r.setStart(text, i); r.setEnd(text, i + 1); return r.getBoundingClientRect(); };
  const a = at(0), z = at(text.length - 1), m = getComputedStyle(span).transform;
  return { x: m === 'none' ? 0 : new DOMMatrix(m).e, first: a.left >= box.left - .6 && a.right <= box.right + .6, last: z.left >= box.left - .6 && z.right <= box.right + .6,
    moving: span.getAnimations().some(x => x.playState === 'running'), flows: e.classList.contains('flow'), text: e.textContent, start: at(0).left - box.left, box: box.width };
}"""
MOVING = "() => document.getAnimations().filter(a => a.playState === 'running' && a.effect.target.parentElement?.classList.contains('line')).length"
CARD = "#pill .layer:not(.off) "


def line(page, css):
    return page.locator(css).first.evaluate(LINE)


def start(browser, m=LONG, extra="", width=280):
    w = Windows(browser, extra)
    w.pill.set_viewport_size({"width": width, "height": 40})
    w.media(m)
    return w


def test_short_titles_stay_still(browser):
    w = start(browser, dict(SPOTIFY, title="밤 산책", artist="누군가"))
    w.pill.wait_for_timeout(2600)
    for css in (".t1", ".t2"):
        x = line(w.pill, CARD + css)
        assert x["first"] and x["last"] and x["x"] == 0 and not x["moving"] and not x["flows"], x
    assert w.pill.evaluate(MOVING) == 0


def test_long_titles_flow_and_come_back(browser):
    w = start(browser)
    w.pill.wait_for_timeout(1500)
    a, b = line(w.pill, CARD + ".t1"), line(w.pill, CARD + ".t2")
    assert a["first"] and not a["last"] and a["x"] == b["x"] == 0, "처음에는 앞부분을 보이며 멈춰 있다"
    assert a["text"] == TITLE and b["text"] == ARTIST
    assert w.pill.evaluate("getComputedStyle(document.querySelector('.layer:not(.off) .t1')).textOverflow") == "clip", "말줄임표를 쓰지 않는다"
    w.pill.wait_for_function(f"() => ({MOVING})() === 2")
    w.pill.wait_for_timeout(1000)
    first = line(w.pill, CARD + ".t1")
    t0 = w.pill.evaluate("performance.now()")
    w.pill.wait_for_timeout(2000)
    a, b, t1 = line(w.pill, CARD + ".t1"), line(w.pill, CARD + ".t2"), w.pill.evaluate("performance.now()")
    speed = (first["x"] - a["x"]) / (t1 - t0) * 1000
    assert 24 <= speed <= 36, f"초당 {speed:.0f}px"
    assert a["moving"] and b["moving"] and abs(a["x"] - b["x"]) < 3, "제목과 가수가 같이 움직인다"
    # 끝까지 가면 이어져 나온 처음이 정확히 처음 자리에 온다
    jump = w.pill.evaluate("""() => { const e = document.querySelector('.layer:not(.off) .t1'), s = e.firstElementChild, a = s.getAnimations()[0];
      const r = document.createRange(); r.selectNodeContents(s.firstChild); const w = r.getBoundingClientRect().width;
      const go = new DOMMatrix(getComputedStyle(s).transform).e; a.pause(); a.currentTime = a.effect.getComputedTiming().endTime - .001;
      const end = new DOMMatrix(getComputedStyle(s).transform).e, gap = -end - w; a.play(); return [gap, s.offsetWidth / 2 + end]; }""")
    assert 24 <= jump[0] <= 60 and abs(jump[1]) <= 1, jump
    w.pill.evaluate(FINISH)
    w.pill.wait_for_timeout(700)
    a = line(w.pill, CARD + ".t1")
    assert a["first"] and a["x"] == 0 and not a["moving"], "다시 처음에서 멈춘다"
    w.pill.wait_for_function(f"() => ({MOVING})() === 2")
    assert not w.errors, w.errors


def test_updates_do_not_restart_it(browser):
    w = start(browser)
    w.pill.wait_for_function(f"() => ({MOVING})() === 2")
    w.pill.wait_for_timeout(1000)
    before = line(w.pill, CARD + ".t1")["x"]
    assert before < -20
    for i in range(5):
        w.media(dict(LONG, position=20 + i, volume={"level": 50 + i, "muted": False}))
        w.pill.wait_for_timeout(100)
    w.input("wheel", x=100, dy=-100)      # 음량 표시가 잠깐 덮는다
    w.pill.wait_for_timeout(300)
    after = line(w.pill, CARD + ".t1")
    assert after["moving"] and after["x"] < before - 15, (before, after)
    # 곡이 바뀌면 처음부터
    w.media(dict(LONG, title="다음 곡도 제목이 아주 길어서 한 번에 다 들어가지 않는다", key="next"))
    w.pill.wait_for_timeout(500)
    a, b = line(w.pill, CARD + ".t1"), line(w.pill, CARD + ".t2")
    assert a["first"] and a["x"] == b["x"] == 0 and not a["moving"] and not b["moving"], (a, b)
    w.pill.wait_for_function(f"() => ({MOVING})() === 2")
    assert not w.errors, w.errors


def test_title_is_drawn_after_switching_cards(browser):
    """가려졌던 카드로 돌아왔을 때 긴 제목만 보이지 않던 것: 카드는 보이는데 제목 글자에만 앞의 '숨김'이 남았다"""
    w = start(browser, LONG)
    w.media(LONG, dict(YOUTUBE, title=TITLE + " 2", artist=""))
    w.pill.wait_for_timeout(300)
    lost = []
    for i in range(60):
        w.input("wheel", x=10, dy=-100 if i % 2 else 100)
        w.pill.wait_for_timeout((420, 700, 2300)[i % 7 // 3])
        lost += w.pill.evaluate("""() => [...document.querySelectorAll('.layer:not(.off), .layer:not(.off) .txt *, .layer:not(.off) .ico *')]
          .filter(e => getComputedStyle(e).visibility !== 'visible').map(e => e.textContent)""")
    assert not lost, f"60번 중 {len(lost)}번 글자가 숨은 채였다: {lost[:3]}"
    assert not w.errors, w.errors


FINISH = "() => document.getAnimations().forEach(a => { if (a.effect.target.parentElement?.classList.contains('line')) a.finish(); })"


def test_paused_titles_rest_after_two_rounds(browser):
    """멈춘 곡은 두 바퀴만 돌고 쉰다. 마우스를 올리거나 다시 재생하면 또 흐른다."""
    w = start(browser, dict(LONG, playing=False))
    going = lambda ms: w.pill.wait_for_function(f"() => ({MOVING})() === 2", timeout=ms)
    going(4000)
    w.pill.evaluate(FINISH)
    w.pill.wait_for_timeout(3000)
    assert w.pill.evaluate(MOVING) == 0, "둘째 바퀴부터는 조금 더 오래 멈춘다"
    going(5000)
    w.pill.evaluate(FINISH)
    w.pill.wait_for_timeout(7500)
    assert w.pill.evaluate(MOVING) == 0 and line(w.pill, CARD + ".t1")["first"], "두 바퀴 뒤에는 쉰다"
    w.input("move", x=100)
    going(1500)
    w.input("leave", x=0)
    w.pill.evaluate(FINISH)
    w.pill.wait_for_timeout(7500)
    assert w.pill.evaluate(MOVING) == 0
    w.media(dict(LONG, playing=True))
    going(3000)
    assert not w.errors, w.errors


def test_playing_titles_slow_down(browser):
    """재생 중이면 계속 흐르되, 세 번째부터는 한참 쉰다. 마우스를 올리면 바로 다시 흐른다."""
    w = start(browser)
    for wait in (4000, 8000):
        w.pill.wait_for_function(f"() => ({MOVING})() === 2", timeout=wait)
        w.pill.evaluate(FINISH)
    w.pill.wait_for_timeout(8000)
    assert w.pill.evaluate(MOVING) == 0, "세 번째부터는 6초보다 오래 쉰다"
    w.input("move", x=100)
    w.pill.wait_for_function(f"() => ({MOVING})() === 2", timeout=1500)
    assert not w.errors, w.errors


def test_only_the_visible_card_moves(browser):
    w = start(browser)
    w.media(LONG, dict(YOUTUBE, title="둘째 카드의 제목도 길어서 " * 3))
    w.pill.wait_for_function(f"() => ({MOVING})() === 2")
    w.pill.wait_for_timeout(500)
    assert w.pill.evaluate(MOVING) == 2, "가려진 카드는 움직이지 않는다"
    w.input("wheel", x=20, dy=-100)
    w.pill.wait_for_timeout(900)
    a = line(w.pill, CARD + ".t1")
    assert a["text"].startswith("둘째") and a["first"] and not a["moving"], ("바뀐 카드는 처음부터", a)
    assert w.pill.evaluate(MOVING) == 0
    w.pill.wait_for_function(f"() => ({MOVING})() === 1")
    # 작업 표시줄이 숨거나 전체 화면에 가려지면 멈추고, 다시 보이면 처음부터
    w.fire(w.pill, "pill-seen", False)
    w.pill.wait_for_timeout(100)
    assert w.pill.evaluate(MOVING) == 0
    w.pill.wait_for_timeout(2300)
    assert w.pill.evaluate(MOVING) == 0
    w.fire(w.pill, "pill-seen", True)
    w.pill.wait_for_timeout(300)
    assert line(w.pill, CARD + ".t1")["first"] and w.pill.evaluate(MOVING) == 0
    w.pill.wait_for_function(f"() => ({MOVING})() === 1")
    assert not w.errors, w.errors


def test_width_decides(browser):
    """상태창이 넓어져 다 들어가면 멈추고, 좁아지면 흐른다"""
    w = start(browser, dict(SPOTIFY, title="조금만 긴 노래 제목", artist=""), width=280)
    w.pill.wait_for_timeout(2500)
    assert w.pill.evaluate(MOVING) == 0 and line(w.pill, CARD + ".t1")["last"]
    w.pill.set_viewport_size({"width": 140, "height": 40})
    w.pill.wait_for_function(f"() => ({MOVING})() === 1")
    w.pill.set_viewport_size({"width": 280, "height": 40})
    w.pill.wait_for_timeout(500)
    a = line(w.pill, CARD + ".t1")
    assert w.pill.evaluate(MOVING) == 0 and a["first"] and a["last"] and not a["flows"], a


def test_right_to_left_flows_the_other_way(browser):
    w = start(browser, media("Spotify.exe#0", "Spotify", ARABIC + " " + ARABIC))
    w.pill.wait_for_timeout(1000)
    assert line(w.pill, CARD + ".t1")["first"]
    w.pill.wait_for_function(f"() => ({MOVING})() >= 1")
    w.pill.wait_for_timeout(1500)
    assert line(w.pill, CARD + ".t1")["x"] > 25


def test_no_motion_when_turned_off(browser):
    w = start(browser, LONG, STILL)
    w.pill.wait_for_timeout(2600)
    a = line(w.pill, CARD + ".t1")
    assert a["x"] == 0 and not a["moving"] and not a["flows"]
    assert w.pill.evaluate("getComputedStyle(document.querySelector('.layer:not(.off) .t1')).textOverflow") == "ellipsis", "지금처럼 말줄임표로 자른다"


def test_motion_turned_off_while_running(browser):
    """상태창을 켜 둔 채 Windows의 애니메이션 효과를 껐다 켜도 바로 따른다"""
    w = start(browser)
    w.pill.wait_for_function(f"() => ({MOVING})() === 2")
    motion = lambda v: w.pill.send("Emulation.setEmulatedMedia", {"features": [{"name": "prefers-reduced-motion", "value": v}]})
    motion("reduce")
    w.pill.wait_for_function(f"() => ({MOVING})() === 0")
    w.media(dict(LONG, position=11))
    w.pill.wait_for_timeout(2600)
    a = line(w.pill, CARD + ".t1")
    assert a["x"] == 0 and not a["moving"] and not a["flows"], a
    motion("no-preference")
    w.media(dict(LONG, title=TITLE + "!", key="다음"))
    w.pill.wait_for_function(f"() => ({MOVING})() >= 1")
    assert not w.errors, w.errors


def test_panel_and_list(browser):
    w = start(browser)
    w.media(LONG, dict(YOUTUBE, title="둘째 카드의 제목도 길어서 " * 3))
    w.pill.wait_for_timeout(400)
    w.input("click", x=100)
    w.settle()
    w.panel.wait_for_function(f"() => ({MOVING})() >= 1")
    a = line(w.panel, "#panel-stack .pl:not(.off) .m-title")
    assert a["text"] == TITLE and a["moving"], a
    w.input("click", x=100)
    w.settle(400)
    assert w.panel.evaluate(MOVING) == 0, "닫힌 패널에서는 멈춘다"
    w.input("right", x=100)
    w.settle(400)
    w.panel.wait_for_function(f"() => ({MOVING})() >= 3")      # 두 카드 모두 (첫 카드는 가수까지)
    w.input("right", x=100)
    w.settle(600)
    assert w.panel.evaluate(MOVING) == 0, "닫힌 목록에서는 멈춘다"
    assert not w.errors, w.errors


if __name__ == "__main__":
    main([test_short_titles_stay_still, test_long_titles_flow_and_come_back, test_title_is_drawn_after_switching_cards, test_updates_do_not_restart_it, test_paused_titles_rest_after_two_rounds, test_playing_titles_slow_down, test_only_the_visible_card_moves,
          test_width_decides, test_right_to_left_flows_the_other_way, test_no_motion_when_turned_off, test_motion_turned_off_while_running, test_panel_and_list])
