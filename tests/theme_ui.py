"""작업 표시줄 안의 상태창이 앱 모드가 아니라 Windows 모드(작업 표시줄 색)를 따르는지의 화면 시험.
Windows에서는 둘을 따로 고를 수 있다. 어두운 작업 표시줄에 밝은 앱이면 예전에는 어두운 바탕에 어두운 글자가 나왔다."""
from _browser import main
from desk_ui import JOB
from icon_ui import BLACK, WHITE, Windows as Icons
from list_ui import MOCK, PAGE, SPOTIFY, TWITCH

SETTINGS = "{place:'tray', ui:'ko'}"
assert SETTINGS in MOCK
MODES = ("light", "dark")
BOTH = [(app, bar) for app in MODES for bar in MODES]
# 상태창 안의 모든 요소의 색. 하나라도 앱 모드를 따라가면 달라진다.
COLORS = """[...document.querySelectorAll('#pill, #pill *')].map(e => {
  const s = getComputedStyle(e); return [e.tagName + '#' + e.id, s.color, s.backgroundColor, s.boxShadow, s.fill, s.stroke].join(' | ') })"""


def settings(place="tray", bar=None):
    return {"place": place, "ui": "ko"} | ({"taskbar": bar} if bar else {})


def open_page(browser, app, label="pill", late=False, **now):
    """app: 앱 모드. late: 설정이 늦게 도착한다(answer()를 부를 때)."""
    page = browser.new_page(viewport={"width": 280, "height": 40} if label == "pill" else {"width": 360, "height": 560}, color_scheme=app)
    page.errors = []
    page.on("pageerror", page.errors.append)
    page.add_init_script(MOCK.replace("LABEL", label).replace(SETTINGS, "await settings") + (
        "window.settings = new Promise(ok => window.answer_settings = ok);" if late else f"window.settings = {settings(**now)};"))
    page.goto(PAGE)
    return page


def fire(page, name, payload):
    page.evaluate("([n,p]) => fire(n,p)", [name, payload])


def filled(page):
    """재생 둘과 복사 하나. 색이 바뀌는 움직임이 끝난 뒤의 모습"""
    fire(page, "media", [SPOTIFY, TWITCH])
    fire(page, "jobs", JOB)
    page.wait_for_timeout(2600)
    return page.evaluate(COLORS)


def ink(page, what=".layer:not(.off) .t1"):
    """글자색의 밝기 (0~255)"""
    return page.evaluate("s => { const [r,g,b] = getComputedStyle(document.querySelector('#pill ' + s)).color.match(/[\\d.]+/g).map(Number); return (r+g+b)/3 }", what)


def differs(a, b):
    return "\n".join(f"{x}\n  -> {y}" for x, y in zip(a, b) if x != y)[:1500] or f"요소 수 {len(a)} {len(b)}"


def test_follows_the_taskbar(browser):
    """앱 모드와 Windows 모드의 네 조합. 같은 작업 표시줄이면 앱 모드가 무엇이든 똑같이 보인다."""
    look = {}
    for app, bar in BOTH:
        page = open_page(browser, app, bar=bar)
        page.wait_for_timeout(1300)
        idle = ink(page, "#idle")                # 재생 중인 것이 없을 때의 안내
        look[app, bar] = filled(page)
        for what, v in (("제목", ink(page)), ("안내", idle), ("버튼", ink(page, ".layer:not(.off) .ctl button"))):
            assert (v > 200) == (bar == "dark"), f"{what}: 앱 {app}, 작업 표시줄 {bar}인데 밝기 {v:.0f}"
        assert not page.errors, page.errors
    for bar in MODES:
        assert look["light", bar] == look["dark", bar], differs(look["light", bar], look["dark", bar])


def test_places_off_the_taskbar_follow_apps(browser):
    """화면 위, 바탕화면 위젯, 작업 표시줄 옆에 띄운 상태창은 자기 바탕이 있어 앱 모드를 따른다. 자리를 바꾸면 바로 바뀐다."""
    for app, bar in BOTH:
        page = open_page(browser, app, bar=bar)
        inside = filled(page)
        plain = open_page(browser, app, place="desk")
        outside = filled(plain)
        for place in ("desk", "widget"):
            fire(page, "settings", settings(place, bar))
            assert (ink(page) > 200) == (app == "dark"), (app, bar, place)
            page.wait_for_timeout(400)
            assert page.evaluate(COLORS) == outside, differs(page.evaluate(COLORS), outside)
            fire(page, "settings", settings("tray", bar))
            assert (ink(page) > 200) == (bar == "dark"), (app, bar, place)
        # 자리가 모자라 작업 표시줄 옆에 띄웠다가 돌아온다
        fire(page, "pill-away", True)
        page.wait_for_timeout(400)
        assert page.evaluate(COLORS) == outside, differs(page.evaluate(COLORS), outside)
        fire(page, "pill-away", False)
        page.wait_for_timeout(400)
        assert page.evaluate(COLORS) == inside, differs(page.evaluate(COLORS), inside)
        assert not page.errors, page.errors


