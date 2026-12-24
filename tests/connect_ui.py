"""연결 창(src/connect.html)의 화면 시험: 두 언어, 밝게·어둡게에서 읽히는지, 브라우저마다 맞는 방법이 나오는지, 연결되면 바로 바뀌는지."""
import json
from _browser import main
from strings_test import ROOT, strings

TEXT = strings()
SIZE = {"width": 440, "height": 600}        # connect.rs의 open
FOLDER = r"C:\Users\someone\AppData\Local\some.app\extension"
b = lambda name, gecko=False, state="off", way="folder", address="chrome://extensions", other=False: dict(name=name, gecko=gecko, state=state, way=way, address=address, other=other)
LIST = [b("Chrome"), b("Edge", way="store", other=True), b("Firefox Developer Edition", True, way="file"), b("Zen", True, "on"), b("Waterfox", True, "before", address="about:debugging#/runtime/this-firefox")]
LOOK = """(() => {
  const rgb = c => c.match(/[\\d.]+/g).map(Number);
  const light = ([r, g, b]) => { const f = v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; return .2126*f(r) + .7152*f(g) + .0722*f(b) };
  const under = e => { for (; e; e = e.parentElement){ const c = rgb(getComputedStyle(e).backgroundColor); if (c[3] === undefined || c[3] > .9) return c; } return [255, 255, 255]; };
  return [...document.querySelectorAll('h1, p, li, button, code, .name, .state')].filter(e => e.offsetParent).map(e => {
    const back = under(e), [r, g, b, a = 1] = rgb(getComputedStyle(e).color), mix = [r, g, b].map((v, i) => v*a + back[i]*(1 - a));
    const [x, y] = [light(mix), light(back)].sort((m, n) => n - m), box = e.getBoundingClientRect();
    return { text: e.innerText, contrast: (x + .05) / (y + .05), inside: box.left >= 0 && box.right <= innerWidth && (e.matches('code, .go') || e.scrollWidth <= e.clientWidth + 1) };
  });
})()"""


def open_page(browser, lang="ko", scheme="light", browsers=LIST):
    page = browser.new_page(viewport=SIZE, color_scheme=scheme)
    page.errors = []
    page.on("pageerror", page.errors.append)
    page.add_init_script(f"""window.state = {json.dumps(dict(lang=lang, folder=FOLDER, browsers=browsers))}; window.calls = []; window.heard = {{}}; window.answer = true; window.copied = [];
        Object.defineProperty(navigator, 'clipboard', {{ value: {{ writeText: async t => {{ copied.push(t) }} }} }});
        window.__TAURI__ = {{ core: {{ invoke: async (c, a) => {{
          if (c === 'connect_list') return structuredClone(state);
          if (c === 'connect_icon') return a.name === 'Chrome' ? {{ rgba: btoa('\\xff\\x00\\x00\\xff'.repeat(4)), w: 2, h: 2 }} : {{ url: null, rgba: null }};
          calls.push(a); return answer; }} }}, event: {{ listen: (n, f) => heard[n] = f }} }};""")
    page.goto((ROOT / "src/connect.html").as_uri())
    page.wait_for_function("() => document.title")
    return page


def pick(page, name):
    page.evaluate(f"[...document.querySelectorAll('.browser')].find(b => b.dataset.name === {json.dumps(name)}).querySelector('.row').click()")
    assert page.evaluate("document.querySelectorAll('.browser.open').length") == 1
    return page.evaluate("document.querySelector('.browser.open .steps').innerText")


def test_reads_well(browser):
    for lang in ("ko", "en"):
        for scheme in ("light", "dark"):
            page = open_page(browser, lang, scheme)
            for one in LIST:
                pick(page, one["name"])
                page.evaluate("document.querySelector('.open details')?.setAttribute('open', '')")
                bad = [e for e in page.evaluate(LOOK) if not e["inside"] or e["contrast"] < 4.5]
                assert not bad, (lang, scheme, one["name"], bad)
                assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            assert not page.errors, page.errors


