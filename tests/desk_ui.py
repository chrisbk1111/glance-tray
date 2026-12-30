"""바탕화면 위치 화면 시험: 끌기와 클릭 구분, 바깥 클릭, 아래로 열기, 새 작업을 보여 준 뒤 돌아오기.
알림 영역 옆의 기존 동작이 그대로인지도 본다. 창을 실제로 옮기는 일은 앱(desk.rs)이 하므로 명령을 보냈는지만 확인한다."""
from _browser import main
from list_ui import MOCK, Windows, SPOTIFY, YOUTUBE, TWITCH, LECTURE

assert "{place:'tray', ui:'ko'}" in MOCK


class Desk(Windows):
    """바탕화면에서는 상태창 창이 진짜 마우스 입력을 받는다."""

    def __init__(self, browser, place="desk"):
        super().__init__(browser, f"""
const invoke = __TAURI__.core.invoke;
__TAURI__.core.invoke = async (cmd, a) => {{ const r = await invoke(cmd, a); return cmd === 'get_settings' ? {{place:'{place}', ui:'ko'}} : r; }};
""")
        self.at = {"x": 40, "room": 500, "below": False}
        self.media(SPOTIFY, YOUTUBE, TWITCH, LECTURE)
        # 여럿이 한꺼번에 오면 마지막 것을 보고 있다. 맨 앞(Spotify)에서 시작한다. 뒤에서부터 넣어서 t3이다.
        self.fire(self.pill, "ui-action", {"id": "t3", "a": "goto"})
        self.pill.wait_for_timeout(700)

    def settle(self, ms=150):
        self.pill.wait_for_timeout(ms)
        for name, p in self.panel.evaluate("sent.splice(0)"):
            if name == "ui-action":
                self.fire(self.pill, name, p)
        self.pill.wait_for_timeout(60)
        events = [e for e in self.pill.evaluate("sent.splice(0)") if e[0] in ("ui-sync", "ui-close")]
        for a in self.pill.evaluate("calls.filter(c => c[0] === 'panel_show').map(c => c[1])"):
            if a["open"]:
                self.need = a["need"]
                events.append(["ui-open", {"view": a["view"], **self.at}])
        self.panel.evaluate("es => es.forEach(([n,p]) => fire(n,p))", events)
        self.pill.evaluate("calls = calls.filter(c => c[0] !== 'panel_show')")

    def visible(self):
        self.settle()
        self.panel.wait_for_timeout(450)
        return [s for s in ("panel", "list") if self.panel.locator("#" + s).is_visible()]

    def hits(self):
        return self.panel.evaluate("calls.filter(c => c[0] === 'set_hit_rects').at(-1)[1].rects")


def drag(page, start, *path):
    page.mouse.move(*start)
    page.mouse.down()
    for p in path:
        page.mouse.move(*p)


def test_drag_or_click(browser):
    w = Desk(browser)
    # 4px까지는 손떨림이다: 끌기가 아니라 클릭
    drag(w.pill, (120, 20), (123, 22))
    w.pill.mouse.up()
    assert w.visible() == ["panel"] and not w.calls("pill_drag")
    # 넘게 움직이면 잡은 곳을 한 번만 알리고, 놓아도 클릭이 아니다 (패널이 그대로)
    drag(w.pill, (120, 20), (124, 20), (127, 21), (160, 30), (200, 35))
    w.pill.mouse.up()
    assert w.calls("pill_drag") == [{"x": 120, "y": 20}]
    assert w.visible() == ["panel"]
    # 창이 따라가지 않아 상태창 밖에서 놓은 뒤에도 다음 클릭은 클릭이다
    drag(w.pill, (120, 20), (150, 20), (120, 39))
    w.pill.evaluate("document.querySelector('#pill').dispatchEvent(new PointerEvent('pointercancel', {bubbles:true}))")
    w.pill.mouse.up()
    w.pill.mouse.click(120, 20)
    assert w.visible() == []
    assert len(w.calls("pill_drag")) == 2
    assert not w.errors, w.errors


