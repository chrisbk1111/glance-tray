"""언어 시험: 영어와 한국어로 모든 상태를 띄워, 다른 언어의 글자가 섞이거나 잘린 글자가 없는지 본다. 켜 둔 채 언어를 바꾸는 것도 본다.
앱이 정한 언어는 설정과 함께 ui로 온다(lib.rs). 문구가 빠졌는지는 strings_test.py가 본다."""
import json
import re
from _browser import main
from list_ui import Windows, media

HANGUL = re.compile("[ㄱ-ㅎㅏ-ㅣ가-힣]")
# 보이는 글자 하나하나가 상자 안에 다 들어가는지. 말줄임표가 생기거나 옆으로 밀려난 것을 찾는다.
LOOK = """
window.look = () => {
  const words = [], clipped = [];
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; n = walk.nextNode();){
    const e = n.parentElement, text = n.data.trim();
    if (!text || e.closest('script,.layer.off') || !e.checkVisibility({ opacityProperty:true, visibilityProperty:true })) continue;
    words.push(text);
    const range = document.createRange(); range.selectNodeContents(n);
    const r = range.getBoundingClientRect();
    for (let p = e; p && p !== document.body; p = p.parentElement){
      const b = p.getBoundingClientRect();
      if (getComputedStyle(p).overflowX !== 'visible' && (r.left < b.left - 1 || r.right > b.right + 1)){ clipped.push(text); break; }
    }
    if (r.left < 0 || r.right > innerWidth) clipped.push(text);
  }
  for (const e of document.querySelectorAll('[title],[aria-label]')) for (const a of ['title', 'aria-label']) if (e.getAttribute(a)) words.push(e.getAttribute(a));
  return { words, clipped };
};
"""


class Lang(Windows):
    def __init__(self, browser, ui, extra=""):
        super().__init__(browser, LOOK + f"""
const invoke = __TAURI__.core.invoke;
__TAURI__.core.invoke = async (cmd, a) => {{
  if (cmd === window.fails) throw 'no';
  const r = await invoke(cmd, a);
  return cmd === 'get_settings' ? {{place:'tray', ui:'{ui}'}} : r;
}};
""" + extra)
        self.ui, self.seen, self.clipped = ui, set(), []

    def check(self, what, *want):
        """지금 두 창에 보이는 글자를 본다. want: 꼭 있어야 할 글자"""
        self.settle(60)
        for page in (self.pill, self.panel):
            page.wait_for_function("!document.getAnimations().some(a => a.playState === 'running')")
            look = page.evaluate("look()")
            self.clipped += [f"{self.ui} {what}: {c}" for c in look["clipped"]]
            self.seen |= set(look["words"])
            if self.ui == "en":
                bad = [w for w in look["words"] if HANGUL.search(w)]
                assert not bad, f"{what}: {bad}"
        for w in want:
            assert any(w in s for s in self.seen), f"{self.ui} {what}: '{w}' 없음\n{sorted(self.seen)}"
        self.seen.clear()

    def click(self, a):
        self.fire(self.pill, "ui-action", {"id": self.id, "a": a})

    @property
    def id(self):
        return self.pill.evaluate("[...document.querySelectorAll('#pill .layer:not(.off)')].at(-1).dataset.id")


def job(value=.4, **info):
    base = {"title": None, "item": "photo.jpg", "itemPath": "C:\\a\\photo.jpg", "from": "C:\\a", "to": "D:\\b", "remaining": "3 (1.2 GB)", "timeLeft": "",
            "speed": "87.5MB/s", "paused": False, "canPause": True, "canCancel": True, "win": 5, "token": "a"}
    return {"key": "copy", "app": "C:\\Windows\\explorer.exe", "name": "Files", "value": value, "info": {**base, **info}}


