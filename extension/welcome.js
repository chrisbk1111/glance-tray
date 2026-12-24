/* 무엇을 어디로 보내는지 보여 주고 동의를 받는 화면. 설치한 직후와 확장 아이콘을 눌렀을 때 열린다.
   동의 여부는 storage.local의 agreed에만 적는다. background.js가 그 값이 바뀌는 것을 보고 시작하거나 멈춘다. */
'use strict';
const api = globalThis.browser ?? chrome;
const $ = id => document.getElementById(id);
const asks = !api.runtime.getURL('').startsWith('moz-extension:');      // Firefox는 설치할 때 브라우저가 묻는다
const DOWNLOADS = { permissions: ['downloads'] };

document.documentElement.lang = api.i18n.getUILanguage();
for (const el of document.querySelectorAll('[data-i18n]')) el.textContent = api.i18n.getMessage(el.dataset.i18n);

async function show(){
  const agreed = !asks || (await api.storage.local.get('agreed')).agreed === true;
  const downloads = await api.permissions.contains(DOWNLOADS);
  $('asking').hidden = $('consent').hidden = agreed;
  $('using').hidden = $('downloads').hidden = !agreed;
  $('off').hidden = !agreed || !asks;
  $('allow').hidden = downloads;
  $('allowed').hidden = !downloads;
  document.body.dataset.ready = '1';
}
$('agree').onclick = async () => { await api.storage.local.set({ agreed: true }); await show(); scrollTo(0, 0); };
$('stop').onclick = async () => { await api.storage.local.set({ agreed: false }); await show(); scrollTo(0, 0); };
$('allow').onclick = async () => { await api.permissions.request(DOWNLOADS); show(); };
api.storage.onChanged.addListener(show);
show();