def test_other_inputs(browser):
    w = Desk(browser)
    # 버튼 위에서는 끌기를 시작하지 않는다
    box = w.pill.locator(".layer:not(.off) [data-a=play]").bounding_box()
    x, y = box["x"] + 14, box["y"] + 14
    drag(w.pill, (x, y), (x + 2, y), (x - 40, y))
    w.pill.mouse.up()
    assert not w.calls("pill_drag")
    w.pill.mouse.click(x, y)
    w.pill.wait_for_timeout(100)
    assert w.calls("media_cmd")[-1]["action"] == "toggle"
    # 오른쪽 버튼은 목록, 끌어도 끌기가 아니다
    w.pill.mouse.move(120, 20)
    w.pill.mouse.down(button="right")
    w.pill.mouse.move(140, 20)
    w.pill.mouse.up(button="right")
    assert w.visible() == ["list"] and not w.calls("pill_drag")
    # 휠: 제목 위는 음량, 아이콘 위는 전환
    w.pill.mouse.move(120, 20)
    w.pill.mouse.wheel(0, -100)
    w.pill.wait_for_timeout(100)
    assert w.calls("volume_cmd")[-1]["level"] == 62
    w.pill.mouse.move(20, 20)
    w.pill.mouse.wheel(0, 100)
    w.settle()
    w.settle()
    assert w.panel.locator(".card").nth(1).get_attribute("aria-selected") == "true"
    assert not w.errors, w.errors


def test_stays_open(browser):
    w = Desk(browser)
    w.pill.mouse.click(120, 20)
    assert w.visible() == ["panel"]
    w.fire(w.pill, "outside-click", None)
    assert w.visible() == ["panel"]
    # 끌어 놓은 자리를 저장하거나 다른 설정을 바꿔도 그대로
    w.fire(w.pill, "settings", {"place": "desk", "mode": "B", "desk_pos": [10, 10]})
    assert w.visible() == ["panel"]
    # 상태창을 다시 누르면 닫힌다
    w.pill.mouse.click(120, 20)
    assert w.visible() == []
    # Esc: 패널 창에서도 상태창 창에서도
    for page in (w.panel, w.pill):
        w.pill.mouse.click(120, 20)
        assert w.visible() == ["panel"]
        page.keyboard.press("Escape")
        assert w.visible() == []
    # 목록: 바깥은 그대로, 오른쪽 클릭이나 카드 선택으로 닫힌다
    w.pill.mouse.click(120, 20, button="right")
    w.fire(w.pill, "outside-click", None)
    assert w.visible() == ["list"]
    w.pill.mouse.click(120, 20, button="right")
    assert w.visible() == []
    w.pill.mouse.click(120, 20, button="right")
    assert w.visible() == ["list"]
    w.panel.locator(".card").nth(2).click(position={"x": 120, "y": 20})
    assert w.visible() == []
    # 위치를 바꾸면 닫힌다
    w.pill.mouse.click(120, 20)
    assert w.visible() == ["panel"]
    w.fire(w.pill, "settings", {"place": "tray", "mode": "C"})
    assert w.visible() == []
    assert not w.errors, w.errors


def test_opens_below(browser):
    w = Desk(browser)
    w.at = {"x": 40, "room": 500, "below": True}
    w.pill.mouse.click(120, 20)
    assert w.visible() == ["panel"]
    w.panel.wait_for_timeout(600)       # 열리는 움직임이 다 멎을 때까지
    box = w.panel.locator("#panel").bounding_box()
    assert box["y"] == 10
    assert [round(v) for v in w.hits()[0]] == [round(box[k]) for k in ("x", "y", "width", "height")]
    assert 300 < box["height"] + 10 <= w.need
    # 끌다가 방향이 바뀌면 열린 채로 위에 붙는다
    w.fire(w.panel, "ui-move", {"x": 40, "room": 500, "below": False})
    w.panel.wait_for_timeout(50)
    box = w.panel.locator("#panel").bounding_box()
    assert box["y"] + box["height"] == 550
    assert round(w.hits()[0][1]) == round(box["y"])
    w.pill.mouse.click(120, 20)
    assert w.visible() == []

    # 목록: 상태창 바로 아래부터, 순서는 위로 열 때와 같다
    w.pill.mouse.click(120, 20, button="right")
    assert w.visible() == ["list"]
    assert w.need == 4 * 46 + 16 + 32       # 끝에 설정 버튼이 있다
    w.panel.wait_for_timeout(600)
    cards = w.panel.locator(".card")
    ys = [cards.nth(i).bounding_box()["y"] for i in range(4)]
    assert ys == [8, 54, 100, 146]
    x, y, width, height = w.hits()[0]
    assert (x, width) == (40, 280) and y <= 8 and y + height >= 186 and y + height < 200
    # 옆으로 밀리면 상태창을 따라간다
    w.fire(w.panel, "ui-move", {"x": 70, "room": 500, "below": True})
    assert cards.nth(0).bounding_box()["x"] == 70
    w.fire(w.panel, "ui-move", {"x": 40, "room": 500, "below": False})
    assert cards.nth(3).bounding_box()["y"] == 512
    assert not w.errors, w.errors