SITE = media("Zen#0", "Zen", "Song", "chzzk.naver.com")
WORDS = {
    "en": dict(idle="Nothing is playing", site="CHZZK", tip="Scroll to adjust", muted="Muted", failed="Volume didn't change", waiting="No sound yet", playing="Playing",
               paused="Paused", closing="Closing…", tab="Close tab", scope="Volume applies to all of Zen", app="Close Player", stopped="Paused at 40%", running="In progress",
               to="To", speed="Speed", resume="Resume", cancel="Cancel", error="Didn't work", done="Done", dismiss="Dismiss", hide="Hide Zen", undo="Bring it back", hidden="Only hidden apps", nap="Pausing in 117 min", working="Setup is working", untitled="Untitled",
               hints=["Can't tell which window", "The app wants you", "still playing", "no open window", "Couldn't close it"],
               tabs=["the sidebar is hidden", "Essential tabs", "another space", "can't tell which tab", "Couldn't close the tab"], sidebar="Open Zen's sidebar", download="Downloading in Chrome"),
    "ko": dict(idle="재생 중인 미디어가 없어요", site="치지직", tip="휠로 조절", muted="음소거", failed="음량 변경 실패", waiting="오디오 연결 대기", playing="재생 중",
               paused="일시정지됨", closing="닫는 중…", tab="탭 닫기", scope="음량은 Zen 전체에 적용돼요", app="Player 끄기", stopped="40%에서 멈춤", running="진행 중",
               to="받는 곳", speed="속도", resume="계속", cancel="취소", error="제어 실패", done="완료", dismiss="닫기", hide="Zen 숨기기", undo="알림 영역 메뉴", hidden="숨긴 앱만", nap="117분 뒤 일시정지", working="Setup 작업 중", untitled="제목 없음",
               hints=["어느 창인지 몰라", "앱에서 닫을지", "아직 재생 중", "열린 창이 없어", "끄지 못했어요"],
               tabs=["사이드바가 접혀", "필수 탭은", "다른 공간", "확실하지 않아", "탭을 닫지 못했어요"], sidebar="Zen 사이드바를 펼치면", download="Chrome 다운로드 중"),
}


def each(browser, test, extra=""):
    for ui in ("en", "ko"):
        w = Lang(browser, ui, extra)
        test(w, WORDS[ui])
        assert not w.errors, w.errors
        assert not w.clipped, "잘린 글자\n" + "\n".join(w.clipped)


def test_idle(browser):
    def test(w, t):
        w.media()
        w.pill.wait_for_function("look().words.length && +getComputedStyle(document.querySelector('#idle')).opacity > .99")
        w.check("안내", t["idle"])
        w.fire(w.pill, "settings", {"place": "tray", "ui": w.ui, "hidden": [{"app": "Zen", "name": "Zen"}]})
        w.media(SITE)
        w.check("숨긴 앱", t["hidden"])
        assert w.pill.evaluate("document.documentElement.lang") == w.panel.evaluate("document.documentElement.lang") == w.ui
    each(browser, test)


def test_media(browser):
    def test(w, t):
        w.media(SITE)
        w.settle()
        w.input("click")
        w.check("재생 중", t["site"], t["tip"], t["playing"], t["tab"], t["scope"], t["hide"])
        w.fire(w.pill, "sleep", 7000)
        w.check("타이머", t["nap"])
        w.fire(w.pill, "sleep", None)
        w.click("hide")
        w.check("숨기는 중", t["undo"])
        w.media({**SITE, "playing": False, "title": "", "volume": {"level": 100, "muted": True}})
        w.input("move")
        w.check("멈춤, 음소거", t["paused"], t["untitled"], t["muted"])
        w.media({**SITE, "volume": None})
        w.click("mute")
        w.check("오디오 없음", t["waiting"])
        # 앱이 음량을 못 바꿨다고 알린 때
        w.media(SITE)
        w.pill.evaluate("window.fails = 'volume_cmd'")
        w.click("mute")
        w.check("음량 실패", t["failed"])
    each(browser, test)


def test_closing(browser):
    def test(w, t):
        def close(answer):
            w.pill.evaluate("a => { answer.close_cmd = a; }", answer)
            w.click("quit")
        app = media("Player.exe#0", "Player", "Song")
        w.media(app)
        w.settle()
        w.input("click")
        w.check("앱", t["app"])
        for answer, want in zip(("unknown", "confirm", "playing", "nowindow", "missing"), t["hints"]):
            close(answer)
            w.check(answer, want)
        w.media(SITE)
        w.settle()
        for answer, want in zip(("hidden", "essential", "away", "unsure", "missing"), t["tabs"]):
            close(answer)
            w.check(answer, want)
        # 사이드바를 펼치기를 기다리는 동안과 닫는 동안
        w.pill.evaluate("""() => { const f = __TAURI__.core.invoke; __TAURI__.core.invoke = (c, a) => c !== 'close_cmd' ? f(c, a) : a.waitOpen ? new Promise(() => {}) : Promise.resolve('hidden'); }""")
        w.click("quit")
        w.check("기다림", t["sidebar"], t["closing"])
    each(browser, test)


