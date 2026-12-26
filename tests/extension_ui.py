"""브라우저 확장 프로그램 시험. 진짜 확장 API와 상태창 앱 대신 흉내를 넣고, 소리는 내지 않는다."""
import base64
from pathlib import Path
from _browser import main

EXT = Path(__file__).resolve().parents[1] / "extension"
BLANK = (EXT / "manifest.json").as_uri()      # 아무 페이지나 하나 열면 된다
FAKE = """
window.app = null; window.toApp = []; window.dials = 0; window.fetched = []; window.stored = {}; window.updated = []; window.removed = [];
window.kept = window.kept ?? { agreed: true }; window.opened = []; window.scheme = window.scheme ?? 'chrome-extension';
window.tabsNow = {};
const hub = () => { const fns = []; return { addListener: f => fns.push(f), fire: (...a) => fns.forEach(f => f(...a)) }; };
window.on = { connect: hub(), updated: hub(), removed: hub(), installed: hub(), clicked: hub(), kept: hub(), granted: hub() };
window.chrome = {
  runtime: { onConnect: on.connect, onInstalled: on.installed, getURL: p => scheme + '://id/' + p, lastError: undefined, connectNative(){
    dials++; const p = { onMessage: hub(), onDisconnect: hub(), postMessage: m => toApp.push(structuredClone(m)), disconnect(){ window.app = null; } };
    window.app = p; return p; } },
  storage: { session: { get: async k => k in stored ? { [k]: stored[k] } : {}, set: async o => { Object.assign(stored, o); } },
    local: { get: async k => k in kept ? { [k]: kept[k] } : {}, set: async o => { const was = { ...kept }; Object.assign(kept, o); for (const k in o) on.kept.fire({ [k]: { oldValue: was[k], newValue: o[k] } }, 'local'); } }, onChanged: on.kept },
  tabs: { get: async id => { if (!tabsNow[id]) throw new Error('no tab'); return tabsNow[id]; }, update: (id, c) => updated.push([id, c]), remove: id => removed.push(id),
    query: async () => [], create: async o => { opened.push(o.url); }, onUpdated: on.updated, onRemoved: on.removed },
  action: { onClicked: on.clicked }, permissions: { contains: async () => false, request: async () => false, onRemoved: hub(), onAdded: on.granted }, scripting: { executeScript: async () => {} },
};
window.fetch = async url => { fetched.push(url); return { blob: async () => new Blob([new Uint8Array([1,2,3])], { type:'image/png' }) }; };
/* 웹 페이지 하나가 연결한다 */
window.page = (id, tab, frame = 0) => { tabsNow[id] = { id, title:'탭 ' + id, url:'https://music.example.com/' + id, audible:true, mutedInfo:{muted:false}, favIconUrl:'', ...tab };
  const p = { name:'media', got:[], sender:{ tab: tabsNow[id], frameId: frame }, onMessage: hub(), onDisconnect: hub(), postMessage: m => p.got.push(m) };
  on.connect.fire(p); return p; };
window.playing = more => ({ gain:1, playing:true, silent:false, position:3, duration:200, rate:1, canSeek:true, prev:false, next:true, title:'노래', artist:'가수', art:'', frame:'', ...more });
window.last = () => toApp.filter(m => m.type === 'tabs').at(-1)?.tabs;
"""


def background(browser, before=""):
    page = browser.new_page(viewport={"width": 300, "height": 200})
    page.errors = []
    page.on("pageerror", lambda e: page.errors.append(str(e)))
    page.goto(BLANK)
    page.evaluate("s => (0, eval)(s)", before + FAKE + "\n;(() => {" + (EXT / "background.js").read_text(encoding="utf-8") + "})();")
    return page


def test_each_tab_gets_its_own_card_and_commands(browser):
    page = background(browser)
    page.evaluate("""() => { window.a = page(1); window.b = page(2); a.onMessage.fire(playing({title:'하나'})); b.onMessage.fire(playing({title:'둘'})); }""")
    page.wait_for_timeout(200)
    assert page.evaluate("last().map(t => [t.id, t.name, t.level])") == [[1, "하나", 100], [2, "둘", 100]]
    page.evaluate("""() => { app.onMessage.fire({tab:2, do:'volume', value:30}); app.onMessage.fire({tab:2, do:'next'}); app.onMessage.fire({tab:2, do:'pause'}); app.onMessage.fire({tab:1, do:'mute', value:true});
      app.onMessage.fire({tab:9, do:'close'}); app.onMessage.fire({tab:2, do:'close'}); app.onMessage.fire({tab:1, do:'__proto__', value:1}); app.onMessage.fire(null); }""")
    page.wait_for_timeout(200)
    assert page.evaluate("last().map(t => t.level)") == [100, 30]
    assert page.evaluate("b.got.map(m => [m.do, m.value ?? null])") == [["gain", 1], ["gain", .3], ["next", None], ["pause", None]]
    assert page.evaluate("[a.got.length, updated, removed, Object.values(stored)]") == [1, [[1, {"muted": True}]], [2], [30]]
    assert not page.errors, page.errors