def test_each_browser_gets_its_own_way(browser):
    page = open_page(browser)
    ko = lambda key, app="": TEXT[key][0].replace("{app}", app)
    assert page.evaluate("[...document.querySelectorAll('.state')].map(e => e.textContent)") == [ko("connect." + x["state"]) for x in LIST]
    chrome = pick(page, "Chrome")
    assert "chrome://extensions" in chrome and FOLDER not in chrome and ko("connect.developer") in chrome and ko("connect.agree") in chrome and ko("connect.keep") in chrome
    page.evaluate("document.querySelectorAll('.open .copy button:not(.go)').forEach(b => b.click())")
    page.wait_for_function("() => copied.length === 2")
    assert page.evaluate("copied") == ["chrome://extensions", FOLDER]
    assert ko("connect.copied") in page.evaluate("document.querySelector('.open .copy').innerText")
    page.evaluate("document.querySelectorAll('.open .go').forEach(b => b.click())")
    edge = pick(page, "Edge")
    assert ko("connect.store-1", "Edge") in edge and ko("connect.other-store") in edge and ko("connect.agree") in edge
    assert ko("connect.by-hand") in edge and "chrome://extensions" not in edge and ko("connect.developer") not in edge, "직접 불러오는 방법은 접혀 있다"
    page.evaluate("document.querySelector('.open details').open = true")
    page.wait_for_function("() => byHand")
    page.evaluate("(() => { state.browsers[0].state = 'before' })()")       # 다른 브라우저가 달라져 다시 그려도 펼친 채로 남는다
    page.wait_for_function("() => document.querySelector('.browser').classList.contains('before')")
    assert "chrome://extensions" in page.evaluate("document.querySelector('.open .steps').innerText")
    page.evaluate("document.querySelector('.open .copy.bare button').click()")
    page.wait_for_function("() => copied.length === 3")
    assert page.evaluate("copied[2]") == FOLDER
    page.evaluate("document.querySelector('.open .main').click()")
    fox = pick(page, "Firefox Developer Edition")
    assert ko("connect.file") in fox and "about:debugging" not in fox and ko("connect.other-store") not in fox and ko("connect.agree") not in fox
    page.evaluate("document.querySelector('.open .main').click()")
    assert page.evaluate("calls") == [dict(name="Chrome", what="browser"), dict(name="Chrome", what="folder"), dict(name="Edge", what="store"), dict(name="Firefox Developer Edition", what="file")]
    assert pick(page, "Zen").strip() == ko("connect.on-note")
    old = pick(page, "Waterfox")
    assert ko("connect.before-note") in old and "about:debugging#/runtime/this-firefox" in old and ko("connect.again", "Waterfox") in old and ko("connect.developer") not in old


def test_shows_the_connection_at_once(browser):
    page = open_page(browser)
    pick(page, "Chrome")
    page.evaluate("(() => { const s = document.querySelector('.open .steps'); s.mark = 1; window.kept = s })()")
    page.wait_for_timeout(1800)
    assert page.evaluate("document.querySelector('.open .steps') === kept"), "달라진 것이 없으면 다시 그리지 않는다"
    page.evaluate("state.browsers[0].state = 'on'")
    page.wait_for_function("() => document.querySelector('.browser').classList.contains('on')")
    assert page.evaluate("document.querySelector('.open .steps').innerText").strip() == TEXT["connect.on-note"][0]
    assert page.evaluate("!!document.querySelector('.browser canvas')")
    page.evaluate("(() => { state.lang = 'en'; heard.settings() })()")
    page.wait_for_function("() => document.documentElement.lang === 'en'")
    assert TEXT["connect.on"][1] in page.evaluate("document.body.innerText")


def test_says_so_when_nothing_opens(browser):
    page = open_page(browser)
    pick(page, "Edge")
    page.evaluate("answer = false")
    page.evaluate("document.querySelector('.open .main').click()")
    page.wait_for_function("() => !!document.querySelector('.failed')")
    assert page.evaluate("document.querySelector('.failed').textContent") == TEXT["connect.failed"][0]
    page = open_page(browser, browsers=[])
    assert TEXT["connect.none"][0] in page.evaluate("document.body.innerText")


if __name__ == "__main__":
    main([test_reads_well, test_each_browser_gets_its_own_way, test_shows_the_connection_at_once, test_says_so_when_nothing_opens])
