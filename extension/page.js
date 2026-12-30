/* 페이지와 같은 세계(MAIN world)에서 도는 부분.
   - 이 페이지의 소리만 줄인다. 사이트가 정한 음량에 곱하는 방식이라 사이트 플레이어의 음량 막대는 그대로다.
   - 재생 중인 미디어의 제목·위치를 읽고, 재생/일시정지·이전·다음·탐색을 대신 눌러 준다.
   확장 프로그램 API는 여기서 쓸 수 없어서 bridge.js와 이벤트로 주고받는다. */
(() => {
  'use strict';
  const MARK = Symbol.for('taskbar-status.page'), OUT = 'glance-tray:state', IN = 'taskbar-status:do', HEARD = 'glance-tray:heard';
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
  /* 화면에 붙어 있다가 떼어 낸 채 멈춘 영상은 사이트가 버린 것이다. new Audio()처럼 붙인 적 없는 것은 쓰고 있는 것이다. */
  const placed = new WeakSet();
  const dropped = el => { if (el.isConnected) placed.add(el); return !el.isConnected && el.paused && placed.has(el); };

  function apply(el){ native.set.call(el, wanted(el) * (routed.has(el) ? 1 : gain)); }
  function meet(el){
    dropped(el);
    if (known.has(el)) return;
    asked.set(el, native.get.call(el));
    known.add(el); media.add(new WeakRef(el));
    if (gain !== 1) apply(el);
    // new Audio()처럼 화면에 없는 요소의 이벤트는 문서까지 올라오지 않으므로 직접 듣는다
    for (const name of EVENTS) el.addEventListener(name, report);
    el.addEventListener('durationchange', () => grew(el)); grew(el);
  }
  /* 생방송인데 지금까지 방송한 만큼을 길이로 적는 플레이어가 있다. 길이가 시간이 흐르는 만큼 계속 늘어나면 생방송이다.
     받으면서 길이를 고쳐 적는 파일은 처음에만 빠르게 늘어난다. */
  const growth = new WeakMap();     // 요소 → { src, first, last, since, times, live }
  function grew(el){
    const d = el.duration, now = performance.now(), g = growth.get(el);
    if (!g || g.src !== el.currentSrc || !(d >= g.last)){ growth.set(el, { src: el.currentSrc, first: d, last: d, since: now, times: 0, live: false }); return; }
    if (d === g.last) return;
    g.times++; g.last = d;
    const passed = (now - g.since) / 1000, speed = (d - g.first) / passed;
    g.live ||= g.times > 2 && passed > 10 && speed > .5 && speed < 1.5;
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
      ...meta, set(v){ meta.set.call(this, v); titled(v); report(); }
    });
  }

  /* ---------- 유튜브 ----------
     유튜브는 재생목록에서만 이전·다음을 미디어 키로 등록한다. 쇼츠와 보통 영상에서는 페이지의 버튼을 대신 눌러 준다. */
  const youtube = location.hostname === 'www.youtube.com' && window === window.top;
  /* 목록에서 썸네일에 마우스를 올리면 나오는 미리보기. 듣는 영상이 아니므로 알리지 않는다.
     그런데 유튜브는 미리보기를 틀면서 곡 정보와 미디어 키 동작까지 미리보기의 것으로 바꾸고, 끝나도 되돌리지 않는다.
     멈춰 둔 미니플레이어의 제목이 바뀌거나 정지가 헛돌지 않게, 보던 영상의 것을 따로 기억한다. */
  const isPreview = el => youtube && !!el.closest('#inline-preview-player');
  const previews = () => youtube ? each().filter(isPreview) : [];
  let lent = false, own, fresh;     // lent: 미리보기가 가져갔는지, own: 보던 영상의 곡 정보, fresh: 아직 누구 것인지 모르는 곡 정보
  function titled(v){
    if (!youtube) return;
    if (each().some(el => !el.paused && !isPreview(el))){ lent = false; own = v; fresh = undefined; }
    else if (!lent || location.pathname === '/watch' || onShorts()) fresh = v;
  }
  function lend(el){ if (isPreview(el)){ lent = true; fresh = undefined; } }
  const track = () => fresh !== undefined ? fresh : own !== undefined ? own : session && session.metadata;
  /* 소리를 켜 둔 미리보기. Windows의 미디어 목록에도 올라오므로, 앱이 그것을 알아보고 빼도록 알려 준다. */
  function heard(){
    const el = previews().filter(el => el.currentSrc && el.readyState > 0 && !silent(el)).sort((a, b) => live(b) - live(a))[0];
    return el && { playing: live(el), title: (lent && session?.metadata?.title) || '', duration: length(el) };
  }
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
  const canSkip = name => (!lent && actions.has(name)) || !!pageButton(name) || (name === 'previoustrack' && cameFromVideo());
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
  // 생방송의 길이로 아주 큰 수나 지금까지 방송한 시간을 적는 사이트가 있다. 유튜브는 한 시간 뒤를 적어 둔다.
  const endless = el => !(el.duration < 1e7) || !!growth.get(el)?.live || (youtube && !!el.closest('#movie_player')?.querySelector('.ytp-live'));
  const length = el => endless(el) ? 0 : el.duration;
  function main(){
    const short = shorts();
    if (short && (short.currentSrc || short.srcObject)){ meet(short); return short; }
    // 소리 나는 것 → 재생 중인 것 → 긴 것 순서. 소리 없는 배경 영상과 짧은 효과음은 뺀다.
    const rank = el => (live(el) ? 4 : 0) + (silent(el) ? 0 : 2);
    return each()
      .filter(el => (el.currentSrc || el.srcObject) && el.readyState > 0 && !dropped(el) && !isPreview(el) && (!length(el) || length(el) >= MIN_SECONDS || el.loop))
      .sort((a, b) => rank(b) - rank(a) || length(b) - length(a))[0];
  }
  let shown;                        // 마지막으로 알린 요소
  function state(){
    const el = main();
    shown = el && new WeakRef(el);
    const running = [...outputs.keys()].some(c => c.state === 'running');
    const preview = heard();
    if (!el) return running ? { gain, tone: true, preview } : { gain, none: true, preview };
    const m = track();
    const art = m && m.artwork && [...m.artwork].sort((a, b) => parseInt(b.sizes) - parseInt(a.sizes) || 0)[0];
    return {
      gain, preview, hum: running, playing: live(el), silent: silent(el),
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
  const roots = new WeakSet();
  function watch(root){
    if (roots.has(root)) return;
    roots.add(root);
    for (const name of EVENTS) root.addEventListener(name, ev => {
      if (ev.target instanceof HTMLMediaElement){ meet(ev.target); if (ev.type === 'play' || ev.type === 'playing') lend(ev.target); report(); }
    }, true);
    root.querySelectorAll('video,audio').forEach(meet);
  }
  watch(document);
  // 컴포넌트(shadow DOM) 안에서 난 미디어 이벤트는 문서까지 올라오지 않는다. 누른 자리가 그 안이면 거기서도 듣는다.
  for (const name of ['pointerdown', 'keydown']) window.addEventListener(name, ev => {
    for (const node of ev.composedPath()) if (node instanceof ShadowRoot) watch(node);
  }, { capture: true, passive: true });
  /* 음량을 줄인 채로 확장을 끄거나 지우면 되돌릴 것이 이 스크립트뿐이다. 소식을 듣는 쪽(bridge.js)이 한동안 대답하지 않으면 원래 크기로 돌린다.
     확장이 업데이트될 때는 새 bridge.js가 곧 이어받는다. */
  let unheard = 0;
  window.addEventListener(HEARD, () => { unheard = 0; });
  setInterval(() => {
    if (gain !== 1 && ++unheard > 3) doing.gain(1);
    if (gain !== 1 || each().some(live) || (shown && (!shown.deref() || shown.deref() !== main()))) report();
  }, 5000);
  // 유튜브의 버튼은 영상보다 늦게 생기거나, 탭을 가리면 못 쓰게 된다
  let could = '';
  if (youtube) setInterval(() => {
    const can = [canSkip('previoustrack'), canSkip('nexttrack')].join();
    if (media.size && can !== could){ could = can; report(); }
  }, 1000);

  /* ---------- 시키는 일 ---------- */
  function run(name, details, fallback){
    const fn = !lent && actions.get(name);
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
      if (el && live(el)){ run('pause', {}, () => each().filter(e => live(e) && !isPreview(e)).forEach(e => e.pause())); settle(true); }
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
  if (media.size) report();
})();
