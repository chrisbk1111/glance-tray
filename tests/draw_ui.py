"""화면이 쓸데없이 다시 그리거나 깨어나지 않는지, 그러면서도 필요한 때는 바로 움직이는지 본다.
가만히 있어야 할 때 움직임이 하나라도 돌면 모니터 주사율만큼 계속 다시 그려 CPU와 GPU를 쓴다."""
from _browser import main
from idle_ui import JOB
from list_ui import SPOTIFY, YOUTUBE, Windows

COUNT = """
window.ticks = 0;
const every = window.setInterval.bind(window);
window.setInterval = (f, ms) => every(() => { ticks++; f(); }, ms);
/* ms 동안 프레임마다 돌고 있는 움직임 수와 막대 길이를 적는다 */
window.watch = (selector, ms) => new Promise(ok => {
  const seen = { frames:0, moving:0, bars:[] }, end = performance.now() + ms;
  const look = now => {
    seen.frames++;
    if (document.getAnimations().some(a => a.playState === 'running')) seen.moving++;
    const bar = document.querySelector(selector)?.style.transform;
    if (bar !== seen.bars.at(-1)) seen.bars.push(bar);
    now < end ? requestAnimationFrame(look) : ok(seen);
  };
  requestAnimationFrame(look);
});
"""
LONG = dict(SPOTIFY, duration=200)


def scale(page, selector=".bar i"):
    return float(page.locator(selector).first.evaluate("e => e.style.transform.match(/scaleX\\((.*)\\)/)[1]"))


def opened(browser, *items, kind="click"):
    w = Windows(browser, COUNT)
    w.media(*items)
    w.pill.wait_for_timeout(300)
    w.input(kind)
    w.input("leave")
    w.settle()
    w.panel.wait_for_timeout(900)       # 열리는 움직임이 다 멎을 때까지
    w.settle()
    return w


def test_playing_bar_steps_without_animating(browser):
    w = Windows(browser, COUNT)
    w.media(LONG)
    w.pill.wait_for_timeout(1300)
    seen = w.pill.evaluate("watch('.bar i', 3000)")
    assert len(seen["bars"]) >= 3, seen          # 막대는 앞으로 간다
    assert seen["frames"] > 60 and seen["moving"] == 0, seen
    assert not w.errors, w.errors


def test_jumps_are_still_smooth(browser):
    w = Windows(browser, COUNT)
    w.media(LONG)
    w.pill.wait_for_timeout(1300)
    w.pill.evaluate("void (window.seen = watch('.bar i', 500))")
    w.media(dict(LONG, position=150))
    seen = w.pill.evaluate("seen")
    assert seen["moving"] >= 4, seen
    assert abs(scale(w.pill) - .75) < .02
    # 뛰어넘는 도중에 다음 한 픽셀이 와도(22초짜리는 0.1초에 한 픽셀) 중간에 끊고 건너뛰지 않는다. 타이머 사이에 끼워 넣는다.
    at = w.pill.evaluate("""m => new Promise(ok => {
      fire('media', [m]); const bar = document.querySelector('.bar i'), at = [], end = performance.now() + 1500;
      setTimeout(() => fire('media', [{...m, position:18}]), 750);
      const look = () => { at.push(new DOMMatrix(getComputedStyle(bar).transform).a); performance.now() < end ? requestAnimationFrame(look) : ok(at) };
      setTimeout(look, 500); })""", dict(LONG, duration=22, position=2))
    assert at[0] < .2 and at[-1] > .75
    steps = [abs(a - b) for a, b in zip(at, at[1:])]
    assert max(steps) < .3, max(steps)
    assert not w.errors, w.errors


def test_paused_card_sleeps(browser):
    w = Windows(browser, COUNT)
    still = dict(YOUTUBE, playing=False)
    w.media(still)
    w.pill.wait_for_timeout(700)
    w.pill.evaluate("ticks = 0")
    w.pill.wait_for_timeout(1500)
    assert w.pill.evaluate("ticks") <= 1
    # 다시 재생하면 멈춰 있던 시간만큼 건너뛰지 않고 이어 간다
    w.media(YOUTUBE)
    w.pill.wait_for_timeout(1000)
    assert w.pill.evaluate("ticks") >= 6
    assert 10.5 / 200 < scale(w.pill) < 12.5 / 200, scale(w.pill)
    assert not w.errors, w.errors