def test_nothing_is_sent_before_the_user_agrees(browser):
    """Chrome 웹 스토어: 무엇을 어디에 쓰는지 보여 주고 동의를 받기 전에는 모으지도 보내지도 않는다"""
    page = background(browser, "window.kept = {};")
    page.evaluate("() => { on.installed.fire({reason:'install'}); window.a = page(1); a.onMessage.fire(playing()); on.updated.fire(1, {title:'x'}); }")
    page.wait_for_timeout(300)
    assert page.evaluate("[dials, toApp, fetched, opened]") == [0, [], [], ["chrome-extension://id/welcome.html"]]
    # 동의하면 열려 있던 탭도 바로 나온다. 페이지는 음량을 받으면 지금 상태를 다시 알린다.
    page.evaluate("() => { a.got.length = 0; return chrome.storage.local.set({agreed:true}); }")
    page.wait_for_timeout(100)
    assert page.evaluate("a.got") == [{"do": "gain", "value": 1}]
    page.evaluate("() => a.onMessage.fire(playing({title:'이제'}))")
    page.wait_for_timeout(200)
    assert page.evaluate("[dials, last().map(t => t.name)]") == [1, ["이제"]]
    # 그만 보내기로 하면 카드를 치우고 연결을 끊는다
    page.evaluate("() => chrome.storage.local.set({agreed:false})")
    page.wait_for_timeout(200)
    assert page.evaluate("[app, last()]") == [None, []]
    page.evaluate("() => { toApp.length = 0; a.onMessage.fire(playing({title:'몰래'})); on.updated.fire(1, {title:'y'}); }")
    page.wait_for_timeout(300)
    assert page.evaluate("[app, dials, toApp]") == [None, 1, []]
    assert not page.errors, page.errors


def test_the_welcome_page_opens_only_when_needed(browser):
    page = background(browser)
    page.evaluate("() => { on.installed.fire({reason:'update'}); on.installed.fire({reason:'chrome_update'}); }")
    page.wait_for_timeout(100)
    assert page.evaluate("opened") == [], "이미 동의한 사람에게는 다시 묻지 않는다"
    page.evaluate("() => on.clicked.fire()")
    assert page.evaluate("opened") == ["chrome-extension://id/welcome.html"], "아이콘을 누르면 언제든 다시 볼 수 있다"
    # 동의 화면이 없던 버전에서 올라온 사람에게는 한 번 묻는다
    page = background(browser, "window.kept = {};")
    page.evaluate("() => { on.installed.fire({reason:'chrome_update'}); }")
    page.wait_for_timeout(100)
    assert page.evaluate("opened") == []
    page.evaluate("() => { on.installed.fire({reason:'update'}); }")
    page.wait_for_timeout(100)
    assert len(page.evaluate("opened")) == 1
    # Firefox는 설치할 때 브라우저가 같은 내용을 보여 주고 동의를 받는다
    page = background(browser, "window.kept = {}; window.scheme = 'moz-extension';")
    page.evaluate("() => { on.installed.fire({reason:'install'}); page(1).onMessage.fire(playing()); }")
    page.wait_for_timeout(200)
    assert page.evaluate("[opened, last().length]") == [[], 1]
    assert not page.errors, page.errors


def welcome(browser, lang="ko", before="", scheme="light"):
    page = browser.new_page(viewport={"width": 1280, "height": 1000}, color_scheme=scheme)
    page.errors = []
    page.on("pageerror", lambda e: page.errors.append(str(e)))
    words = (EXT / f"_locales/{lang}/messages.json").read_text(encoding="utf-8")
    page.add_init_script(f"{before} {FAKE}\nconst words = {words}; chrome.i18n = {{ getMessage: k => words[k]?.message ?? '', getUILanguage: () => '{lang}' }};")
    page.goto((EXT / "welcome.html").as_uri())
    page.wait_for_function("document.body.dataset.ready")
    return page


def test_welcome_page(browser):
    for lang in ("ko", "en"):
        page = welcome(browser, lang, "window.kept = {};")
        assert page.evaluate("[...document.querySelectorAll('[data-i18n]')].filter(e => !e.textContent.trim()).length") == 0, "빠진 문구"
        assert page.locator("#agree").is_visible() and page.locator("#using").is_hidden()
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        # 동의는 버튼을 눌러야만 된다
        assert page.evaluate("kept") == {}
        page.locator("#agree").click()
        page.wait_for_selector("#using")
        assert page.evaluate("kept") == {"agreed": True} and page.locator("#agree").is_hidden()
        page.locator("#stop").click()
        page.wait_for_selector("#agree")
        assert page.evaluate("kept") == {"agreed": False}
        assert not page.errors, page.errors
        page.close()
    # Firefox에서는 브라우저가 이미 물었다
    page = welcome(browser, "en", "window.kept = {}; window.scheme = 'moz-extension';")
    assert page.locator("#agree").is_hidden() and page.locator("#stop").is_hidden() and page.locator("#using").is_visible()