def test_changes_without_a_restart(browser):
    for app in MODES:
        page = open_page(browser, app, bar="light")
        filled(page)
        for bar in ("dark", "light", "dark"):
            fire(page, "settings", settings(bar=bar))
            assert (ink(page) > 200) == (bar == "dark"), (app, bar)


def test_panel_follows_apps(browser):
    """패널과 목록은 자기 바탕이 있는 창이라 앱 모드 그대로다"""
    color = "getComputedStyle(document.querySelector('#panel')).backgroundColor + getComputedStyle(document.querySelector('#panel')).color"
    for app in MODES:
        got = {open_page(browser, app, "panel", bar=bar).evaluate(color) for bar in (None, *MODES)}
        assert len(got) == 1, (app, got)


def test_faint_icons_on_the_taskbar(browser):
    """흰색뿐이거나 검은색뿐인 사이트 아이콘의 뒤판도 작업 표시줄 색에 맞춘다"""
    for app, bar, url in (("dark", "light", WHITE), ("light", "dark", BLACK)):
        w = Icons(browser, app)
        w.start()
        fire(w.pill, "settings", settings(bar=bar))
        w.pill.evaluate("c => { document.body.style.background = c }", "#202024" if bar == "dark" else "#eef0f3")
        w.icon(url)
        w.until(lambda: w.shown()[0] == url, "아이콘")
        w.until(lambda: w.contrast(w.pill, ".ico") > 80, f"눈에 보이는 아이콘 (앱 {app}, 작업 표시줄 {bar})")


def test_no_wrong_color_at_start(browser):
    """미디어가 설정보다 먼저 도착해도, 작업 표시줄 색을 알기 전에는 보이지 않는다"""
    page = open_page(browser, "light", late=True)
    fire(page, "media", [SPOTIFY])
    page.wait_for_timeout(1300)
    assert page.evaluate("getComputedStyle(document.querySelector('#pill')).opacity") == "0"
    page.evaluate("s => answer_settings(s)", settings(bar="dark"))
    page.wait_for_function("() => getComputedStyle(document.querySelector('#pill')).opacity === '1'")
    assert ink(page) > 200 and SPOTIFY["title"] in page.evaluate("document.querySelector('#pill').innerText")
    # 재생 중인 것이 없어도 마찬가지
    page = open_page(browser, "light", late=True)
    page.wait_for_timeout(1300)
    assert page.evaluate("getComputedStyle(document.querySelector('#pill')).opacity") == "0"
    page.evaluate("s => answer_settings(s)", settings(bar="dark"))
    page.wait_for_selector("#pill.idle")
    assert ink(page, "#idle") > 200


def test_high_contrast(browser):
    """Windows 고대비에서는 브라우저가 배경색과 그림자를 지운다. 막대와 테두리는 그래도 보여야 한다."""
    look = "([s, k]) => { const e = document.querySelector(s), c = getComputedStyle(e); return k === 'edge' ? c.outlineStyle : c.backgroundColor }"
    pill, panel = open_page(browser, "dark", bar="dark"), open_page(browser, "dark", "panel")
    for page in (pill, panel):
        page.send("Emulation.setEmulatedMedia", {"features": [{"name": "forced-colors", "value": "active"}, {"name": "prefers-color-scheme", "value": "dark"}]})
        page.wait_for_timeout(200)
    fire(pill, "media", [SPOTIFY, TWITCH])
    fire(pill, "jobs", JOB)
    pill.wait_for_timeout(700)
    pill.evaluate("fire('pill-input', {kind:'click', x:120, y:20, dy:0})")
    pill.wait_for_timeout(300)
    for view in ("panel", "list"):
        for name, payload in pill.evaluate("sent.filter(s => s[0] === 'ui-sync')")[-1:]:
            fire(panel, name, dict(payload, view=view))
        fire(panel, "ui-open", {"n": 1, "view": view, "x": 40, "w": 280, "room": 500, "below": False})
        panel.wait_for_timeout(700)
        for box in (["#panel"] if view == "panel" else [".card", "#gear"]):
            assert panel.evaluate(look, [box, "edge"]) != "none", box
    back = {}
    for page, on, off in ((pill, ".bar i", ".bar"), (pill, ".vol-meter i", ".vol-meter"), (pill, ".thumb", ".seg-i"),
                          (panel, ".s-track i", ".s-track span"), (panel, ".f-track i", ".f-track"), (panel, ".dot.on", "#panel"), (panel, ".dot:not(.on)", "#panel")):
        back[on] = page.evaluate(look, [on, ""]), page.evaluate(look, [off, ""])
    assert all(a != b for a, b in back.values()), back
    assert not pill.errors and not panel.errors, pill.errors + panel.errors


TESTS = [test_follows_the_taskbar, test_places_off_the_taskbar_follow_apps, test_changes_without_a_restart, test_panel_follows_apps,
         test_faint_icons_on_the_taskbar, test_no_wrong_color_at_start, test_high_contrast]

if __name__ == "__main__":
    main(TESTS)