def test_paused_card_wakes_for_the_mouse(browser):
    w = Windows(browser, COUNT)
    w.media(dict(YOUTUBE, playing=False))
    w.pill.wait_for_timeout(1000)
    text = ".layer .t2"
    before = w.pill.locator(text).inner_text()
    w.input("move")
    w.pill.wait_for_function("document.querySelector('.layer .t2').innerText.includes('음량 · 80%')", timeout=1500)
    w.input("leave")
    w.pill.wait_for_function(f"document.querySelector('{text}').innerText === {before!r}", timeout=1500)
    # 음량 표시는 잠깐 떴다가 스스로 사라진다
    w.input("wheel", dy=100)
    w.pill.wait_for_selector(".show-volume")
    w.input("leave")
    w.fire(w.pill, "volume-result", ["tab:1:11", w.calls("volume_cmd")[-1]["seq"] if w.calls("volume_cmd") else 1, True])
    w.pill.wait_for_function("!document.querySelector('.show-volume')", timeout=3500)
    w.pill.evaluate("ticks = 0")
    w.pill.wait_for_timeout(1000)
    assert w.pill.evaluate("ticks") <= 2
    assert not w.errors, w.errors


def test_open_panel_draws_only_changes(browser):
    w = opened(browser, LONG)
    w.pill.evaluate("sent.length = 0")
    w.pill.wait_for_timeout(2000)
    sent = w.pill.evaluate("sent.filter(e => e[0] === 'ui-sync').length")
    assert 2 <= sent <= 14, sent                 # 1초에 시간 글자 두 번, 막대 세 픽셀 정도
    # 패널 막대도 한 픽셀씩 갈 때는 움직임을 돌리지 않는다. 바쁜 PC에서는 상태창이 두 픽셀을 한 번에 보내기도 하므로 시각을 직접 만들어 넣는다.
    snap = w.pill.evaluate("sent.filter(e => e[0] === 'ui-sync').at(-1)[1]")
    w.fire(w.panel, "ui-sync", snap)
    w.panel.wait_for_function("!document.getAnimations().some(a => a.playState === 'running')", timeout=5000)
    w.panel.evaluate("""snap => { let i = 0; window.seen = watch('.s-track i', 1500);
      const t = every(() => { if (++i > 12) return clearInterval(t); snap.tasks[0].t += .3; fire('ui-sync', snap); }, 100); }""", snap)
    seen = w.panel.evaluate("seen")
    assert len(seen["bars"]) >= 3 and seen["moving"] == 0, seen
    assert not w.errors, w.errors


def test_open_panel_of_paused_card_is_quiet(browser):
    for kind in ("click", "right"):
        w = opened(browser, dict(LONG, playing=False), kind=kind)
        w.pill.evaluate("sent.length = 0")
        w.media(dict(LONG, playing=False))
        w.pill.wait_for_timeout(1000)
        assert w.pill.evaluate("sent.filter(e => e[0] === 'ui-sync').length") == 0, kind
        # 바뀐 것은 바로 보낸다
        w.media(dict(LONG, playing=False, title="노을"))
        w.pill.wait_for_timeout(200)
        assert "노을" in str(w.pill.evaluate("sent.filter(e => e[0] === 'ui-sync').at(-1)")), kind
        # 패널 창이 늦게 떠서 다시 물어보면 바뀐 게 없어도 보낸다
        w.pill.evaluate("sent.length = 0")
        w.fire(w.pill, "ui-hello", None)
        assert w.pill.evaluate("sent.map(e => e[0])") == ["ui-assets", "ui-sync"], kind
        assert not w.errors, w.errors


def test_list_card_shows_volume_on_hover(browser):
    w = opened(browser, dict(YOUTUBE, playing=False), kind="right")
    card = w.panel.locator(".card")
    before = card.locator(".t2").inner_text()
    card.hover(position={"x": 120, "y": 20})
    w.settle()
    assert "음량 · 80%" in card.locator(".t2").inner_text()
    w.panel.mouse.move(5, 5)
    w.settle()
    assert card.locator(".t2").inner_text() == before
    assert not w.errors, w.errors


def test_unseen_mark_stops_blinking(browser):
    # '화면 그대로 두기'에서는 새 작업을 볼 때까지 표시가 남는다. 긴 복사를 내내 안 볼 수도 있으니 몇 번만 깜박인다.
    w = Windows(browser, COUNT)
    w.fire(w.pill, "settings", {"place": "tray", "mode": "B"})
    w.media(dict(LONG, playing=False))
    w.pill.wait_for_timeout(1200)
    w.fire(w.pill, "jobs", JOB)
    w.pill.wait_for_selector(".seg-i.new")
    assert w.pill.evaluate("document.querySelector('.seg-i.new').getAnimations().length") == 1
    w.pill.wait_for_timeout(8000)
    seen = w.pill.evaluate("watch('.bar i', 500)")
    assert seen["frames"] > 10 and seen["moving"] == 0, seen
    assert w.pill.evaluate("getComputedStyle(document.querySelector('.seg-i.new')).opacity") == "1"     # 표시는 남아 있다
    assert not w.errors, w.errors


TESTS = [test_playing_bar_steps_without_animating, test_jumps_are_still_smooth, test_paused_card_sleeps, test_paused_card_wakes_for_the_mouse,
         test_open_panel_draws_only_changes, test_open_panel_of_paused_card_is_quiet, test_list_card_shows_volume_on_hover,
         test_unseen_mark_stops_blinking]

if __name__ == "__main__":
    main(TESTS)
