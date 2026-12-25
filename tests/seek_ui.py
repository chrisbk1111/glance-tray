"""재생바 이동 화면 시험. 실제 앱 대신 위치를 늦게 알려 주는 가짜 재생기를 페이지 안에서 돌린다.

가짜 재생기의 동작은 Windows 미디어 세션으로 잰 것과 같다: 이동 요청은 바로 먹지만, 앱이 새 위치를
알릴 때까지는 옛 위치(마지막에 알린 위치 + 흐른 시간)가 계속 읽힌다. Screenbox는 5초에 한 번만 알린다."""
from list_ui import SPOTIFY, Windows
from _browser import main

PLAYERS = r"""
window.players = {}; window.seen = {};
const LEN = 300;
const Player = window.Player = class {
  /* every: 이만큼 지나야 위치를 다시 알린다(초). soon: 이동하면 이만큼 뒤에 알린다(초).
     ignore: 이동을 무시한다. fail: 요청 자체가 실패한다. rate: 배속. mute: 배속을 알리지 않는다. */
  constructor(id, o = {}){
    Object.assign(this, { id, song:id, playing:true, rate:1, every:0, base:40, at:Date.now(), asked:[] }, o);
    this.tell(-(o.age || 0)); players[id] = this;
  }
  get real(){ return Math.min(LEN, this.base + (this.playing ? (Date.now() - this.at)/1000*this.rate : 0)); }
  tell(ago = 0){ this.told = this.real + ago; this.toldAt = Date.now() + ago*1000; }
  tick(moved){ if (this.every && (this.playing || moved) && Date.now() - this.toldAt >= this.every*1000) this.tell(); }
  speed(rate){ this.base = this.real; this.at = Date.now(); this.rate = rate; this.tell(); }
  play(on){ this.base = this.real; this.at = Date.now(); this.playing = on; }
  seek(v){
    this.asked.push(v);
    if (this.fail){ setTimeout(() => fire('seek-failed', [this.id, v])); return; }
    if (!this.ignore){ this.base = v; this.at = Date.now(); }
    this.tick(true);
    if (this.soon) setTimeout(() => this.tell(), this.soon*1000);
  }
  next(song){ this.song = song; this.base = 0; this.at = Date.now(); this.tell(); }
  state(){
    const position = this.told + (this.playing ? (Date.now() - this.toldAt)/1000*this.rate : 0);
    return { id:this.id, key:this.id+'|'+this.song, app:this.id, name:this.id, browser:false, youtube:false, site:null, volume:null,
      title:this.song, artist:'', playing:this.playing, position, duration:LEN, rate:this.mute ? undefined : this.rate, updated:this.toldAt, canSeek:!this.locked, tab:false, buttons:null };
  }
};
window.poll = () => fire('media', Object.values(players).map(p => p.state()));
setInterval(() => Object.values(players).forEach(p => p.tick()), 20);
/* 앱처럼 0.5초마다, 그리고 명령을 받으면 120ms 뒤에 읽어 보낸다 */
const invoke = __TAURI__.core.invoke, emit = __TAURI__.event.emit;
__TAURI__.core.invoke = async (cmd, a) => {
  if (cmd === 'media_cmd'){ if (a.action === 'seek') players[a.id].seek(a.value); setTimeout(poll, 120); }
  return invoke(cmd, a);
};
/* 패널로 나가는 위치를 전부 적어 둔다 */
__TAURI__.event.emit = (e, p) => {
  if (e === 'ui-sync' && !window.pressing) for (const t of p.tasks) if (t.m) (seen[t.m.id] ??= []).push({ at:Date.now(), t:t.t, real:players[t.m.id].real, task:t.id });
  return emit(e, p);
};
window.press = (id, to, steps = ['start', 'end']) => {
  const task = seen[id].at(-1).task;
  // 다른 재생기를 먼저 조작하며 쌓인 이동 전 표본은 이 재생기의 이동 결과에 포함하지 않는다.
  if (!players[id].asked.length) seen[id].length = 0;
  window.pressing = true;                 // 누르고 떼는 사이는 비교하지 않는다
  for (const step of steps) fire('ui-action', { id:task, a:'seek', step, frac:to/LEN });
  window.pressing = false; fire('ui-hello');
};
window.from = (id, at) => seen[id].filter(s => s.at >= at);
"""


def off(page, id, since):
    """since 뒤로 막대가 앱의 실제 위치에서 가장 멀어진 거리(초)"""
    return page.evaluate("([id,at]) => Math.max(...from(id,at).map(s => Math.abs(s.t - s.real)))", [id, since])


