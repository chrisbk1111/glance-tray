/* 페이지와 같은 세계(MAIN world)에서 도는 부분.
   - 이 페이지의 소리만 줄인다. 사이트가 정한 음량에 곱하는 방식이라 사이트 플레이어의 음량 막대는 그대로다.
   - 재생 중인 미디어의 제목·위치를 읽고, 재생/일시정지·이전·다음·탐색을 대신 눌러 준다.
   확장 프로그램 API는 여기서 쓸 수 없어서 bridge.js와 이벤트로 주고받는다. */
(() => {
  'use strict';
  const MARK = Symbol.for('taskbar-status.page');
  if (window[MARK]) return;
  Object.defineProperty(window, MARK, { value: true });

  const OUT = 'taskbar-status:state', IN = 'taskbar-status:do';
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

  /* ---------- 지금 상태 알리기 ---------- */
  const live = el => !el.paused && !el.ended && el.readyState > 1;
  const silent = el => el.muted || wanted(el) === 0;
  const length = el => Number.isFinite(el.duration) ? el.duration : 0;
  function main(){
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
      prev: actions.has('previoustrack'), next: actions.has('nexttrack'),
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
      else run('play', {}, () => el.play().catch(() => {}));
    },
    pause(){                             // 이미 멈췄으면 아무것도 하지 않는다
      const el = main();
      if (el && live(el)) run('pause', {}, () => each().filter(live).forEach(e => e.pause()));
    },
    next(){ run('nexttrack', {}); },
    prev(){ run('previoustrack', {}); },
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