def test_odd_values_from_a_page_are_cleaned(browser):
    """웹 페이지는 page.js 흉내를 내어 아무 값이나 보낼 수 있다"""
    page = background(browser)
    page.evaluate("""() => { window.a = page(1); window.b = page(2); b.onMessage.fire(playing());
      a.onMessage.fire({ playing:'예', silent:0, position:'3', duration:null, rate:{}, canSeek:1, prev:[], next:null, title:{a:1}, artist:7, art:9, frame:['x'], extra:'y'.repeat(1000) }); }""")
    page.wait_for_timeout(200)
    kinds = page.evaluate("last().map(t => Object.entries(t).map(([k, v]) => k + ':' + (typeof v === 'number' && !Number.isFinite(v) ? 'bad' : typeof v)).join())")
    assert len(kinds) == 2 and kinds[0] == kinds[1], kinds
    # 이모지 가운데를 잘라 놓은 제목 (Firefox는 그대로 넘기고, 그러면 앱이 메시지 전체를 읽지 못한다)
    page.evaluate("() => { a.onMessage.fire(playing({title:'노래 \\ud83c'})); tabsNow[1].title = '탭 \\udfb5'; }")
    page.wait_for_timeout(200)
    assert page.evaluate("last().find(t => t.id === 1)")["name"] == "노래 \ufffd"
    page.evaluate("() => { for (const s of [null, 5, 'x', [], {none:'x'}]) a.onMessage.fire(s); a.onMessage.fire(playing({title:'가'.repeat(100000), artist:'나'.repeat(100000), position:-5, rate:1e9, duration:1e300})); }")
    page.wait_for_timeout(200)
    t = page.evaluate("last().find(t => t.id === 1)")
    assert page.evaluate("JSON.stringify(toApp).search(/\\\\u[dD][89a-fA-F]/)") == -1
    assert len(t["name"]) <= 500 and len(t["artist"]) <= 500 and t["position"] >= 0 and t["rate"] <= 16, (len(t["name"]), t["position"], t["rate"])
    assert not page.errors, page.errors


def test_pictures_are_not_fetched_from_the_home_network(browser):
    """그림 주소는 페이지가 정한다. 공유기나 이 PC의 다른 프로그램에 대신 접속해 주지 않는다."""
    page = background(browser)
    inside = ["http://192.168.0.1/reboot.png", "http://10.0.0.5/a", "http://172.20.1.1/a", "http://127.0.0.1:8080/a", "http://localhost/a", "http://nas/a", "http://printer.local/a",
              "http://169.254.169.254/a", "http://[::1]/a", "http://[fd00::1]/a", "http://[fe80::1]/a", "http://[::ffff:192.168.0.1]/a", "http://0.0.0.0/a", "http://2130706433/a", "file:///C:/a.png", "javascript:1"]
    outside = ["https://cdn.example.net/a.png", "http://172.40.1.1/a.png", "https://11.0.0.1/a.png", "data:image/png;base64,AAAA"]
    for i, url in enumerate(inside + outside):
        page.evaluate("([i, art]) => page(i + 1).onMessage.fire(playing({ art }))", [i, url])
    page.wait_for_timeout(300)
    assert page.evaluate("fetched") == outside
    # 집 안 서버의 페이지가 자기 그림을 쓰는 것은 괜찮다
    page.evaluate("() => { fetched.length = 0; page(90, {url:'http://192.168.0.10:8096/web', favIconUrl:'http://192.168.0.10:8096/icon.png'}).onMessage.fire(playing({art:'http://192.168.0.10:8096/art.png'})); }")
    page.wait_for_timeout(300)
    assert sorted(page.evaluate("fetched")) == ["http://192.168.0.10:8096/art.png", "http://192.168.0.10:8096/icon.png"]
    assert not page.errors, page.errors


def test_everything_is_sent_again_when_the_app_restarts(browser):
    page = background(browser)
    page.evaluate("() => { window.a = page(1, {favIconUrl:'https://music.example.com/i.png'}); a.onMessage.fire(playing({art:'https://cdn.example.net/a.png'})); }")
    page.wait_for_timeout(300)
    kinds = "toApp.map(m => m.type).sort()"
    assert page.evaluate(kinds) == ["art", "icon", "tabs"]
    page.evaluate("() => { toApp.length = 0; app.onMessage.fire({type:'hello'}); }")
    page.wait_for_timeout(300)
    assert page.evaluate(kinds) == ["art", "icon", "tabs"]
    # 중계 프로그램이 죽어도 다시 잇는다
    page.evaluate("() => { toApp.length = 0; const old = app; app = null; old.onDisconnect.fire(); }")
    page.wait_for_timeout(6200)
    assert page.evaluate("dials") == 2 and page.evaluate("toApp.length") >= 1
    # 탭을 닫으면 목록에서 빠진다
    page.evaluate("() => { delete tabsNow[1]; on.removed.fire(1); }")
    page.wait_for_timeout(200)
    assert page.evaluate("last()") == []
    assert not page.errors, page.errors