def test_seek(browser):
    """이동 직후 옛 위치가 몇 번 와도 막대는 그대로 이어진다. 재생기 여러 개를 한꺼번에 본다."""
    w = Windows(browser, PLAYERS)
    page = w.pill
    page.evaluate("""() => {
      new Player('quick', { soon:.3, age:3 });                       // 이동하면 곧 알린다
      new Player('screenbox', { every:5, age:.5 });                  // 5초에 한 번만 알린다
      new Player('never', { age:2 });                                // 이동해도 알리지 않는다
      new Player('short', { every:5, age:.5 });                      // 2초만 앞으로
      new Player('refuse', { every:2, age:1.9, ignore:true });       // 이동을 무시한다
      new Player('fail', { age:1, fail:true });                      // 요청이 실패한다
      new Player('paused', { playing:false, every:5, age:1 });       // 멈춘 채 이동: 끝내 알리지 않는다
      new Player('song', { age:1 });                                 // 이동 직후 다음 곡
      new Player('twice', { soon:.4, age:2 });                       // 연달아 두 번 이동
      new Player('late', { every:5, age:4.95 });                     // 누른 직후에 정기 알림이 온다
      new Player('stop', { every:5, age:.2 });                       // 이동 없이 멈춘다
      poll(); setInterval(poll, 500);
    }""")
    w.input("click")
    page.wait_for_function("Object.keys(seen).length === 11 && seen.stop.length > 3")
    start = page.evaluate("""() => {
      const at = Date.now();
      for (const id of ['quick','screenbox','never','refuse','fail','paused','song']) press(id, 200);
      press('short', players.short.real + 2);
      press('late', 200);
      press('twice', 250); setTimeout(() => press('twice', 90), 200);
      setTimeout(() => players.song.next('다음 곡'), 250);
      setTimeout(() => players.stop.play(false), 2500);
      return at;
    }""")
    page.wait_for_timeout(8500)
    for id in ("quick", "screenbox", "never", "short", "paused", "twice", "late"):
        assert off(page, id, start + 1) < 1, (id, off(page, id, start + 1))
    assert page.evaluate("Object.values(players).filter(p => p.id !== 'stop').every(p => p.asked.length === (p.id === 'twice' ? 2 : 1))")
    assert page.evaluate("players.screenbox.asked[0] === 200 && players.twice.asked[1] === 90")
    # 끝내 이동이 안 되면 실제 위치로 돌아간다
    assert off(page, "fail", start + 700) < 1
    assert 200 <= page.evaluate("at => from('refuse',at)[0].t", start + 100) < 201
    assert off(page, "refuse", start + 5000) < 1, off(page, "refuse", start + 5000)
    # 곡이 바뀌면 앞 곡의 이동은 잊는다
    assert off(page, "song", start + 900) < 1
    # 멈추는 순간에도 앱이 예전에 알린 위치로 돌아가지 않는다
    assert off(page, "stop", start) < 1
    assert not w.errors, w.errors


def test_playback_rate(browser):
    """배속으로 재생하면 다음 소식(2초마다)까지 화면도 그 빠르기로 이어 간다."""
    w = Windows(browser, PLAYERS)
    page = w.pill
    page.evaluate("""() => {
      new Player('normal'); new Player('double', { rate:2 }); new Player('slow', { rate:.5 });
      new Player('unknown', { mute:true });                          // 배속을 모르면 1배속
      new Player('change', { soon:.1 }); new Player('stop', { rate:2 }); new Player('seek', { rate:2, soon:.1 });
      poll(); setInterval(poll, 2000);
    }""")
    w.input("click")
    page.wait_for_function("Object.keys(seen).length === 7 && seen.double.length > 2")
    start = page.evaluate("Date.now()")
    page.evaluate("""() => {
      setTimeout(() => { players.change.speed(1.75); poll(); }, 1000);            // 배속이 바뀌면 앱이 바로 알린다
      setTimeout(() => { players.stop.play(false); poll(); }, 1300);
      setTimeout(() => press('seek', 150), 1500);
    }""")
    page.wait_for_timeout(5200)
    far = {id: round(off(page, id, start), 2) for id in ("normal", "double", "slow", "unknown", "change", "stop", "seek")}
    assert max(far.values()) < .5, far
    assert not w.errors, w.errors


