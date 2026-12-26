"""정보 창(src/about.html)의 화면 시험: 두 언어, 밝게·어둡게, 여러 배율에서 글자가 잘리지 않고 읽히는지, 버튼이 앱에 부탁하는지."""
import json
from _browser import main
from strings_test import ROOT, strings

TEXT = strings()
CONF = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
ABOUT = {"name": CONF["productName"], "version": CONF["version"], "page": CONF["bundle"]["homepage"], "sponsor": ["GitHub Sponsors", "Buy Me a Coffee"], "logo": (ROOT / "src-tauri/icons/icon.svg").read_text(encoding="utf-8")}
SIZE = {"width": 340, "height": 400}        # about.rs의 inner_size
LOOK = """(() => {
  const rgb = c => c.match(/[\\d.]+/g).map(Number), back = rgb(getComputedStyle(document.body).backgroundColor);
  const light = ([r, g, b]) => { const f = v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; return .2126*f(r) + .7152*f(g) + .0722*f(b) };
  return [...document.querySelectorAll('h1, p, b, button span, #sponsor button')].map(e => {
    const [r, g, b, a = 1] = rgb(getComputedStyle(e).color), mix = [r, g, b].map((v, i) => v*a + back[i]*(1 - a));
    const [x, y] = [light(mix), light(back)].sort((m, n) => n - m), box = e.getBoundingClientRect();
    return { text: e.innerText, contrast: (x + .05) / (y + .05), inside: box.left >= 0 && box.right <= innerWidth && box.top >= 0 && box.bottom <= innerHeight && e.scrollWidth <= e.clientWidth + 1 || getComputedStyle(e).display === 'inline' };
  });
})()"""


def open_page(browser, lang, scheme="light", scale=1):
    page = browser.new_page(viewport=SIZE, color_scheme=scheme)
    page.send("Emulation.setDeviceMetricsOverride", {**SIZE, "deviceScaleFactor": scale, "mobile": False}) if hasattr(page, "send") else None
    page.errors = []
    page.on("pageerror", page.errors.append)
    page.add_init_script(f"""window.about = {json.dumps({**ABOUT, 'lang': lang})}; window.calls = []; window.heard = {{}};
        window.__TAURI__ = {{ core: {{ invoke: async (c, args) => (calls.push(args ? [c, args] : c), c === 'about' ? about : null) }}, event: {{ listen: (n, f) => heard[n] = f }} }};""")
    page.goto((ROOT / "src/about.html").as_uri())
    page.wait_for_function("() => document.title")
    return page


def test_reads_well(browser):
    for lang, n in (("ko", 0), ("en", 1)):
        for scheme in ("light", "dark"):
            for scale in (1, 1.5, 2):
                page = open_page(browser, lang, scheme, scale)
                look = page.evaluate(LOOK)
                words = " | ".join(e["text"] for e in look)
                for want in (ABOUT["name"], ABOUT["version"], "github.com/", TEXT["about.page"][n], TEXT["about.sponsor"][n], *ABOUT["sponsor"]):
                    assert want in words, (lang, want, words)
                bad = [e for e in look if not e["inside"] or e["contrast"] < 4.5]
                assert not bad, (lang, scheme, scale, bad)
                assert page.evaluate("document.documentElement.scrollHeight <= innerHeight && document.documentElement.scrollWidth <= innerWidth")
                assert page.evaluate("(async () => { const i = document.querySelector('img'); await i.decode(); return i.naturalWidth > 0 })()")
                assert page.evaluate("document.title") == TEXT["about"][n].replace("{app}", ABOUT["name"])
                assert not page.errors, page.errors


def test_opens_the_page_through_the_app(browser):
    """주소는 앱이 정한다. 화면은 열어 달라고만 한다."""
    page = open_page(browser, "ko")
    page.locator("#page").click()
    page.evaluate("[...document.querySelectorAll('#sponsor button')].forEach(b => b.click())")
    assert page.evaluate("calls") == ["about", "open_page", ["open_sponsor", {"n": 0}], ["open_sponsor", {"n": 1}]]


def test_follows_the_language(browser):
    page = open_page(browser, "ko")
    page.evaluate("(() => { about.lang = 'en'; heard.settings(); })()")
    page.wait_for_function("() => document.documentElement.lang === 'en'")
    text = page.evaluate("document.body.innerText")
    assert TEXT["about.page"][1] in text and TEXT["about.sponsor"][1] in text
    assert text.count(ABOUT["sponsor"][0]) == 1, "언어를 바꿔도 버튼이 늘지 않는다"


if __name__ == "__main__":
    main([test_reads_well, test_opens_the_page_through_the_app, test_follows_the_language])