def test_volume_comes_back_when_the_app_is_gone(browser):
    """앱이 꺼지면 줄여 둔 탭을 되돌릴 방법이 없다. 원래 크기로 들려주다가, 앱이 다시 이어지면 정해 둔 음량으로 돌아간다."""
    page = background(browser)
    page.evaluate("() => { window.a = page(1); a.onMessage.fire(playing()); }")
    page.wait_for_timeout(200)
    gains = "a.got.filter(m => m.do === 'gain').map(m => m.value)"
    page.evaluate("() => { app.onMessage.fire({type:'hello'}); app.onMessage.fire({tab:1, do:'volume', value:30}); a.got.length = 0; }")
    # 앱이 스스로 다시 켜지는 동안은 그대로 둔다
    page.evaluate("() => app.onMessage.fire({type:'bye'})")
    page.wait_for_timeout(3000)
    page.evaluate("() => app.onMessage.fire({type:'hello'})")
    page.wait_for_timeout(5500)
    assert page.evaluate(gains) == []
    page.evaluate("() => app.onMessage.fire({type:'bye'})")
    page.wait_for_timeout(5300)
    assert page.evaluate(gains) == [1]
    # 그 사이에 새로 연 같은 사이트의 페이지도 원래 크기
    page.evaluate("() => { window.b = page(1, {}, 7); b.onMessage.fire(playing()); }")
    page.wait_for_timeout(200)
    assert page.evaluate("b.got.filter(m => m.do === 'gain').map(m => m.value)") == [1]
    page.evaluate("() => app.onMessage.fire({type:'hello'})")
    page.wait_for_timeout(200)
    assert page.evaluate(gains) == [1, .3] and page.evaluate("last().map(t => t.level)") == [30]
    # 그만 보내기는 바로 되돌리고, 다시 동의하면 정해 둔 음량으로
    page.evaluate("() => chrome.storage.local.set({agreed:false})")
    assert page.evaluate(gains) == [1, .3, 1]
    page.evaluate("() => chrome.storage.local.set({agreed:true})")
    page.wait_for_timeout(200)
    assert page.evaluate(gains) == [1, .3, 1, .3]
    # 앱이 지워지는 등 중계 프로그램이 아예 켜지지 않아도 되돌린다
    page.evaluate("() => { chrome.runtime.connectNative = () => { throw new Error('no host'); }; const old = app; app = null; old.onDisconnect.fire(); }")
    page.wait_for_timeout(8300)
    assert page.evaluate(gains) == [1, .3, 1, .3, 1]
    assert not page.errors, page.errors


def test_big_pictures_are_made_smaller(browser):
    page = background(browser)
    page.evaluate("""async () => { const c = new OffscreenCanvas(1400, 700), x = c.getContext('2d'), d = x.createImageData(1400, 700);
      for (let i = 0; i < d.data.length; i++) d.data[i] = i % 4 === 3 ? 255 : Math.random() * 256;
      x.putImageData(d, 0, 0); const big = await c.convertToBlob(); window.size = big.size; window.fetch = async () => ({ blob: async () => big });
      window.a = page(1); a.onMessage.fire(playing({art:'https://cdn.example.net/a.png'})); }""")
    page.wait_for_function("toApp.some(m => m.type === 'art')")
    size, art = page.evaluate("""async () => { const { data } = toApp.find(m => m.type === 'art'); const i = new Image(); i.src = data; await i.decode(); return [size, [i.naturalWidth, i.naturalHeight, data.length < 800000]]; }""")
    assert size > 600000 and art == [512, 256, True]
    assert not page.errors, page.errors


PAGE_WORLD = """
window.states = []; addEventListener('glance-tray:state', e => states.push(JSON.parse(e.detail)));
window.tell = msg => dispatchEvent(new CustomEvent('taskbar-status:do', { detail: typeof msg === 'string' ? msg : JSON.stringify(msg) }));
/* 소리 없는 WAV */
window.wav = seconds => { const n = 8000 * seconds, b = new DataView(new ArrayBuffer(44 + n)); const s = (at, t) => [...t].forEach((c, i) => b.setUint8(at + i, c.charCodeAt(0)));
  s(0,'RIFF'); b.setUint32(4, 36+n, true); s(8,'WAVEfmt '); b.setUint32(16,16,true); b.setUint16(20,1,true); b.setUint16(22,1,true); b.setUint32(24,8000,true); b.setUint32(28,8000,true); b.setUint16(32,1,true); b.setUint16(34,8,true);
  s(36,'data'); b.setUint32(40,n,true); for (let i = 0; i < n; i++) b.setUint8(44+i,128); return URL.createObjectURL(new Blob([b], {type:'audio/wav'})); };
"""


def test_page_volume_is_a_multiplier(browser):
    """상태창에서 줄여도 사이트가 보는 음량 값은 그대로이고, 잘못된 명령은 무시한다"""
    page = browser.new_page(viewport={"width": 300, "height": 200})
    page.goto(BLANK)
    page.evaluate("s => (0, eval)(s)", PAGE_WORLD + (EXT / "page.js").read_text(encoding="utf-8"))
    page.evaluate("() => { window.el = new Audio(wav(30)); el.muted = true; el.volume = .8; document.body.append(el); }")
    page.wait_for_function("states.some(s => s.duration === 30)")
    real = "Object.getOwnPropertyDescriptor(window.HTMLMediaElement.prototype, 'volume') && el.volume"
    page.evaluate("tell({do:'gain', value:.5})")
    assert page.evaluate(real) == .8
    page.evaluate("() => { el.volume = .6; tell('깨진 글'); tell({do:'없는 일'}); tell({do:'constructor', value:1}); }")
    page.wait_for_timeout(200)
    assert page.evaluate(real) == .6
    page.evaluate("tell({do:'seek', value:12})")
    page.wait_for_function("Math.abs(states.at(-1).position - 12) < .5")
    assert page.evaluate("states.at(-1).playing") is False