def test_long_list_below(browser):
    w = Desk(browser)
    w.at = {"x": 40, "room": 150, "below": True}
    w.pill.mouse.click(120, 20, button="right")
    assert w.visible() == ["list"]
    box = w.panel.locator("#list")
    assert box.bounding_box()["height"] <= 150 and box.evaluate("e => e.scrollTop") == 0
    assert box.evaluate("e => getComputedStyle(e).maskImage || getComputedStyle(e).webkitMaskImage") != "none"
    box.evaluate("e => e.scrollTop = 999")
    w.panel.wait_for_timeout(100)
    last = w.panel.locator(".card").nth(3).bounding_box()
    assert last["y"] + 40 <= 150
    gear = w.panel.locator("#gear").bounding_box()
    assert last["y"] + 40 < gear["y"] and gear["y"] + 26 <= 150, gear
    assert not w.errors, w.errors


def shown(w):
    return w.pill.evaluate("[...document.querySelectorAll('#pill .layer')].find(e => !e.classList.contains('off') && +e.style.opacity > .9)?.innerText || ''")


JOB = [{"key": "App", "app": "App", "name": "압축 - 창 1개", "value": 0.4, "info": None}]


def test_returns_while_open(browser):
    w = Desk(browser)
    w.pill.mouse.click(120, 20)
    assert w.visible() == ["panel"]
    w.pill.mouse.move(120, 200)
    # 마우스가 패널 위면 누르려던 버튼이 바뀌지 않게 보던 카드를 그대로 둔다. 벗어나도 뒤늦게 바꾸지 않는다.
    w.fire(w.pill, "panel-hover", True)
    w.fire(w.pill, "jobs", JOB)
    w.pill.wait_for_timeout(700)
    assert "밤 산책" in shown(w)
    w.fire(w.pill, "panel-hover", False)
    w.pill.wait_for_timeout(1200)
    assert "밤 산책" in shown(w)
    w.fire(w.pill, "jobs", [])
    w.pill.wait_for_timeout(300)
    # 새 작업을 보여 주는 중에 마우스를 패널에 올리면 계속 보여 주고, 벗어나면 잠시 뒤 돌아온다
    w.fire(w.pill, "jobs", JOB)
    w.pill.wait_for_timeout(700)
    w.fire(w.pill, "panel-hover", True)
    w.pill.wait_for_timeout(1600)
    assert "압축" in shown(w)
    w.fire(w.pill, "panel-hover", False)
    w.pill.wait_for_timeout(500)
    assert "압축" in shown(w)
    w.pill.wait_for_timeout(1100)
    assert "밤 산책" in shown(w)
    assert w.visible() == ["panel"]
    # 처음부터 벗어나 있으면 1.5초 뒤
    w.fire(w.pill, "jobs", [])
    w.pill.wait_for_timeout(300)
    w.fire(w.pill, "jobs", JOB)
    w.pill.wait_for_timeout(700)
    assert "압축" in shown(w)
    w.pill.wait_for_timeout(1500)
    assert "밤 산책" in shown(w)
    assert not w.errors, w.errors


