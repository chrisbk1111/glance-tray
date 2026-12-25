/* 페이지와 같은 세계(MAIN world)에서 도는 부분.
   - 이 페이지의 소리만 줄인다. 사이트가 정한 음량에 곱하는 방식이라 사이트 플레이어의 음량 막대는 그대로다.
   - 재생 중인 미디어의 제목·위치를 읽고, 재생/일시정지·이전·다음·탐색을 대신 눌러 준다.
   확장 프로그램 API는 여기서 쓸 수 없어서 bridge.js와 이벤트로 주고받는다. */
(() => {
  'use strict';
  const MARK = Symbol.for('taskbar-status.page'), OUT = 'glance-tray:state', IN = 'taskbar-status:do';
  if (window[MARK]){ resume(); return; }
  Object.defineProperty(window, MARK, { value: true });

  /* 확장이 업데이트되어, 먼저 들어와 있던 page.js가 이 페이지에서 계속 돈다. 새 bridge.js에게 지금 상태를 바로 알리게 한다.
     0.1.8까지의 것은 옛 이름으로 알린다. 그대로 두면 함께 남은 옛 bridge.js가 듣고 옛 음량을 자꾸 다시 시키므로 이름을 바꿔 보낸다. */
  function resume(){
    const old = 'taskbar-status:state', renames = Symbol.for('taskbar-status.renames');
    if (!window[renames]){
      const { dispatchEvent } = window;
      Object.defineProperty(window, renames, { value: true });
      Object.defineProperty(window, 'dispatchEvent', { configurable: true, writable: true, value(ev){
        return dispatchEvent.call(this, ev?.type === old ? new CustomEvent(OUT, { detail: ev.detail }) : ev);
      } });
    }
    window.dispatchEvent(new CustomEvent(IN, { detail: '{}' }));
  }

  const MIN_SECONDS = 5;   // 알림음처럼 짧은 소리는 재생 목록에 올리지 않는다
  const EVENTS = ['play', 'playing', 'pause', 'ended', 'seeked', 'durationchange', 'volumechange', 'ratechange', 'emptied', 'loadedmetadata'];
  let gain = 1;

  /* ---------- 미디어 요소의 음량 ---------- */
  const media = new Set();          // WeakRef<HTMLMediaElement>
  const known = new WeakSet();
  const asked = new WeakMap();      // 사이트가 정한 음량
  const routed = new WeakSet();     // Web Audio로 넘긴 요소: 거기서 줄이므로 여기서는 줄이지 않는다
  const native = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume');
  const wanted = el => asked.has(el) ? asked.get(el) : native.get.call(el);

  function apply(el){ native.set.call(el, wanted(el) * (routed.has(el) ? 1 : gain)); }
  function meet(el){
    if (known.has(el)) return;
    asked.set(el, native.get.call(el));
    known.add(el); media.add(new WeakRef(el));
    if (gain !== 1) apply(el);
    // new Audio()처럼 화면에 없는 요소의 이벤트는 문서까지 올라오지 않으므로 직접 듣는다
    for (const name of EVENTS) el.addEventListener(name, report);
  }
  function each(){
    const out = [];
    for (const r of media){ const el = r.deref(); if (el) out.push(el); else media.delete(r); }
    return out;
  }
  Object.defineProperty(HTMLMediaElement.prototype, 'volume', {
    configurable: true, enumerable: native.enumerable,
    get(){ return wanted(this); },
    set(v){
      const n = Number(v);
      if (!(n >= 0 && n <= 1)){ native.set.call(this, v); return; }   // 잘못된 값은 원래대로 오류를 낸다
      meet(this);
      const before = native.get.call(this), old = wanted(this);
      asked.set(this, n);
      apply(this);
      // 음량을 0으로 줄여 둔 동안에도 사이트의 음량 막대는 움직여야 한다
      if (n !== old && native.get.call(this) === before) queueMicrotask(() => this.dispatchEvent(new Event('volumechange')));
    }
  });
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function(...a){ meet(this); return play.apply(this, a); };

  /* ---------- Web Audio (게임, 신시사이저 등) ---------- */
  const outputs = new Map();        // AudioContext → 마지막에 끼운 GainNode
  if (window.AudioNode && window.AudioContext){
    const { connect, disconnect } = AudioNode.prototype;
    const isOutput = (node, dest) => dest instanceof AudioDestinationNode && node.context instanceof AudioContext;
    function output(ctx){
      let g = outputs.get(ctx);
      if (!g){
        g = ctx.createGain(); g.gain.value = gain;
        connect.call(g, ctx.destination);
        outputs.set(ctx, g);
        ctx.addEventListener('statechange', () => { if (ctx.state === 'closed') outputs.delete(ctx); report(); });
      }
      return g;
    }
    AudioNode.prototype.connect = function(dest, ...rest){
      if (!isOutput(this, dest)) return connect.call(this, dest, ...rest);
      connect.call(this, output(this.context), ...rest.slice(0, 1));
      report();
      return dest;
    };
    AudioNode.prototype.disconnect = function(...a){
      if (a.length && isOutput(this, a[0]) && outputs.has(this.context)) a = [outputs.get(this.context), ...a.slice(1, 2)];
      return disconnect.apply(this, a);
    };
    const wrap = AudioContext.prototype.createMediaElementSource;
    AudioContext.prototype.createMediaElementSource = function(el){
      const node = wrap.call(this, el);
      meet(el); routed.add(el); apply(el);
      return node;
    };
    // new로 만들어도 같은 일을 한다. 빠뜨리면 요소와 Web Audio에서 두 번 줄어든다.
    if (window.MediaElementAudioSourceNode) window.MediaElementAudioSourceNode = new Proxy(MediaElementAudioSourceNode, {
      construct(target, args, self){
        const node = Reflect.construct(target, args, self), el = node.mediaElement;
        if (node.context instanceof AudioContext){ meet(el); routed.add(el); apply(el); }
        return node;
      }
    });
  }

  /* ---------- 사이트가 미디어 키용으로 등록한 동작과 곡 정보 ---------- */
  const actions = new Map();
  const session = navigator.mediaSession;
  if (session){
    const set = MediaSession.prototype.setActionHandler;
    MediaSession.prototype.setActionHandler = function(name, fn){
      set.call(this, name, fn);
      if (fn) actions.set(name, fn); else actions.delete(name);
      report();
    };
    const meta = Object.getOwnPropertyDescriptor(MediaSession.prototype, 'metadata');
    if (meta && meta.set) Object.defineProperty(MediaSession.prototype, 'metadata', {
      ...meta, set(v){ meta.set.call(this, v); report(); }
    });
  }

  /* ---------- 유튜브 ----------
     유튜브는 재생목록에서만 이전·다음을 미디어 키로 등록한다. 쇼츠와 보통 영상에서는 페이지의 버튼을 대신 눌러 준다. */
  const youtube = location.hostname === 'www.youtube.com' && window === window.top;
  const onShorts = () => youtube && location.pathname.startsWith('/shorts/');
  const shorts = () => onShorts() ? document.querySelector('#shorts-player video') : null;
  function pageButton(name){
    if (onShorts()){
      // 첫 쇼츠에서는 이전 버튼이 숨어 있다. 가려진 탭에서는 유튜브가 쇼츠를 넘기지 않는다.
      const box = !document.hidden && document.querySelector(name === 'nexttrack' ? '#navigation-button-down' : '#navigation-button-up');
      return box && !box.hasAttribute('aria-hidden') ? box.querySelector('button:not(:disabled)') : null;
    }
    return youtube && location.pathname === '/watch' && name === 'nexttrack' ? document.querySelector('#movie_player .ytp-next-button:not([aria-disabled=true])') : null;
  }
  /* 이 탭에서 바로 앞에 본 것이 다른 영상인지 */
  function cameFromVideo(){
    if (!youtube || location.pathname !== '/watch' || !window.navigation?.currentEntry) return false;
    const before = navigation.entries()[navigation.currentEntry.index - 1];
    if (!before?.url) return false;
    const url = new URL(before.url), id = url.searchParams.get('v');
    return url.pathname === '/watch' && !!id && id !== new URLSearchParams(location.search).get('v');
  }
  const canSkip = name => actions.has(name) || !!pageButton(name) || (name === 'previoustrack' && cameFromVideo());
  let turning = 0;
  function skip(name){
    run(name, {}, () => {
      const button = pageButton(name), from = location.pathname;
      if (!button){ if (name === 'previoustrack' && cameFromVideo()) history.back(); return; }
      button.click();
      // 페이지를 연 뒤 첫 클릭을 유튜브가 놓치는 일이 있다. 그대로면 한 번만 더 누른다.
      clearTimeout(turning);
      if (onShorts()) turning = setTimeout(() => { if (location.pathname === from) pageButton(name)?.click(); }, 900);
    });
  }
  /* 쇼츠를 넘기는 사이에는 사이트의 재생·정지가 헛돌 수 있다. 잠깐 지켜보다가 그대로면 영상을 직접 멈추거나 켠다. */
  let settling = 0;
  function settle(paused){
    clearInterval(settling);
    const el = shorts(), from = location.pathname;
    if (!el) return;
    let left = 4;
    settling = setInterval(() => {
      if (location.pathname !== from || !left--) return clearInterval(settling);
      if (el.paused !== paused) paused ? el.pause() : el.play().catch(() => {});
    }, 250);
  }

  /* ---------- 지금 상태 알리기 ---------- */
  // 보고 있는 쇼츠는 아직 받는 중이어도 재생 중으로 본다. 그 사이에 누른 정지를 놓치지 않는다.
  // 이미 재생하던 것이 이동하거나 받느라 잠깐 끊겨도 재생 중이다.
  const live = el => !el.paused && !el.ended && (el.readyState > 1 || el.seeking || el.played.length > 0 || el === shorts());
  const silent = el => el.muted || wanted(el) === 0;
  // 생방송의 길이로 아주 큰 수를 적는 사이트가 있다
  const length = el => el.duration < 1e7 ? el.duration : 0;
  function main(){
    const short = shorts();
    if (short && (short.currentSrc || short.srcObject)){ meet(short); return short; }
    // 소리 나는 것 → 재생 중인 것 → 긴 것 순서. 소리 없는 배경 영상과 짧은 효과음은 뺀다.
    const rank = el => (live(el) ? 4 : 0) + (silent(el) ? 0 : 2);
    return each()
      .filter(el => (el.currentSrc || el.srcObject) && el.readyState > 0 && (!length(el) || length(el) >= MIN_SECONDS || el.loop))
      .sort((a, b) => rank(b) - rank(a) || length(b) - length(a))[0];
  }
  function state(){
    const el = main();
    const running = [...outputs.keys()].some(c => c.state === 'running');
    if (!el) return running ? { gain, tone: true } : { gain, none: true };
    const m = session && session.metadata;
    const art = m && m.artwork && [...m.artwork].sort((a, b) => parseInt(b.sizes) - parseInt(a.sizes) || 0)[0];
    return {
      gain, playing: live(el), silent: silent(el),
      position: el.currentTime, duration: length(el), rate: el.playbackRate,
      canSeek: length(el) > 0 && el.seekable.length > 0,
      prev: canSkip('previoustrack'), next: canSkip('nexttrack'),
      title: (m && m.title) || '', artist: (m && m.artist) || '', art: (art && art.src) || '', frame: document.title
    };
  }
  let timer = 0;
  function report(){
    if (timer) return;
    timer = setTimeout(() => {
      timer = 0;
      window.dispatchEvent(new CustomEvent(OUT, { detail: JSON.stringify(state()) }));
    }, 80);
  }
  // 화면에 있는 요소는 자동 재생이어도 여기서 처음 알게 된다
  for (const name of EVENTS) document.addEventListener(name, ev => {
    if (ev.target instanceof HTMLMediaElement){ meet(ev.target); report(); }
  }, true);
  setInterval(() => { if (each().some(live)) report(); }, 5000);
  // 유튜브의 버튼은 영상보다 늦게 생기거나, 탭을 가리면 못 쓰게 된다
  let could = '';
  if (youtube) setInterval(() => {
    const can = [canSkip('previoustrack'), canSkip('nexttrack')].join();
    if (media.size && can !== could){ could = can; report(); }
  }, 1000);

  /* ---------- 시키는 일 ---------- */
  function run(name, details, fallback){
    const fn = actions.get(name);
    if (fn) fn({ action: name, ...details }); else fallback && fallback();
  }
  const doing = {
    gain(v){
      gain = Math.max(0, Math.min(1, v));
      each().forEach(apply);
      for (const [ctx, g] of outputs) g.gain.setTargetAtTime(gain, ctx.currentTime, .015);
    },
    toggle(){
      const el = main(); if (!el) return;
      if (live(el)) doing.pause();
      else { run('play', {}, () => el.play().catch(() => {})); settle(false); }
    },
    pause(){                             // 이미 멈췄으면 아무것도 하지 않는다
      const el = main();
      if (el && live(el)){ run('pause', {}, () => each().filter(live).forEach(e => e.pause())); settle(true); }
    },
    next(){ skip('nexttrack'); },
    prev(){ skip('previoustrack'); },
    seek(v){ const el = main(); if (el) run('seekto', { seekTime: v }, () => { el.currentTime = v; }); }
  };
  window.addEventListener(IN, ev => {
    let msg; try { msg = JSON.parse(ev.detail); } catch { return; }
    if (Object.hasOwn(doing, msg.do)){ try { doing[msg.do](msg.value); } catch {} }
    report();
  });

  // 확장 프로그램을 막 설치해서 이미 열려 있던 페이지에 들어온 경우
  document.querySelectorAll('video,audio').forEach(meet);
  if (media.size) report();
})();
