/* 탭마다 재생 상태를 모아 상태창 앱에 보내고, 앱이 시키는 일을 해당 탭에 전한다.
   앱과는 네이티브 메시징으로만 이야기한다. 재생 정보를 인터넷으로 보내지 않는다. */
'use strict';
const api = globalThis.browser ?? chrome;
const HOST = 'io.github.chrisbk1111.taskbarstatus';
const TONE_SECONDS = 3;                 // 미디어 요소 없이 나는 소리는 이만큼 이어져야 목록에 올린다
const frames = new Map();               // 탭 → Map(프레임 → { port, state, at })
const info = new Map();                 // 탭 → { level, active(마지막으로 소리 난 시각), loudSince, art, icon(보낸 그림 주소) }
let app = null, lastTry = 0, pushTimer = 0, idleTimer = 0;
const SOON = 5000, SELDOM = 60000;
let patience = SOON;                    // 다시 이어 보기까지 기다릴 시간. 앱이 없으면 점점 늘리고, 앱이 인사하면 되돌린다
let retry = 0;
let resting = false, restTimer = 0;     // 앱이 꺼져 있어 탭들의 음량을 원래대로 돌려 둔 동안 true

/* 동의하기 전에는 탭 정보를 모으지도, 앱에 보내지도 않는다. 동의는 welcome.html에서 받는다.
   Firefox는 설치할 때 브라우저가 manifest의 data_collection_permissions를 보여 주고 직접 동의를 받는다. */
const asks = !api.runtime.getURL('').startsWith('moz-extension:');
let agreed = !asks;
const ready = asks ? api.storage.local.get('agreed').then(o => { if (o.agreed === true) agree(); }, () => {}) : Promise.resolve();
api.storage.onChanged.addListener((change, area) => {
  if (!asks || area !== 'local' || !change.agreed) return;
  if (change.agreed.newValue === true){ agree(); greet(); } else withdraw();
});
const openWelcome = () => api.tabs.create({ url: api.runtime.getURL('welcome.html') });

const about = id => { if (!info.has(id)) info.set(id, { level: 100, active: 0, loudSince: 0, art: '', icon: '' }); return info.get(id); };
const store = api.storage.session;
const levelKey = (id, host) => `level:${id}:${host}`;
/* 소리가 난 때도 적어 둔다. 이 스크립트가 쉬었다 깨어나도, 듣다가 멈춰 둔 탭의 카드가 빠지지 않게. */
const heardKey = (id, host) => `heard:${id}:${host}`;
function noteHeard(id, it, now){
  it.active = now;
  if (it.host === undefined || now - (it.noted || 0) < 30000) return;
  it.noted = now;
  store.set({ [heardKey(id, it.host)]: now });
}
/* 앱에는 어느 사이트인지만 알려 준다. 페이지 주소는 보내지 않는다. */
const siteOf = url => { try { const u = new URL(url); return /^https?:$/.test(u.protocol) ? u.origin + '/' : ''; } catch { return ''; } };
const hostOf = url => { try { return new URL(url).host; } catch { return ''; } };

/* 웹 페이지는 page.js 흉내를 내어 무엇이든 보낼 수 있다. 값의 종류와 크기를 여기서 맞춘다.
   반쪽만 남은 이모지는 바꿔 둔다. 그대로 보내면 앱이 메시지를 통째로 읽지 못한다. */
const text = (v, max = 500) => typeof v === 'string' ? v.slice(0, max).toWellFormed() : '';
const number = (v, max) => Number.isFinite(v) ? Math.max(0, Math.min(max, v)) : 0;
function clean(s){
  if (!s || typeof s !== 'object') return { none: true };
  const p = s.preview, preview = p && typeof p === 'object' ? { playing: !!p.playing, title: text(p.title), duration: number(p.duration, 1e7) } : undefined;
  if (s.none) return { none: true, preview };
  if (s.tone) return { tone: true, preview };
  return {
    preview, hum: !!s.hum,
    playing: !!s.playing, silent: !!s.silent, canSeek: !!s.canSeek, prev: !!s.prev, next: !!s.next,
    position: number(s.position, 1e7), duration: s.duration < 1e7 ? number(s.duration, 1e7) : 0, rate: number(s.rate, 16) || 1,
    title: text(s.title), artist: text(s.artist), frame: text(s.frame), art: typeof s.art === 'string' ? s.art : ''
  };
}