def test_drag_ends_while_seeking_is_off(browser):
    """막대를 끄는 사이 광고처럼 이동할 수 없는 구간이 되어도, 놓은 뒤에는 막대가 다시 흐른다"""
    w = Windows(browser, PLAYERS)
    page = w.pill
    page.evaluate("() => { new Player('ad'); poll(); setInterval(poll, 500); }")
    w.input("click")
    page.wait_for_function("seen.ad?.length > 2")
    page.evaluate("() => { press('ad', 200, ['start', 'move']); players.ad.locked = true; poll(); }")
    page.evaluate("() => press('ad', 220, ['end'])")
    start = page.evaluate("Date.now()")
    page.evaluate("() => { players.ad.locked = false; }")
    page.wait_for_timeout(2500)
    page.evaluate("() => fire('ui-hello')")                         # 지금 위치를 보내게 한다
    page.wait_for_timeout(100)
    assert page.evaluate("players.ad.asked") == []
    assert off(page, "ad", start + 1200) < 1, off(page, "ad", start + 1200)
    assert not w.errors, w.errors


def test_long_video(browser):
    w = Windows(browser)
    def send(position, duration):
        w.media(SPOTIFY | {"playing": False, "updated": position, "position": position, "duration": duration})

    send(3599, 7199)
    w.input("click")
    w.settle()
    w.panel.wait_for_timeout(500)
    times = w.panel.locator(".s-times span")
    assert times.all_text_contents() == ["59:59", "-1:00:00"]
    send(3600, 7199)
    w.settle()
    assert times.all_text_contents() == ["1:00:00", "-59:59"]
    send(5584, 11168)
    w.settle()
    assert times.all_text_contents() == ["1:33:04", "-1:33:04"]
    send(90061, 90066)
    w.settle()
    assert times.all_text_contents() == ["25:01:01", "-0:05"]
    # 두 시간 넘는 영상의 재생바를 끌고 있을 때도 같은 형식이어야 한다.
    send(0, 11168)
    w.settle()
    bar = w.panel.locator(".s-track").bounding_box()
    y = bar["y"] + bar["height"] / 2
    w.panel.mouse.move(bar["x"] + 10, y)
    w.panel.mouse.down()
    w.panel.mouse.move(bar["x"] + bar["width"] / 2, y)
    w.settle()
    assert times.all_text_contents() == ["1:33:04", "-1:33:04"]
    w.panel.mouse.up()
    w.settle()
    assert w.calls("media_cmd")[-1]["value"] == 5584
    assert not w.errors, w.errors


def test_drag(browser):
    """끄는 동안에는 막대만 움직이고, 뗀 자리로 한 번만 이동한다."""
    w = Windows(browser)
    w.media(SPOTIFY)
    w.pill.wait_for_timeout(100)
    w.input("click")
    w.settle()
    w.panel.wait_for_timeout(500)
    bar = w.panel.locator(".s-track").bounding_box()
    y, x = bar["y"] + bar["height"] / 2, lambda f: bar["x"] + bar["width"] * f
    shown = lambda: (lambda m, s: int(m) * 60 + int(s))(*w.panel.locator(".cur").inner_text().split(":"))
    seeks = lambda: [c["value"] for c in w.calls("media_cmd") if c["action"] == "seek"]
    w.panel.mouse.move(x(.2), y)
    w.panel.mouse.down()
    for f in (.4, .9, .5):
        w.panel.mouse.move(x(f), y)
        w.settle()
        w.media(SPOTIFY)            # 끄는 도중 앱의 위치(0:10)가 와도
        w.settle(200)
        assert abs(shown() - 200 * f) <= 2, (f, shown())
        assert not seeks()
    w.panel.mouse.move(x(.6), y)
    w.panel.mouse.up()
    w.settle()
    w.settle()
    assert len(seeks()) == 1 and abs(seeks()[0] - 120) < 1, seeks()
    # 떼고 나서 움직이는 것은 상관없다
    w.panel.mouse.move(x(.1), y)
    w.settle()
    assert len(seeks()) == 1 and 120 <= shown() + 1 <= 125, shown()
    # 끄는 사이에 곡이 바뀌면 새 곡은 건드리지 않는다
    w.panel.mouse.move(x(.3), y)
    w.panel.mouse.down()
    w.settle()
    w.media(SPOTIFY | {"title": "노을", "key": "노을"})
    w.settle()
    w.panel.mouse.move(x(.8), y)
    w.panel.mouse.up()
    w.settle()
    w.settle()
    assert len(seeks()) == 1 and 10 <= shown() <= 15, shown()
    assert not w.errors, w.errors


if __name__ == "__main__":
    main([test_seek, test_playback_rate, test_long_video, test_drag, test_drag_ends_while_seeking_is_off])