def test_a_video_that_is_loading_is_still_playing(browser):
    """이동하거나 받느라 잠깐 끊긴 사이에 누른 일시정지가 재생으로 바뀌면 안 된다. 생방송의 가짜 길이는 알리지 않는다."""
    page = browser.new_page(viewport={"width": 300, "height": 200})
    page.goto(BLANK)
    page.evaluate("s => (0, eval)(s)", PAGE_WORLD + (EXT / "page.js").read_text(encoding="utf-8"))
    page.mouse.click(100, 100)
    page.evaluate("() => { window.el = new Audio(wav(30)); el.muted = true; document.body.append(el); }")
    page.wait_for_function("states.some(s => s.duration === 30)")
    assert page.evaluate("states.at(-1).playing") is False
    page.evaluate("() => el.play()")
    page.wait_for_function("states.at(-1).playing && el.played.length")
    page.evaluate("() => { Object.defineProperty(el, 'readyState', { get: () => 1, configurable: true }); states.length = 0; el.dispatchEvent(new Event('playing')); }")
    page.wait_for_function("states.length")
    assert page.evaluate("states.at(-1).playing") is True
    page.evaluate("tell({do:'toggle'})")
    page.wait_for_function("el.paused")
    page.evaluate("() => { Object.defineProperty(el, 'duration', { get: () => 2 ** 30 }); states.length = 0; el.dispatchEvent(new Event('durationchange')); }")
    page.wait_for_function("states.length")
    assert page.evaluate("[states.at(-1).duration, states.at(-1).canSeek, states.at(-1).playing]") == [0, False, False]


def test_web_audio_made_with_new_is_turned_down_once(browser):
    page = browser.new_page(viewport={"width": 300, "height": 200})
    page.goto(BLANK)
    page.evaluate("s => (0, eval)(s)", PAGE_WORLD + (EXT / "page.js").read_text(encoding="utf-8"))
    out = page.evaluate("""() => { const real = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume'); const c = new AudioContext();
      const a = new Audio(), b = new Audio(); const n = new MediaElementAudioSourceNode(c, { mediaElement: a }); c.createMediaElementSource(b);
      tell({do:'gain', value:.5}); return [n instanceof MediaElementAudioSourceNode, n instanceof AudioNode, n.mediaElement === a, a.volume, b.volume]; }""")
    assert out == [True, True, True, 1, 1]


def test_pages_kept_for_going_back_connect_again(browser):
    page = browser.new_page(viewport={"width": 300, "height": 200})
    page.goto(BLANK)
    page.evaluate("""code => { const hub = () => { const f = []; return { addListener: x => f.push(x), fire: (...a) => f.forEach(x => x(...a)) }; };
      window.ports = []; const chrome = { runtime: { id:'x', connect(){ const p = { sent:[], open:true, onMessage:hub(), onDisconnect:hub(), disconnect(){ p.open = false; },
        postMessage(m){ if (!p.open) throw new Error('closed'); p.sent.push(m); } }; ports.push(p); return p; } } };
      new Function('globalThis', 'chrome', code)({}, chrome);
      dispatchEvent(new CustomEvent('glance-tray:state', { detail: JSON.stringify({ gain:1, playing:true, title:'노래' }) }));
      dispatchEvent(new PageTransitionEvent('pagehide', { persisted:true })); dispatchEvent(new PageTransitionEvent('pageshow', { persisted:true })); }""",
      (EXT / "bridge.js").read_text(encoding="utf-8"))
    assert page.evaluate("ports.map(p => [p.open, p.sent.map(m => m.title)])") == [[False, ["노래"]], [True, ["노래"]]]


def test_moving_to_another_site_forgets_the_sound(browser):
    """소리가 났던 사이트에서 소리 없는 다른 사이트로 옮기면 카드가 남지 않는다"""
    page = background(browser)
    page.evaluate("() => { window.a = page(1); a.onMessage.fire(playing()); }")
    page.wait_for_timeout(200)
    assert page.evaluate("last().length") == 1
    page.evaluate("() => { a.onDisconnect.fire(); window.b = page(1, { url:'https://quiet.example.net/', audible:false }); b.onMessage.fire(playing({title:'배경', silent:true})); }")
    page.wait_for_timeout(300)
    assert page.evaluate("last()") == []
    # 같은 사이트 안에서 옮긴 것은 그대로
    page.evaluate("() => { b.onDisconnect.fire(); window.c = page(1); c.onMessage.fire(playing()); }")
    page.wait_for_timeout(200)
    page.evaluate("() => { c.onDisconnect.fire(); window.d = page(1, { url:'https://music.example.com/next', audible:false }); d.onMessage.fire(playing({title:'다음', playing:false})); }")
    page.wait_for_timeout(300)
    assert page.evaluate("last().map(t => t.name)") == ["다음"]
    assert not page.errors, page.errors


def test_pause_never_starts_anything(browser):
    """잠들기 타이머는 토글이 아니라 멈추라고만 한다"""
    page = browser.new_page(viewport={"width": 300, "height": 200})
    page.goto(BLANK)
    page.evaluate("s => (0, eval)(s)", PAGE_WORLD + (EXT / "page.js").read_text(encoding="utf-8"))
    page.mouse.click(100, 100)                   # 브라우저는 사람이 누른 적 없는 페이지의 재생을 막는다
    page.evaluate("() => { window.el = new Audio(wav(30)); el.muted = true; document.body.append(el); }")
    page.wait_for_function("states.some(s => s.duration === 30)")
    page.evaluate("tell({do:'pause'})")
    page.wait_for_timeout(300)
    assert page.evaluate("el.paused"), "멈춰 있던 것을 켜지 않는다"
    page.evaluate("() => el.play()")
    page.wait_for_function("states.at(-1).playing")
    page.evaluate("() => { tell({do:'pause'}); tell({do:'pause'}); }")
    page.wait_for_function("!states.at(-1).playing")
    page.wait_for_timeout(300)
    assert page.evaluate("el.paused")
    # 사이트가 정한 방법이 있으면 그것을 쓰되, 이미 멈췄으면 부르지 않는다 (누를 때마다 뒤집는 사이트가 있다)
    page.evaluate("""() => { window.asked = 0; navigator.mediaSession.setActionHandler('pause', () => { asked++; el.paused ? el.play() : el.pause(); }); }""")
    page.evaluate("() => el.play()")
    page.wait_for_function("states.at(-1).playing")
    page.evaluate("() => { tell({do:'pause'}); tell({do:'pause'}); }")
    page.wait_for_timeout(300)
    assert page.evaluate("[asked, el.paused]") == [1, True]