/* 그림 주소도 페이지가 정한다. 공유기나 이 PC의 다른 프로그램 주소를 적어도 대신 접속해 주지 않는다. */
function isLocal(host){
  if (host.startsWith('[')) return !/^\[[23]/.test(host);          // 인터넷의 IPv6 주소는 2나 3으로 시작한다
  if (/^[\d.]+$/.test(host)){
    const [a, b] = host.split('.').map(Number);
    return a === 0 || a === 10 || a === 127 || a >= 224 || (a === 100 && b >= 64 && b < 128) || (a === 169 && b === 254)
      || (a === 172 && b >= 16 && b < 32) || (a === 192 && b === 168);
  }
  return !host.includes('.') || /\.(local|localhost|internal|lan|home|arpa)\.?$/.test(host);
}
function mayFetch(url, page){
  let u; try { u = new URL(url); } catch { return false; }
  if (u.protocol === 'data:' || u.protocol === 'blob:') return true;       // blob:은 페이지가 읽어 넘겨준 것만 쓴다
  return /^https?:$/.test(u.protocol) && (u.host === hostOf(page) || !isLocal(u.hostname));
}

/* ---------- 상태창 앱 ---------- */
/* 앱이 꺼지거나 그만 보내기를 누르면 줄여 둔 음량을 되돌릴 방법이 없다. 그동안은 원래 크기로 들려주고, 다시 이어지면 정해 둔 음량으로 돌아간다. */
const gainOf = id => resting || !agreed ? 1 : about(id).level / 100;
function tellGain(){ for (const [id, list] of frames) for (const f of list.values()) f.port.postMessage({ do: 'gain', value: gainOf(id) }); }
/* 앱이 스스로 다시 켜지거나 잠깐 끊긴 것이면 곧 인사(hello)가 온다. 그때까지는 그대로 둔다. */
function restSoon(ms){ restTimer ||= setTimeout(() => { restTimer = 0; if (!resting){ resting = true; tellGain(); } }, ms); }
function wake(){ clearTimeout(restTimer); restTimer = 0; if (resting){ resting = false; tellGain(); } }
function agree(){
  if (agreed) return;
  agreed = true;
  lastTry = 0; patience = SOON;
  // 페이지는 음량을 받으면 지금 상태를 다시 알린다
  tellGain();
  refreshDownloads();
  push();
}
/* 설치하거나 동의한 직후에는 재생 중인 것이 없어도 한 번 이어서, 앱의 연결 창에 바로 ‘연결됨’이 나오게 한다. 30초 뒤에 push()가 끊는다. */
function greet(){ connect(); push(); }
function withdraw(){
  if (!agreed) return;
  send({ type: 'tabs', tabs: [] });
  if (downloading) send({ type: 'download', active: null });
  agreed = downloading = false;
  clearTimeout(pushTimer); clearTimeout(downloadTimer); clearTimeout(idleTimer);
  pushTimer = 0; downloadRevision++;
  for (const list of frames.values()) for (const f of list.values()) f.state = { none: true };
  for (const it of info.values()){ it.active = it.loudSince = 0; it.art = it.icon = ''; }
  wake(); tellGain();
  if (app){ app.disconnect(); app = null; }
}
function connect(){
  if (!agreed || app) return;
  const wait = lastTry + patience - Date.now();
  if (wait > 0){ retry ||= setTimeout(() => { retry = 0; if (frames.size) push(); }, wait + 50); return; }
  if (lastTry) patience = Math.min(patience * 2, SELDOM);
  lastTry = Date.now();
  try { app = api.runtime.connectNative(HOST); } catch { app = null; restSoon(8000); return; }
  restSoon(8000);
  app.onMessage.addListener(onCommand);
  app.onDisconnect.addListener(() => {
    void api.runtime.lastError;         // 앱이 설치돼 있지 않으면 여기로 온다
    app = null;
    restSoon(8000);
    if (frames.size) setTimeout(() => { if (frames.size) push(); }, patience + 500);
  });
}
function send(msg){ if (app){ try { app.postMessage(msg); } catch { app = null; } } }

/* Windows 10의 작업 표시줄에서 빠지는 다운로드 진행률. 사용자가 welcome.html에서 허용할 때만 읽는다. */
let downloading = false, downloadTimer, downloadRevision = 0;
async function refreshDownloads(){
  if (!agreed) return;
  const revision = ++downloadRevision;
  clearTimeout(downloadTimer);
  let items = [];
  try {
    if (api.downloads && await api.permissions.contains({ permissions: ['downloads'] })){
      const active = await api.downloads.search({ state: 'in_progress', limit: 0 });
      items = active.filter(item => !item.incognito && !item.paused);     // 멈추거나 다시 시작하면 onChanged가 알려 준다
    }
  } catch { /* 권한이 회수되면 표시를 지운다. */ }
  if (revision !== downloadRevision) return;
  const previous = downloading;
  downloading = items.length > 0;
  if (downloading){
    // 파일명과 주소는 보내지 않는다. 바이트 수 변화는 onChanged가 알려주지 않는다.
    const total = items.reduce((sum, item) => sum + item.totalBytes, 0);
    const received = items.reduce((sum, item) => sum + item.bytesReceived, 0);
    const progress = items.every(item => item.totalBytes > 0) ? Math.min(1, received / total) : null;
    connect();
    send({ type: 'download', active: { progress } });
    downloadTimer = setTimeout(refreshDownloads, 750);
  } else if (previous){
    send({ type: 'download', active: null });
    push();
  }
}
function watchDownloads(){
  if (!api.downloads) return;
  api.downloads.onCreated.addListener(refreshDownloads);
  api.downloads.onChanged.addListener(refreshDownloads);
  refreshDownloads();
}
api.action.onClicked.addListener(openWelcome);
api.permissions.onAdded.addListener(added => { if (added.permissions?.includes('downloads')) watchDownloads(); });
api.permissions.onRemoved.addListener(refreshDownloads);
watchDownloads();

/* ---------- 페이지 ---------- */
api.runtime.onConnect.addListener(port => {
  const tab = port.sender?.tab?.id, frame = port.sender?.frameId ?? 0;
  if (port.name !== 'media' || tab === undefined) return;
  if (!frames.has(tab)) frames.set(tab, new Map());
  frames.get(tab).set(frame, { port, state: { none: true }, at: Date.now(), picture: null });
  const host = hostOf(port.sender.tab.url), key = levelKey(tab, host);
  // 확장이 업데이트되면 적어 둔 음량이 지워진다. 그때는 페이지에 걸려 있는 음량(gain)에서 이어 간다. bridge.js는 잇자마자 상태를 보낸다.
  const first = new Promise(ok => port.onMessage.addListener(state => ok(Number.isFinite(state?.gain) ? Math.round(number(state.gain, 1) * 100) : 100)));
  Promise.all([store.get(key), store.get(heardKey(tab, host))]).then(async ([saved, heard]) => {
    const level = saved[key] ?? await first;
    if (level !== 100 && saved[key] === undefined) store.set({ [key]: level });
    const it = about(tab);
    // 다른 사이트로 옮겨 갔다. 앞 사이트에서 소리가 났던 것은 잊는다.
    if (it.host !== undefined && it.host !== host){ store.remove(heardKey(tab, it.host)); it.active = it.loudSince = it.noted = 0; it.watched = false; }
    it.active ||= number(heard[heardKey(tab, host)], Date.now());
    it.watched ||= it.active > 0;
    it.level = level; it.host = host;
    port.postMessage({ do: 'gain', value: gainOf(tab) });
    push();
  }).catch(() => {});
  port.onMessage.addListener(state => {
    const f = frames.get(tab)?.get(frame);
    if (!agreed || f?.port !== port) return;
    if (state?.picture){
      const { url, data } = state.picture;
      if (typeof url !== 'string' || typeof data !== 'string' || !data.startsWith('data:')) return;
      f.picture = { url, data };
      if (f.state.art === url){ const it = about(tab); if (it.art === url) it.art = ''; push(); }
      return;
    }
    const next = clean(state);
    f.next = next;
    const show = () => { clearTimeout(f.leaving); f.leaving = 0; f.state = f.next; f.at = Date.now(); push(); };
    // 다음 곡으로 넘어가는 동안 잠깐 재생할 것이 없는 사이트가 많다. 그사이 카드가 깜박이지 않게, 정말 없어진 것인지 조금 두고 본다.
    // 사운드클라우드처럼 Web Audio를 쓰는 곳은 그사이 소리 만드는 중(tone)으로 보인다.
    if ((next.none || next.tone) && !next.preview && !f.state.none && !f.state.tone) f.leaving ||= setTimeout(show, 2000);
    else show();
  });
  port.onDisconnect.addListener(() => {
    void api.runtime.lastError;
    if (frames.get(tab)?.get(frame)?.port === port) frames.get(tab).delete(frame);
    if (!frames.get(tab)?.size) frames.delete(tab);
    push();
  });
});
api.tabs.onUpdated.addListener((id, change) => {
  if (frames.has(id) && ('audible' in change || 'mutedInfo' in change || 'title' in change || 'url' in change || 'favIconUrl' in change)) push();
});
api.tabs.onRemoved.addListener(id => { frames.delete(id); info.delete(id); push(); });

/* 탭 안에서 대표로 보여 줄 프레임: 소리 나는 것, 재생 중인 것, 긴 것 순서 */
function best(id){
  const rank = s => (s.playing ? 4 : 0) + (s.silent ? 0 : 2) + (s.duration > 0 ? 1 : 0);
  return [...(frames.get(id)?.values() ?? [])].filter(f => !f.state.none && !f.state.tone)
    .sort((a, b) => rank(b.state) - rank(a.state) || b.state.duration - a.state.duration)[0];
}

function push(){
  if (!agreed || pushTimer) return;
  pushTimer = setTimeout(async () => {
    pushTimer = 0;
    const now = Date.now(), tabs = [], previews = [];
    let again = 0;
    for (const id of [...frames.keys()]){
      let tab; try { tab = await api.tabs.get(id); } catch { continue; }
      if (!frames.has(id)) continue;                  // 묻는 사이에 닫혔다
      const it = about(id), f = best(id), all = [...frames.get(id).values()].map(f => f.state);
      let s = f?.state;
      const humming = all.some(s => s.tone || s.hum);          // Web Audio로 소리를 만들고 있다
      /* 여기서 음소거하거나 0%로 줄이면 '소리 남' 표시도 꺼진다. 그때 카드를 빼면 다시 켤 수 없으니, 소리를 만들고 있는 동안은 남긴다.
         음소거는 다른 사이트로 옮겨 가도 남고 0%는 그 사이트로 돌아오면 되살아나므로, 이 페이지에서 들은 적이 없어도 보여 준다. */
      const muted = !!tab.mutedInfo?.muted;
      const ours = it.level === 0 || (muted && tab.mutedInfo.reason === 'extension' && tab.mutedInfo.extensionId === api.runtime.id);
      const silenced = humming && (ours || (it.active && muted));
      // 유튜브 목록의 미리보기에서 나는 소리는 이 탭에서 듣는 것으로 치지 않는다
      const seen = all.map(s => s.preview).filter(Boolean), peek = seen.some(p => p.playing);
      previews.push(...seen.map(({ title, duration }) => ({ title, duration })));
      if (s?.playing && !s.silent && (tab.audible || ours)) it.watched = true;
      if (tab.audible && !peek) it.loudSince ||= now; else if (silenced) it.loudSince ||= it.active ? 1 : now; else it.loudSince = 0;
      // 튼 적 없는 영상이 있는 페이지에서 Web Audio 소리가 난다. 듣고 있는 것은 그 영상이 아니다.
      if (s && (s.silent || !s.playing) && humming && !it.watched && it.loudSince) s = undefined;
      const tone = !s && it.loudSince > 0;
      if (tone && now - it.loudSince < TONE_SECONDS * 1000){ again = TONE_SECONDS * 1000; continue; }
      if (tone || (s?.playing && (tab.audible || (ours && !s.silent)))) noteHeard(id, it, now);
      if (!it.active || (!s && !tone)) continue;      // 소리가 난 적 없는 탭
      tabs.push({
        id, title: text(tab.title), url: text(siteOf(tab.url)), muted, level: it.level, active: it.active,
        playing: s ? s.playing : true, position: s?.position || 0, duration: s?.duration || 0, rate: s?.rate || 1, at: f?.at || now,
        canToggle: !!s, canSeek: !!s?.canSeek, prev: !!s?.prev, next: !!s?.next, name: s?.title || '', artist: s?.artist || '', frame: s?.frame || ''
      });
      const icon = tab.favIconUrl || '';
      if (icon && icon !== it.icon){ it.icon = icon; sendPicture('icon', id, icon, tab.url); }
      const art = s?.art || '';
      if (art !== it.art){ it.art = art; sendPicture('art', id, art, tab.url); }
    }
    // 목록에서 빠지면 앱도 그림을 버린다. 다시 나타날 때 새로 보낸다.
    for (const [id, it] of info) if (!tabs.some(t => t.id === id)) it.art = it.icon = '';
    if (tabs.length || previews.length || app){ connect(); send({ type: 'tabs', tabs, previews }); }
    clearTimeout(idleTimer);
    // 들을 것이 없으면 앱과의 연결도 끊어 둔다
    if (!frames.size) idleTimer = setTimeout(() => { if (!frames.size && !downloading && app){ app.disconnect(); app = null; lastTry = 0; } }, 30000);
    if (again) setTimeout(push, again);
  }, 60);
}

/* 큰 그림은 줄여서 보낸다 */
async function shrink(blob){
  const image = await createImageBitmap(blob), scale = Math.min(1, 512 / Math.max(image.width, image.height));
  const canvas = new OffscreenCanvas(Math.max(1, Math.round(image.width * scale)), Math.max(1, Math.round(image.height * scale)));
  const ctx = canvas.getContext('2d');
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
  image.close();
  return canvas.convertToBlob({ type: 'image/webp', quality: .9 });
}

/* 앨범 그림과 사이트 아이콘. 앱이 직접 인터넷에 접속하지 않도록 브라우저 캐시에서 꺼내 넘겨준다. */
async function sendPicture(type, id, url, page, tries = 0){
  // 페이지가 만든 그림은 bridge.js가 읽어 넘겨준 것을 쓴다. 아직 안 왔으면 온 뒤에 다시 불린다.
  const own = url.startsWith('blob:'), from = own ? [...(frames.get(id)?.values() ?? [])].find(f => f.picture?.url === url)?.picture.data : url;
  let data = '';
  try {
    if (from && mayFetch(url, page)){
      let blob = await (await fetch(from, { credentials: 'omit', cache: 'force-cache' })).blob();
      let mime = blob.type.split(';')[0];
      if (!mime.startsWith('image/')){ await createImageBitmap(blob); mime = 'image/png'; }   // 종류를 잘못 알려 주는 서버
      if (blob.size >= 600000 && blob.size < 50e6) blob = await shrink(blob), mime = blob.type;
      if (blob.size < 600000){
        const bytes = new Uint8Array(await blob.arrayBuffer());
        let bin = ''; for (let i = 0; i < bytes.length; i += 8192) bin += String.fromCharCode(...bytes.subarray(i, i + 8192));
        data = `data:${mime};base64,${btoa(bin)}`;
      }
    }
  } catch {}
  const now = () => info.get(id)?.[type] === url;
  if (now()){ connect(); send({ type, id, data }); }
  // 받기가 잠깐 실패한 것일 수 있어, 그림이 그대로면 점점 드물게 몇 번 더 받아 본다
  const again = [3000, 10000, 30000][tries];
  if (!data && url && !own && again && mayFetch(url, page)) setTimeout(() => { if (now()) sendPicture(type, id, url, page, tries + 1); }, again);
}

/* ---------- 앱이 시키는 일 ---------- */
function onCommand(msg){
  if (msg?.type === 'bye'){ restSoon(5000); return; }    // 앱이 꺼졌다
  if (msg?.type === 'hello'){           // 앱이 (다시) 켜졌다: 처음부터 다시 보낸다
    patience = SOON;
    wake();
    for (const it of info.values()) it.art = it.icon = '';
    refreshDownloads();
    push(); return;
  }
  const id = msg?.tab;
  if (!frames.has(id)) return;
  if (msg.do === 'volume'){
    const it = about(id);
    it.level = Math.max(0, Math.min(100, Math.round(msg.value)));
    if (Number.isNaN(it.level)) it.level = 100;
    store.set({ [levelKey(id, it.host)]: it.level });
    for (const f of frames.get(id).values()) f.port.postMessage({ do: 'gain', value: gainOf(id) });
    push();
  } else if (msg.do === 'mute') api.tabs.update(id, { muted: !!msg.value });
  else if (msg.do === 'close') api.tabs.remove(id);
  else if (['toggle', 'pause', 'next', 'prev', 'seek'].includes(msg.do)) best(id)?.port.postMessage({ do: msg.do, value: msg.value });
}

/* 설치하기 전에 열어 둔 탭에도 넣는다 (Firefox는 스스로 넣는다. 두 번 들어가도 한 번만 돈다) */
api.runtime.onInstalled.addListener(async ({ reason }) => {
  await ready;
  if (agreed) greet();
  else if (reason === 'install' || reason === 'update') openWelcome();
  for (const tab of await api.tabs.query({ url: ['http://*/*', 'https://*/*'] })){
    if (tab.discarded) continue;
    const target = { tabId: tab.id, allFrames: true };
    try {
      await api.scripting.executeScript({ target, files: ['bridge.js'] });
      await api.scripting.executeScript({ target, files: ['page.js'], world: 'MAIN' });
    } catch {}
  }
});