def test_copy(browser):
    def test(w, t):
        w.fire(w.pill, "jobs", [job()])
        w.settle()
        w.input("click")
        # 남은 시간은 Windows 언어로 온다. 영어는 길어서 상태창에서만 줄인다.
        w.fire(w.pill, "jobs", [job(timeLeft="About 45 seconds remaining")])
        w.check("남은 시간", "40%, 45 seconds left", "About 45 seconds remaining")
        w.fire(w.pill, "jobs", [job()])
        w.check("복사", t["running"], t["to"], t["speed"], t["cancel"])
        w.fire(w.pill, "jobs", [job(paused=True)])
        w.check("멈춤", t["stopped"], t["resume"])
        w.pill.evaluate("window.fails = 'copy_cmd'")
        w.click("cancel")
        w.check("실패", t["error"])
        w.fire(w.pill, "jobs", [job(1.0)])
        w.pill.wait_for_timeout(2600)
        w.fire(w.pill, "jobs", [])
        w.check("끝", t["done"], t["dismiss"])
    each(browser, test)


def test_other_jobs(browser):
    def test(w, t):
        setup = {"key": "s", "app": "C:\\Setup.exe", "name": "Setup", "value": .4, "info": None}
        w.fire(w.pill, "jobs", [setup])
        w.settle()
        w.input("click")
        w.check("다른 앱", t["working"])
        w.fire(w.pill, "jobs", [{**setup, "key": "download:1", "app": "chrome.exe", "name": "Chrome", "value": None}])
        w.settle(400)
        w.input("click")
        w.check("다운로드", t["download"], t["running"])
    each(browser, test)


def test_switch(browser):
    """켜 둔 채 메뉴에서 언어를 바꾸면 두 창이 바로 그 언어로 바뀌고, 보던 것과 고른 것은 그대로다."""
    w = Lang(browser, "ko")
    w.media(SITE, media("Player.exe#0", "Player", "Song"))
    w.fire(w.pill, "jobs", [job(timeLeft="")])
    w.pill.wait_for_timeout(2200)
    w.fire(w.pill, "ui-action", {"id": w.pill.evaluate("[...document.querySelectorAll('#pill .layer')].find(e => e.textContent.includes('Song')).dataset.id"), "a": "goto"})
    w.input("click")
    w.check("한국어")
    before = w.id
    for ui in ("en", "ko", "en"):
        w.ui = ui
        for page in (w.pill, w.panel):
            w.fire(page, "settings", {"place": "tray", "mode": "C", "ui": ui})
        w.check(f"바꾼 뒤 {ui}", WORDS[ui]["playing"], *({"en": ["Previous", "All cards", "Details"], "ko": ["이전 곡", "상태창 목록", "작업 자세히 보기"]}[ui]))
        assert w.id == before and w.panel.locator("#panel").is_visible()
        assert w.pill.evaluate("document.documentElement.lang") == ui
    # 목록도 바뀐다
    w.input("right")
    w.settle(300)
    w.panel.wait_for_timeout(500)
    w.check("목록")
    assert w.panel.locator(".card").count() == 3
    assert not w.errors, w.errors


def test_finished_title(browser):
    """복사 창의 제목은 Windows 언어로 온다. 앱의 언어와 달라도 끝난 뒤에는 '~ 중'으로 남지 않는다."""
    w = Lang(browser, "en")
    for before, after in (("Copying 4 items from A to B", "Copied 4 items from A to B"), ("Moving 1 item from A to B", "Moved 1 item from A to B"),
                          ("A에서 B(으)로 4개 항목 복사 중", "A에서 B(으)로 4개 항목 복사 완료"), ("Kopieren von 4 Elementen", "Kopieren von 4 Elementen")):
        w.fire(w.pill, "jobs", [job(1.0, title=before)])
        w.pill.wait_for_timeout(150)
        assert before in w.pill.locator("#pill .layer:not(.off) .t1").inner_text()
        w.fire(w.pill, "jobs", [])
        w.pill.wait_for_timeout(100)
        assert w.pill.locator("#pill .layer:not(.off) .t1").inner_text() == after
        w.click("dismiss")
        w.pill.wait_for_timeout(500)
    assert not w.errors, w.errors


TESTS = [test_idle, test_media, test_closing, test_copy, test_other_jobs, test_switch, test_finished_title]
if __name__ == "__main__":
    main(TESTS)