def serve(page, html):
    """인터넷 대신 이 내용을 준다. 주소가 www.youtube.com이어야 도는 부분을 시험하려고 쓴다."""
    if hasattr(page, "route"):
        page.route("**/*", lambda r: r.fulfill(status=200, content_type="text/html; charset=utf-8", body=html))
        return
    old = page.event

    def event(method, p):
        if method == "Fetch.requestPaused":
            page.send("Fetch.fulfillRequest", {"requestId": p["requestId"], "responseCode": 200, "body": base64.b64encode(html.encode()).decode(),
                                               "responseHeaders": [{"name": "content-type", "value": "text/html; charset=utf-8"}]})
        old(method, p)
    page.event = event
    page.send("Fetch.enable")


def youtube(browser, path, html):
    page = browser.new_page(viewport={"width": 900, "height": 600})
    page.errors = []
    page.on("pageerror", lambda e: page.errors.append(str(e)))
    serve(page, "<!doctype html><body>" + html)
    page.add_init_script(PAGE_WORLD + (EXT / "page.js").read_text(encoding="utf-8"))
    page.goto("https://www.youtube.com" + path)
    page.mouse.click(5, 5)                       # 브라우저는 사람이 누른 적 없는 페이지의 재생을 막는다
    return page


# 진짜 유튜브에서 본 구조(2026-12). 이전·다음을 미디어 키로 등록하지 않고, 첫 쇼츠에서는 이전 버튼에 aria-hidden이 붙는다.
SHORTS = """
<div id="movie_player"><video id="long" muted></video></div>
<div id="shorts-player" style="width:300px;height:400px"><video muted loop></video></div>
<div id="navigation-button-up" aria-hidden=""><button>이전</button></div><div id="navigation-button-down"><button>다음</button></div>
<script>
  const list = ['a', 'b', 'c'], v = document.querySelector('#shorts-player video'), up = document.querySelector('#navigation-button-up'), down = document.querySelector('#navigation-button-down');
  let at = 0; window.lost = 0; window.clicks = []; window.asked = [];
  function show(i){ at = i; history.replaceState(null, '', '/shorts/' + list[i]); at ? up.removeAttribute('aria-hidden') : up.setAttribute('aria-hidden', ''); v.src = wav(20 + i); v.play().catch(() => {}); }
  const go = d => { clicks.push(d); if (lost > 0){ lost--; return; } if (list[at + d]) setTimeout(show, 50, at + d); };
  up.firstChild.onclick = () => go(-1); down.firstChild.onclick = () => go(1);
  window.begin = () => { long.src = wav(600); show(0); };
  navigator.mediaSession.setActionHandler('play', () => { asked.push('play'); v.play(); });
  navigator.mediaSession.setActionHandler('pause', () => { asked.push('pause'); if (!window.deaf) v.pause(); });
</script>"""
SHORT = "document.querySelector('#shorts-player video')"


def test_youtube_shorts_buttons(browser):
    page = youtube(browser, "/shorts/a", SHORTS)
    page.evaluate("begin()")
    page.wait_for_function("states.at(-1)?.playing && states.at(-1).duration === 20")
    assert page.evaluate("[states.at(-1).prev, states.at(-1).next]") == [False, True], "첫 쇼츠에는 이전이 없다"
    # 멈춘 뒤에도 더 긴 다른 플레이어가 아니라 보고 있는 쇼츠를 가리킨다
    page.evaluate("tell({do:'toggle'})")
    page.wait_for_function("states.at(-1).playing === false")
    page.wait_for_timeout(1200)
    assert page.evaluate(f"[{SHORT}.paused, long.paused, states.at(-1).duration, asked]") == [True, True, 20, ["pause"]]
    page.evaluate("tell({do:'toggle'})")
    page.wait_for_function("states.at(-1).playing")
    page.wait_for_timeout(1200)
    assert page.evaluate(f"[{SHORT}.paused, long.paused, asked]") == [False, True, ["pause", "play"]]
    page.evaluate("tell({do:'next'})")
    page.wait_for_function("location.pathname === '/shorts/b' && states.at(-1).duration === 21 && states.at(-1).prev")
    page.wait_for_timeout(1200)
    assert page.evaluate("[location.pathname, clicks]") == ["/shorts/b", [1]], "한 번 누르면 하나만 넘긴다"
    # 유튜브가 첫 클릭을 놓치는 일이 있다 (Firefox·Zen)
    page.evaluate("() => { lost = 1; tell({do:'prev'}); }")
    page.wait_for_function("location.pathname === '/shorts/a' && states.at(-1).prev === false")
    page.wait_for_timeout(1200)
    assert page.evaluate("[location.pathname, clicks]") == ["/shorts/a", [1, -1, -1]]
    # 유튜브는 버튼을 영상보다 늦게 그리기도 한다
    page.evaluate("() => down.remove()")
    page.wait_for_function("states.at(-1).next === false", timeout=2500)
    page.evaluate("() => document.body.append(down)")
    page.wait_for_function("states.at(-1).next", timeout=2500)
    assert not page.errors, page.errors