def test_tray_is_unchanged(browser):
    w = Desk(browser, "tray")
    # 작업 표시줄에 붙어 있을 때는 끌기가 없다
    drag(w.pill, (120, 20), (150, 20), (200, 20))
    w.pill.mouse.up()
    assert not w.calls("pill_drag") and w.visible() == []
    w.pill.mouse.move(120, 200)
    for view, kind in (("panel", "click"), ("list", "right")):
        w.input(kind)
        assert w.visible() == [view]
        w.fire(w.pill, "outside-click", None)
        assert w.visible() == []
    # 패널이 열려 있는 동안에는 새 작업이 와도 보던 카드를 그대로 둔다
    w.input("click")
    w.input("leave")
    w.settle()
    w.fire(w.pill, "jobs", JOB)
    w.pill.wait_for_timeout(1000)
    assert "밤 산책" in shown(w)
    assert not w.errors, w.errors


def test_compact_copy_and_download(browser):
    w = Windows(browser)
    w.pill.set_viewport_size({"width": 280, "height": 30})
    info = {"title": "폴더 복사 중", "token": "11:eltTile1", "win": 42, "canPause": True, "canCancel": True}
    copy = {"key": "copy:42:11:eltTile1", "app": "explorer.exe", "name": "파일 탐색기", "value": 0.29, "info": info}
    w.fire(w.pill, "jobs", [copy])
    w.pill.wait_for_function("document.querySelector('#pill').getBoundingClientRect().height === 30", timeout=4000)
    w.pill.wait_for_function("document.querySelector('.layer .t1').getBoundingClientRect().top >= 0", timeout=4000)
    assert w.pill.locator(".layer .t2").inner_text() == "29%"
    for selector in [".t1", ".t2", ".ico", "[data-a=pause]", "[data-a=cancel]"]:
        box = w.pill.locator(".layer " + selector).bounding_box()
        assert box["y"] >= 0 and box["y"] + box["height"] <= 30, (selector, box)
    w.input("click")
    w.settle()
    w.panel.locator("#panel [data-a=pause]").click(timeout=3000)
    w.settle()
    assert w.calls("copy_cmd")[-1] == {"win": 42, "token": info["token"], "action": "pause"}
    assert not w.errors, w.errors

    w = Windows(browser)
    job = {"key": "download:2", "app": "browser.exe", "name": "브라우저", "value": None, "info": None}
    w.fire(w.pill, "jobs", [job])
    w.pill.wait_for_timeout(400)
    w.input("click")
    w.settle()
    assert w.panel.locator("#panel .unit").is_hidden()
    assert not w.panel.locator("#panel [data-a=quit]").count()
    assert "다운로드" in w.pill.locator(".layer .t1").inner_text()
    w.fire(w.pill, "jobs", [dict(job, value=0.58)])
    w.settle()
    w.panel.wait_for_function("document.querySelector('#panel .num').innerText === '58'", timeout=4000)
    assert w.panel.locator("#panel .unit").is_visible()
    assert not w.errors, w.errors


def test_widget(browser):
    w = Desk(browser, place="widget")
    w.pill.mouse.click(120, 20)
    assert w.visible() == ["panel"]
    drag(w.pill, (120, 20), (137, 20))
    w.pill.mouse.up()
    assert w.calls("pill_drag") == [{"x": 120, "y": 20}]
    w.fire(w.pill, "outside-click", None)
    assert w.visible() == ["panel"]
    w.fire(w.pill, "settings", {"place": "desk"})
    assert w.visible() == []
    assert not w.errors, w.errors


def test_completion(browser):
    w = Windows(browser)
    for progress, badges in [(0.96, 0), (1.0, 1)]:
        w.fire(w.pill, "jobs", [dict(JOB[0], value=progress)])
        assert w.pill.locator(".layer:not(.finished)").count() > 0
        w.fire(w.pill, "jobs", [])
        assert w.pill.locator(".layer.finished").count() == badges
    assert not w.errors, w.errors


TESTS = [test_widget, test_completion, test_compact_copy_and_download, test_drag_or_click, test_other_inputs, test_stays_open, test_opens_below, test_long_list_below, test_returns_while_open, test_tray_is_unchanged]

if __name__ == "__main__":
    main(TESTS)
