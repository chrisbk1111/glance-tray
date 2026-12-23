"""작업 표시줄 안에서 상태창이 늘고 줄고 옮겨 갈 때의 화면 시험.
창은 작업 표시줄만큼 넓게 가만히 있고, 앱(desk.rs)이 "pill-at"으로 알려 준 자리로 상태창이 미끄러진다. 매 프레임의 자리를 적어 튀거나 떨리지 않는지 본다."""
from _browser import main
from list_ui import Windows, SPOTIFY

SONG = dict(SPOTIFY, title="아주 길어서 도저히 한 번에 다 들어가지 않는 노래 제목", artist="이름이 긴 가수와 함께 부른 다른 가수들")
# 붐비는 작업 표시줄(1920 CSS px): 원래 자리, 앱 버튼과 Argus 사이, Argus 왼쪽의 온전한 자리
HOME, TIGHT, WIDE = (1258, 1538), (1207, 1394), (1114, 1394)
WATCH = """() => { window.log = []; const pill = document.querySelector('#pill'), t0 = performance.now();
  const c = [...document.querySelectorAll('#pill .layer')].find(e => !e.classList.contains('off'));
  const look = now => { const r = pill.getBoundingClientRect(), i = c.querySelector('.ico').getBoundingClientRect(), t = c.querySelector('.txt').getBoundingClientRect(), n = c.querySelector('[data-a=next]').getBoundingClientRect(), p = c.querySelector('[data-a=play]').getBoundingClientRect();
    log.push({ ms: now - t0, l: r.left, r: r.right, ico: [i.left - r.left, i.width, i.height], txt: t.width, next: n.width, play: [p.left, p.width], alpha: +getComputedStyle(pill).opacity });
    const [a, b] = log.slice(-2);
    // PC가 바빠 늦어지면 다 멈출 때까지 더 본다
    if (now - t0 < 700 || (now - t0 < 4000 && (pill.getAnimations().length || a.l !== b.l || a.r !== b.r))) requestAnimationFrame(look); else log.done = true; };
  requestAnimationFrame(look); }"""
# 카드가 다 굴러와 제자리에 멈췄는지
SETTLED = """() => { const c = document.querySelector('#pill .layer:not(.off)'), i = c?.querySelector('.ico').getBoundingClientRect();
  return !!i && i.width === 26 && !document.querySelector('#pill').getAnimations({ subtree: true }).some(a => !a.effect.target.closest?.('.line')); }"""


# Windows의 애니메이션 효과를 꺼 둔 것처럼
STILL = "const media = matchMedia; window.matchMedia = q => q.includes('reduced-motion') ? { matches: true, addEventListener() {} } : media.call(window, q);"


def start(browser, at, extra=""):
    w = Windows(browser, extra)
    w.pill.set_viewport_size({"width": 1920, "height": 40})
    w.media(SONG)
    go(w, at, "set")
    w.pill.wait_for_timeout(500)
    w.pill.wait_for_function(SETTLED)
    return w


def go(w, at, how="slide"):
    w.fire(w.pill, "pill-at", at and {"l": at[0], "r": at[1], "how": how})


def edges(w):
    return w.pill.evaluate("(r => [r.left, r.right])(document.querySelector('#pill').getBoundingClientRect())")


def ride(w, *stops):
    """stops: (자리, 그다음까지 기다릴 ms, 방법). 매 프레임의 기록을 돌려준다."""
    w.pill.evaluate(WATCH)
    for at, wait, how in stops:
        go(w, at, how)
        w.pill.wait_for_timeout(wait)
    w.pill.wait_for_function("() => log.done === true")
    return w.pill.evaluate("log")


def arrived(log, key, to):
    return next(f["ms"] for f in log if all(abs(g[key] - to) <= 1.5 for g in log if g["ms"] >= f["ms"]))


def smooth(log, key, far):
    """한 프레임에 옮긴 거리가 시간에 맞는지 (가장 빠를 때의 스프링보다 빨리 움직이면 튄 것이다)"""
    for i, (a, b) in enumerate(zip(log, log[1:])):
        late = b["ms"] - log[max(0, i - 2)]["ms"]      # 프레임이 늦게 오면 그만큼 한꺼번에 따라잡는다
        assert abs(b[key] - a[key]) <= far * 9 * max(late, 17) / 1000 + 2, (key, a, b)