def test_youtube_shorts_pause_is_checked(browser):
    """새 쇼츠를 불러오는 사이에는 사이트의 정지가 헛돈다. 그래도 한 번 눌러 멈춰야 하고, 넘긴 뒤의 쇼츠까지 멈추면 안 된다."""
    page = youtube(browser, "/shorts/a", SHORTS)
    page.evaluate("begin()")
    page.wait_for_function("states.at(-1)?.playing")
    page.evaluate("() => { deaf = true; tell({do:'toggle'}); }")
    page.wait_for_function(SHORT + ".paused", timeout=2000)
    page.wait_for_timeout(1200)
    assert page.evaluate(f"[{SHORT}.paused, asked]") == [True, ["pause"]]
    # 아직 아무것도 받지 못한 쇼츠
    page.evaluate("() => { deaf = false; asked.length = 0; v.src = wav(30); v.play().catch(() => {}); tell({do:'toggle'}); }")
    page.wait_for_timeout(1500)
    assert page.evaluate(SHORT + ".paused")
    page.evaluate("() => { tell({do:'toggle'}); }")
    page.wait_for_function("states.at(-1).playing")
    page.evaluate("() => { tell({do:'toggle'}); show(2); }")
    page.wait_for_timeout(1500)
    assert page.evaluate("[location.pathname, states.at(-1).playing]") == ["/shorts/c", True]
    assert not page.errors, page.errors


WATCH = """
<div id="movie_player"><video muted></video><a class="ytp-prev-button" aria-disabled="true">이전</a><a class="ytp-next-button" aria-disabled="false" style="display:none">다음</a></div>
<script>
  const v = document.querySelector('video'); window.clicks = 0;
  const show = () => { v.src = wav(30); v.play().catch(() => {}); };
  document.querySelector('.ytp-next-button').onclick = () => { clicks++; history.pushState(null, '', '/watch?v=n' + clicks); show(); };
  window.begin = show; window.onpopstate = show;
</script>"""


def test_youtube_video_buttons(browser):
    """재생목록이 아닌 영상: 유튜브는 이전·다음을 미디어 키로 등록하지 않는다"""
    page = youtube(browser, "/watch?v=first", WATCH)
    page.evaluate("begin()")
    page.wait_for_function("states.at(-1)?.playing")
    assert page.evaluate("[states.at(-1).prev, states.at(-1).next]") == [False, True], "이 탭에서 처음 본 영상이면 돌아갈 곳이 없다"
    page.evaluate("tell({do:'prev'})")
    page.wait_for_timeout(300)
    assert page.evaluate("location.search") == "?v=first"
    page.evaluate("tell({do:'next'})")
    page.wait_for_function("location.search === '?v=n1' && states.at(-1).prev")
    page.evaluate("tell({do:'prev'})")
    page.wait_for_function("location.search === '?v=first' && !states.at(-1).prev")
    # 바로 앞에 본 것이 영상이 아니면 돌아가지 않는다
    page.evaluate("() => { history.pushState(null, '', '/results?search_query=x'); history.pushState(null, '', '/watch?v=other'); begin(); }")
    page.wait_for_timeout(400)
    assert page.evaluate("[states.at(-1).prev, states.at(-1).next]") == [False, True]
    # 재생목록처럼 사이트가 등록한 것이 있으면 그것만 쓴다
    page.evaluate("() => { window.asked = []; clicks = 0; for (const n of ['nexttrack', 'previoustrack']) navigator.mediaSession.setActionHandler(n, () => asked.push(n)); tell({do:'next'}); tell({do:'prev'}); }")
    page.wait_for_timeout(300)
    assert page.evaluate("[asked, clicks, location.search, states.at(-1).prev, states.at(-1).next]") == [["nexttrack", "previoustrack"], 0, "?v=other", True, True]
    assert not page.errors, page.errors


def test_other_sites_keep_their_buttons(browser):
    page = browser.new_page(viewport={"width": 300, "height": 200})
    serve(page, "<!doctype html><body>" + WATCH)
    page.add_init_script(PAGE_WORLD + (EXT / "page.js").read_text(encoding="utf-8"))
    page.goto("https://video.example.com/watch?v=first")
    page.mouse.click(5, 5)
    page.evaluate("begin()")
    page.wait_for_function("states.at(-1)?.playing")
    page.evaluate("tell({do:'next'})")
    page.wait_for_timeout(300)
    assert page.evaluate("[states.at(-1).prev, states.at(-1).next, clicks]") == [False, False, 0]


