"""온갖 제목과 잇달아 오는 새 작업. 제목은 웹 페이지가 마음대로 정하므로 무엇이 와도 글자로만 보여야 한다."""
from _browser import main
from list_ui import SPOTIFY, YOUTUBE, Windows, media

ARABIC = "أغنية طويلة جدا عن المطر والليل والمدينة التي لا تنام أبدا في الشتاء"
HEBREW = "שיר ארוך מאוד על הגשם והלילה והעיר שלא ישנה לעולם בחורף הקר"
# 요소 안에서 첫 글자와 마지막 글자가 보이는지, 어디에 붙어 있는지
EDGES = """e => {
  const box = e.getBoundingClientRect(), node = e.firstElementChild.firstChild, n = node.length;
  const seen = i => { const r = document.createRange(); r.setStart(node, i); r.setEnd(node, i + 1);
    const a = r.getBoundingClientRect(); return a.left >= box.left - 1 && a.right <= box.right + 1; };
  const all = document.createRange(); all.selectNodeContents(node); const a = all.getBoundingClientRect();
  return { first: seen(0), last: seen(n - 1), gap: Math.round(a.left - box.left), cut: a.width > box.width + 1 };
}"""


def job(key, value=.3, name="파일 탐색기"):
    return {"key": key, "app": "explorer.exe", "name": name, "value": value, "info": None}


def shown(w):
    """지금 상태창에 보이는 제목"""
    return w.pill.evaluate("""() => { const p = document.querySelector('#pill').getBoundingClientRect();
      return [...document.querySelectorAll('#pill-stack [data-id]')].filter(e => { const r = e.getBoundingClientRect();
        return Math.abs(r.top + r.height/2 - p.top - p.height/2) < 6 && +getComputedStyle(e).opacity > .5; }).map(e => e.querySelector('.t1').textContent)[0] }""")


def test_returns_to_the_first_card_after_two_new_jobs(browser):
    w = Windows(browser)
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(600)
    assert shown(w) == "밤 산책"
    w.fire(w.pill, "jobs", [job("a", name="복사")])
    w.pill.wait_for_timeout(600)
    assert shown(w).startswith("복사"), shown(w)
    w.fire(w.pill, "jobs", [job("a", name="복사"), job("b", name="설치")])     # 돌아가기 전에 하나 더
    w.pill.wait_for_timeout(600)
    assert shown(w).startswith("설치"), shown(w)
    w.pill.wait_for_timeout(2200)
    assert shown(w) == "밤 산책", shown(w)
    assert not w.errors, w.errors


def test_right_to_left_titles_keep_their_beginning(browser):
    w = Windows(browser)
    for title in (ARABIC, HEBREW):
        w.media(media("Spotify.exe#0", "Spotify", title))
        w.pill.wait_for_timeout(250)
        seen = w.pill.locator(".t1").first.evaluate(EDGES)
        assert seen["cut"] and seen["first"], (title[:8], seen)
    # 짧으면 다른 제목처럼 왼쪽에 붙는다
    w.media(media("Spotify.exe#0", "Spotify", "أغنية"))
    w.pill.wait_for_timeout(250)
    seen = w.pill.locator(".t1").first.evaluate(EDGES)
    assert seen["first"] and seen["last"] and abs(seen["gap"]) <= 1, seen
    assert not w.errors, w.errors


def test_right_to_left_titles_in_the_panel(browser):
    w = Windows(browser)
    w.media(dict(media("Spotify.exe#0", "Spotify", ARABIC * 2), artist=HEBREW * 2))
    w.pill.wait_for_timeout(300)
    w.input("click")
    w.settle()
    w.panel.wait_for_timeout(700)
    for part in (".m-title", ".m-artist"):
        seen = w.panel.locator(part).first.evaluate(EDGES)
        assert seen["cut"] and seen["first"], (part, seen)


def test_any_title_is_only_text(browser):
    w = Windows(browser)
    odd = ["<img src=x onerror=window.hacked=1>", "<script>window.hacked=1</script>", "</div></body>", "${window.hacked=1}", "&lt;b&gt; &amp;",
           "👨‍👩‍👧‍👦🎧" * 40, "가" * 5000, "\u202e거꾸로\u202c", "줄\n바꿈\t탭", "\u0000\ufffd\ud7ff", "' \" ` \\", "Z͑ͫ̓ͪ̂ͫ̽͏̴̙̤̞͉͚̯̞̠͍A̴̵̜̰͔ͫ͗͢L̠ͨͧͩ͘G̴̻͈͍͔̹̑͗̎̅͛́Ǫ̵̹̻̝̳͂̌̌͘" * 3]
    for title in odd:
        w.media(dict(YOUTUBE, title=title, artist=title, key=title[:20]))
        w.pill.wait_for_timeout(120)
        assert w.pill.locator(".t1").first.evaluate("e => e.textContent") == title
        # 상태창 크기와 줄 수가 흐트러지지 않는다
        assert w.pill.locator(".t1").first.evaluate("e => e.getClientRects().length === 1 && e.offsetHeight <= 22 && !e.firstElementChild.children.length")
    w.input("right")
    w.settle()
    w.panel.wait_for_timeout(500)
    for p in (w.pill, w.panel):
        assert p.evaluate("window.hacked === undefined")
        assert p.evaluate("document.documentElement.scrollWidth <= innerWidth")
    assert not w.errors, w.errors


def test_cards_come_and_go_without_leftovers(browser):
    """재생과 작업이 수백 번 생기고 없어져도 화면에 찌꺼기가 쌓이지 않는다"""
    w = Windows(browser)
    count = "document.querySelectorAll('*').length"
    churn = """([m, from, to]) => { for (let i = from; i < to; i++) {
      const cards = Array.from({length: i % 4}, (_, k) => ({...m, id:'tab:1:' + (i*4+k), key:i + '|' + k, title:'노래 ' + i}));
      fire('media', cards);
      for (const c of cards) fire('media-art', {id:c.id, key:c.key, art:null});
      fire('jobs', i % 3 ? [{key:'j'+i, app:'explorer.exe', name:'복사', value:.5, info:null}] : []);
    } fire('media', [m]); fire('jobs', []); }"""
    w.media(YOUTUBE)
    w.pill.evaluate(churn, [YOUTUBE, 0, 20])
    w.pill.wait_for_timeout(1500)
    before = w.pill.evaluate(count)
    w.pill.evaluate(churn, [YOUTUBE, 20, 420])
    w.pill.wait_for_timeout(1500)
    assert w.pill.evaluate(count) == before, (before, w.pill.evaluate(count))
    w.input("right")
    w.settle()
    arts = w.pill.evaluate("() => { sent.length = 0; fire('ui-hello'); return Object.keys(sent.find(e => e[0] === 'ui-assets')[1].arts).length }")
    assert arts <= 1, arts
    assert shown(w) == "겨울 숲"
    assert not w.errors, w.errors


TESTS = [test_returns_to_the_first_card_after_two_new_jobs, test_right_to_left_titles_keep_their_beginning, test_right_to_left_titles_in_the_panel,
         test_any_title_is_only_text, test_cards_come_and_go_without_leftovers]
if __name__ == "__main__":
    main(TESTS)
