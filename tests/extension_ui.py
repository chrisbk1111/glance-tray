"""브라우저 확장 프로그램 시험. 진짜 확장 API와 상태창 앱 대신 흉내를 넣고, 소리는 내지 않는다."""
from pathlib import Path
from _browser import main

EXT = Path(__file__).resolve().parents[1] / "extension"
BLANK = (EXT / "manifest.json").as_uri()      # 아무 페이지나 하나 열면 된다
FAKE = """
window.app = null; window.toApp = []; window.dials = 0; window.fetched = []; window.stored = {}; window.updated = []; window.removed = [];
window.tabsNow = {};
const hub = () => { const fns = []; return { addListener: f => fns.push(f), fire: (...a) => fns.forEach(f => f(...a)) }; };
window.on = { connect: hub(), updated: hub(), removed: hub() };
window.chrome = {
  runtime: { onConnect: on.connect, onInstalled: hub(), lastError: undefined, connectNative(){
    dials++; const p = { onMessage: hub(), onDisconnect: hub(), postMessage: m => toApp.push(structuredClone(m)), disconnect(){ window.app = null; } };
    window.app = p; return p; } },
  storage: { session: { get: async k => k in stored ? { [k]: stored[k] } : {}, set: async o => { Object.assign(stored, o); } } },
  tabs: { get: async id => { if (!tabsNow[id]) throw new Error('no tab'); return tabsNow[id]; }, update: (id, c) => updated.push([id, c]), remove: id => removed.push(id),
    query: async () => [], onUpdated: on.updated, onRemoved: on.removed },
  action: { onClicked: hub() }, permissions: { contains: async () => false, request: async () => false, onRemoved: hub() }, scripting: { executeScript: async () => {} },
};
window.fetch = async url => { fetched.push(url); return { blob: async () => new Blob([new Uint8Array([1,2,3])], { type:'image/png' }) }; };
/* 웹 페이지 하나가 연결한다 */
window.page = (id, tab, frame = 0) => { tabsNow[id] = { id, title:'탭 ' + id, url:'https://music.example.com/' + id, audible:true, mutedInfo:{muted:false}, favIconUrl:'', ...tab };
  const p = { name:'media', got:[], sender:{ tab: tabsNow[id], frameId: frame }, onMessage: hub(), onDisconnect: hub(), postMessage: m => p.got.push(m) };
  on.connect.fire(p); return p; };
window.playing = more => ({ gain:1, playing:true, silent:false, position:3, duration:200, rate:1, canSeek:true, prev:false, next:true, title:'노래', artist:'가수', art:'', frame:'', ...more });
window.last = () => toApp.filter(m => m.type === 'tabs').at(-1)?.tabs;
"""


def background(browser):
    page = browser.new_page(viewport={"width": 300, "height": 200})
    page.errors = []
    page.on("pageerror", lambda e: page.errors.append(str(e)))
    page.goto(BLANK)
    page.evaluate("s => (0, eval)(s)", FAKE + "\n;(() => {" + (EXT / "background.js").read_text(encoding="utf-8") + "})();")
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


PAGE_WORLD = """
window.states = []; addEventListener('taskbar-status:state', e => states.push(JSON.parse(e.detail)));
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


TESTS = [test_each_tab_gets_its_own_card_and_commands, test_odd_values_from_a_page_are_cleaned, test_pictures_are_not_fetched_from_the_home_network,
         test_everything_is_sent_again_when_the_app_restarts, test_page_volume_is_a_multiplier, test_pause_never_starts_anything]
if __name__ == "__main__":
    main(TESTS)