def test_grows_and_shrinks(browser):
    w = start(browser, TIGHT)
    assert edges(w) == list(TIGHT)
    for frm, to, sign in ((TIGHT, WIDE, -1), (WIDE, TIGHT, 1)):
        log = ride(w, (to, 0, "slide"))
        far = abs(frm[0] - to[0])
        assert all(f["r"] == to[1] for f in log), "그대로인 오른쪽 끝은 떨리지 않는다"
        assert all(sign * (b["l"] - a["l"]) >= -.01 for a, b in zip(log, log[1:])), "한 방향으로만 움직인다"
        assert 150 <= arrived(log, "l", to[0]) <= 420, arrived(log, "l", to[0])
        smooth(log, "l", far)
        assert len({round(f["l"]) for f in log}) >= 8, f"중간 모습이 있어야 한다 {[f['l'] for f in log]}"
        assert all(abs(a - b) < .01 for f in log for a, b in zip(f["ico"], log[-1]["ico"])), ("아이콘은 찌그러지지 않고 왼쪽 끝을 따라간다", [f["ico"] for f in log])
        # 버튼은 툭 사라지거나 나타나지 않고 접히고 펴진다
        assert any(2 < f["next"] < 26 for f in log), [f["next"] for f in log]
        assert all(f["play"][1] == 28 for f in log), [(f["ms"], f["play"]) for f in log if f["play"][1] != 28]
        assert edges(w) == list(to)
    assert not w.errors, w.errors


def test_slides_aside(browser):
    w = start(browser, HOME)
    log = ride(w, (TIGHT, 0, "slide"))
    assert 150 <= arrived(log, "r", TIGHT[1]) <= 420
    smooth(log, "l", HOME[0] - TIGHT[0]); smooth(log, "r", HOME[1] - TIGHT[1])
    assert edges(w) == list(TIGHT)


def test_changing_its_mind_on_the_way(browser):
    w = start(browser, TIGHT)
    log = ride(w, (WIDE, 90, "slide"), (TIGHT, 60, "slide"), (WIDE, 0, "slide"))
    smooth(log, "l", 93)
    assert all(f["r"] == TIGHT[1] for f in log)
    assert edges(w) == list(WIDE)


def test_goes_around_others(browser):
    """사이에 다른 것이 있으면 그 위로 지나가지 않고, 사라졌다가 새 자리에 나타난다"""
    far = (300, 580)
    w = start(browser, HOME)
    log = ride(w, (far, 0, "jump"))
    # 사라지고 나타날 때 아주 조금 작아져서 끝이 몇 픽셀 안으로 들어온다
    there = lambda f, at: -1 <= f["l"] - at[0] <= 12 and -1 <= at[1] - f["r"] <= 12
    assert all(there(f, HOME) or there(f, far) for f in log), ("두 자리 말고는 그려지지 않는다", [(f["l"], f["r"]) for f in log])
    i = next(i for i, f in enumerate(log) if there(f, far))
    assert log[i - 1]["alpha"] < .5 and log[i]["alpha"] < .5 and log[-1]["alpha"] == 1, [f["alpha"] for f in log]
    # 사라지는 중에 갈 곳이 또 바뀌면 마지막 자리에 나타난다
    log = ride(w, (HOME, 40, "jump"), (WIDE, 0, "slide"))
    assert edges(w) == list(WIDE) and log[-1]["alpha"] == 1, (edges(w), log[-1], len(log))
    assert not [f for f in log if there(f, HOME)]


def test_leaving_the_taskbar(browser):
    w = start(browser, TIGHT)
    go(w, None)
    w.pill.set_viewport_size({"width": 280, "height": 40})
    w.pill.wait_for_timeout(100)
    assert edges(w) == [0, 280]


def test_no_motion_when_turned_off(browser):
    w = start(browser, TIGHT, STILL)
    go(w, WIDE)
    log = ride(w, (TIGHT, 0, "slide"))
    assert {f["l"] for f in log} <= {WIDE[0], TIGHT[0]}, "Windows의 애니메이션 효과를 끄면 바로 바뀐다"
    assert edges(w) == list(TIGHT)


def test_input_lands_where_the_pill_is(browser):
    """앱은 창의 왼쪽 위를 기준으로 마우스 자리를 넘긴다"""
    w = start(browser, WIDE)
    x = w.pill.evaluate("(r => r.left + r.width / 2)(document.querySelector('#pill .layer:not(.off) [data-a=play]').getBoundingClientRect())")
    assert x > WIDE[0]
    w.fire(w.pill, "pill-input", {"kind": "move", "x": x, "y": 20, "dy": 0})
    assert w.pill.evaluate("document.querySelectorAll('#pill .hov').length") >= 1
    w.fire(w.pill, "pill-input", {"kind": "move", "x": 20, "y": 20, "dy": 0})
    assert w.pill.evaluate("document.querySelectorAll('#pill .ctl .hov').length") == 0


if __name__ == "__main__":
    main([test_grows_and_shrinks, test_slides_aside, test_changing_its_mind_on_the_way, test_goes_around_others, test_leaving_the_taskbar,
          test_no_motion_when_turned_off, test_input_lands_where_the_pill_is])
