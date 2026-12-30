/* page.js(페이지 쪽)와 background.js(확장 프로그램 쪽) 사이를 잇는다.
   미디어가 있는 페이지에서만 연결을 연다. 페이지가 닫히면 연결도 끊겨서 목록에서 빠진다. */
(() => {
  'use strict';
  if (globalThis.taskbarStatusBridge) return;
  globalThis.taskbarStatusBridge = true;
  const api = globalThis.browser ?? chrome;
  const OUT = 'glance-tray:state', IN = 'taskbar-status:do', HEARD = 'glance-tray:heard';
  let port = null, last = null, gain = null;       // gain: background.js가 정해 준 음량. 아직 모르면 null
  let picture = {}, given = null;                  // picture: { url, data }, given: 그 그림을 이미 준 연결

  const tell = msg => window.dispatchEvent(new CustomEvent(IN, { detail: JSON.stringify(msg) }));
  function open(){
    if (port) return;
    try { port = api.runtime.connect({ name: 'media' }); }
    catch { return; }   // 확장 프로그램이 새로 고쳐져 이 스크립트는 쓸모없어졌다
    port.onMessage.addListener(msg => {
      if (msg.do === 'gain') gain = msg.value;
      tell(msg);
    });
    port.onDisconnect.addListener(() => {
      void api.runtime.lastError;
      port = null;
      // 확장 프로그램이 쉬었다 깨어난 경우. 아직 미디어가 있으면 다시 잇는다.
      setTimeout(() => { if (last && (!last.none || last.preview)) send(last); }, 1000);
    });
  }
  function send(state){
    last = state;
    if (state.none && !state.preview && !port) return;
    open();
    if (port) port.postMessage(state);
    if (typeof state.art === 'string' && state.art.startsWith('blob:')) give(state.art);
  }
  /* 페이지가 직접 만든 그림(blob:)은 이 페이지에서만 읽을 수 있다. 읽어서 한 번만 넘긴다. */
  async function give(url){
    if (picture.url !== url){
      const mine = picture = { url, data: '' };
      given = null;
      try {
        const blob = await (await fetch(url)).blob();
        if (blob.size > 8e6) return;
        mine.data = await new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(r.result); r.onerror = no; r.readAsDataURL(blob); });
      } catch { return; }
      if (picture !== mine) return;
    }
    if (picture.data && port && given !== port){ given = port; port.postMessage({ picture }); }
  }
  function hear(ev){
    // 확장이 업데이트되면 이 스크립트는 끊긴 채 페이지에 남고, 새것이 하나 더 들어온다. 둘이 다른 음량을 시키지 않게 물러난다.
    if (!api.runtime?.id){ window.removeEventListener(OUT, hear); return; }
    let state; try { state = JSON.parse(ev.detail); } catch { return; }
    if (!state || typeof state !== 'object') return;
    window.dispatchEvent(new CustomEvent(HEARD));
    if (gain !== null && state.gain !== gain) tell({ do: 'gain', value: gain });
    send(state);
  }
  window.addEventListener(OUT, hear);
  // 뒤로 가기용으로 얼려 둔 페이지의 연결은 말없이 끊긴다. 미리 놓아야 돌아왔을 때 새로 잇는다.
  window.addEventListener('pagehide', () => { port?.disconnect(); port = null; });
  window.addEventListener('pageshow', ev => { if (ev.persisted && last) send(last); });
})();