def test_updating_the_extension_keeps_the_volume(browser):
    """확장이 업데이트되면 열려 있던 탭에는 옛 bridge.js가 끊긴 채 남고 새것이 하나 더 들어온다.
    둘이 서로 다른 음량을 시키면 소리가 1초에 열 번씩 커졌다 작아졌다 한다 (진짜 Chrome에서 확인)."""
    read = lambda path: path.read_text(encoding="utf-8")
    bridge, script, before = read(EXT / "bridge.js"), read(EXT / "page.js"), EXT.parent / "tests/old"
    for old, old_script in ((read(before / "bridge-0.1.8.js"), read(before / "page-0.1.8.js")), (bridge, script)):
        page = browser.new_page(viewport={"width": 300, "height": 200})
        page.goto(BLANK)
        page.evaluate("s => (0, eval)(s)", PAGE_WORLD + old_script)
        page.evaluate("""() => { window.told = []; addEventListener('taskbar-status:do', e => { const m = JSON.parse(e.detail); if (m.do === 'gain') told.push(m.value); });
          window.inject = code => { const hub = () => { const fns = []; return { addListener: f => fns.push(f), fire: (...a) => fns.forEach(f => f(...a)) }; };
            const port = { sent: [], onMessage: hub(), onDisconnect: hub(), postMessage: m => port.sent.push(m) };
            const chrome = { runtime: { id: 'x', connect(){ if (!this.id) throw new Error('Extension context invalidated.'); return port; } } };
            new Function('globalThis', 'chrome', code)({}, chrome); return { port, chrome }; }; }""")
        page.evaluate("code => { window.before = inject(code); window.el = new Audio(wav(30)); el.muted = true; document.body.append(el); }", old)
        page.wait_for_function("before.port.sent.length")
        page.evaluate("() => before.port.onMessage.fire({do:'gain', value:.4})")
        page.wait_for_function("before.port.sent.at(-1).gain === .4")
        page.evaluate("() => { delete before.chrome.runtime.id; before.port.onDisconnect.fire(); told.length = 0; }")
        page.evaluate("code => { window.after = inject(code); }", bridge)
        page.evaluate("s => (0, eval)(s)", script)
        page.wait_for_function("after.port.sent.length")
        page.wait_for_timeout(300)
        assert page.evaluate("[after.port.sent.at(-1).gain, told]") == [.4, []], "새것은 줄여 둔 음량을 그대로 이어받는다"
        page.evaluate("() => { after.port.onMessage.fire({do:'gain', value:.7}); }")
        page.wait_for_timeout(1200)
        got = page.evaluate("[after.port.sent.at(-1).gain, told]")
        assert got == [.7, [.7]], f"옛것이 끼어들지 않는다: {got}"
        page.close()


def test_level_survives_an_extension_update(browser):
    """업데이트하면 탭마다 적어 둔 음량(storage.session)이 지워진다. 페이지가 알려 주는 지금 음량에서 이어 가야 갑자기 커지지 않는다."""
    page = background(browser)
    page.evaluate("() => { window.a = page(1); a.onMessage.fire(playing({gain:.4})); window.b = page(2); b.onMessage.fire(playing({gain:'x'})); }")
    page.wait_for_timeout(200)
    assert page.evaluate("[a.got, b.got].map(g => g.filter(m => m.do === 'gain').map(m => m.value))") == [[.4], [1]]
    assert page.evaluate("last().map(t => t.level)") == [40, 100]
    # 적어 둔 것이 있으면 그것이 먼저다. 새로 연 페이지는 늘 100%에서 시작한다.
    page.evaluate("() => { window.c = page(1); c.onMessage.fire(playing({gain:1})); }")
    page.wait_for_timeout(200)
    assert page.evaluate("[c.got.map(m => m.value), last().map(t => t.level)]") == [[.4], [40, 100]]
    assert not page.errors, page.errors


def test_paused_downloads_are_not_in_progress(browser):
    page = background(browser, "window.items = [];")
    page.evaluate("""() => { chrome.permissions.contains = async () => true;
      chrome.downloads = { onCreated: hub2(), onChanged: hub2(), search: async () => items };
      function hub2(){ const fns = []; return { addListener: f => fns.push(f), fire: () => fns.forEach(f => f()) }; } }""")
    page.evaluate("""() => { items = [{ totalBytes:100, bytesReceived:90, paused:true, incognito:false }, { totalBytes:100, bytesReceived:20, paused:false, incognito:false }];
      on.granted.fire({ permissions:['downloads'] }); }""")
    page.wait_for_timeout(200)
    sent = "toApp.filter(m => m.type === 'download').at(-1)?.active"
    assert page.evaluate(sent) == {"progress": .2}
    # 모두 멈추면 표시를 지우고, 계속하면 다시 나온다
    page.evaluate("() => { items[1].paused = true; chrome.downloads.onChanged.fire(); }")
    page.wait_for_timeout(200)
    assert page.evaluate(sent) is None
    page.evaluate("() => { items[0].paused = false; chrome.downloads.onChanged.fire(); }")
    page.wait_for_timeout(200)
    assert page.evaluate(sent) == {"progress": .9}
    assert not page.errors, page.errors


TESTS = [test_paused_downloads_are_not_in_progress, test_each_tab_gets_its_own_card_and_commands, test_nothing_is_sent_before_the_user_agrees,
         test_the_welcome_page_opens_only_when_needed, test_welcome_page, test_odd_values_from_a_page_are_cleaned, test_pictures_are_not_fetched_from_the_home_network,
         test_everything_is_sent_again_when_the_app_restarts, test_updating_the_extension_keeps_the_volume, test_level_survives_an_extension_update, test_page_volume_is_a_multiplier, test_pause_never_starts_anything,
         test_volume_comes_back_when_the_app_is_gone, test_big_pictures_are_made_smaller,
         test_a_video_that_is_loading_is_still_playing, test_web_audio_made_with_new_is_turned_down_once, test_pages_kept_for_going_back_connect_again, test_moving_to_another_site_forgets_the_sound,
         test_youtube_shorts_buttons, test_youtube_shorts_pause_is_checked, test_youtube_video_buttons, test_other_sites_keep_their_buttons]
if __name__ == "__main__":
    main(TESTS)
