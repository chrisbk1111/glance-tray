"""로컬 화면 회귀 시험. Windows 앱이나 실제 음량에 연결하지 않는다."""
from pathlib import Path
from _browser import main

PAGE = (Path(__file__).resolve().parents[1] / "src/index.html").as_uri()
MOCK = """
const handlers = {};
window.fire = (name,payload) => handlers[name]?.({payload});
window.writes = [];
window.__TAURI__ = {
  webviewWindow:{ getCurrentWebviewWindow: () => ({label:'pill'}) },
  event:{listen:(e,f) => handlers[e] = f, emit:()=>{}},
  core:{invoke:async (cmd,args) => {
    if(cmd === 'volume_cmd') writes.push(args);
    if(cmd === 'get_settings') return {place:'tray', ui:'ko'};
  }}
};
window.media = (app,name,level,youtube=false,n=0) => ({
  id:app+'#'+n, key:app+n, app, name, youtube, title:'테스트 '+n, artist:'여울',
  browser:name!=='Spotify', playing:false, position:15, duration:120, canSeek:true,
  volume:level===null?null:{level,muted:false}
});
window.input = (kind,x,dy=0) => fire('pill-input',{kind,x,y:20,dy});
"""


def until(page, check):
    """PC가 바쁘면 화면이 늦게 바뀐다. 정해 둔 시간 대신 조건이 맞을 때까지 기다린다."""
    page.wait_for_function(check, timeout=10000)


def text_is(selector, text):
    return f"document.querySelector({selector!r})?.innerText === {text!r}"


def test_embedded(browser):
    page = browser.new_page(viewport={"width": 280, "height": 40})
    errors = []
    page.on("pageerror", lambda e: errors.append(e))
    page.add_init_script(MOCK)
    page.goto(PAGE)
    page.evaluate("""() => {
      window.zen = media('browserID','Zen',50,true);
      window.sp = media('Spotify.exe','Spotify',68);
      fire('media',[sp,zen]);
    }""")
    until(page, "document.querySelectorAll('.layer').length === 2")
    page.wait_for_timeout(250)      # 카드가 자리를 잡을 때까지
    page.evaluate("input('wheel',105,-100);input('wheel',105,-120);input('middle',105)")
    until(page, "writes.at(-1)?.level === 54 && writes.at(-1).muted")
    until(page, text_is(".show-volume output", "54%"))
    cmd = page.evaluate("writes.at(-1)")
    assert cmd["level"] == 54 and cmd["muted"] and cmd["appId"] == "browserID"
    assert page.locator(".show-volume output").inner_text() == "54%"
    assert "YouTube · 음소거" in page.locator(".show-volume").inner_text()
    assert page.locator(".show-volume .ico svg").get_attribute("aria-label") == "YouTube"
    page.evaluate("fire('media',[sp,zen])")
    assert page.locator(".show-volume output").inner_text() == "54%"
    page.evaluate("fire('volume-result',['browserID',writes.at(-1).seq,true]); writes.length=0")
    page.evaluate("input('wheel',25,-100)")
    page.wait_for_timeout(550)
    page.evaluate("input('wheel',235,100); input('middle',235)")
    assert not page.evaluate("writes.length")
    page.evaluate("input('wheel',95,100)")
    until(page, "writes.length > 0")
    cmd = page.evaluate("writes.at(-1)")
    assert cmd["appId"] == "Spotify.exe" and cmd["level"] == 66 and cmd["muted"] is None
    page.evaluate("fire('volume-result',['Spotify.exe',writes.at(-1).seq,false])")
    until(page, "document.querySelector('.volume-error')?.innerText.includes('음량 변경 실패')")
    page.evaluate("fire('media',[media('Spotify.exe','Spotify',null)]);writes.length=0")
    until(page, "document.querySelectorAll('.layer').length === 1")
    page.evaluate("input('wheel',100,100); input('middle',100)")
    page.wait_for_timeout(120)
    assert not page.evaluate("writes.length")
    assert "오디오 연결 대기" in page.locator(".layer").inner_text()
    page.evaluate("fire('media',[zen,media('browserID','Zen',50,false,1)])")
    until(page, "document.querySelectorAll('.layer').length === 2 && !document.querySelector('.layer .volume-error, .layer.volume-error')")
    page.wait_for_timeout(550)      # 앞의 휠과 이어진 동작으로 세지 않게
    page.evaluate("input('wheel',120,100)")
    until(page, "[...document.querySelectorAll('.layer output')].every(o => o.textContent === '48%')")
    assert page.locator(".layer output").all_text_contents() == ["48%", "48%"]
    assert not errors, errors
    page.close()


def test_preview(browser, theme):
    page = browser.new_page(viewport={"width": 360, "height": 450}, color_scheme=theme)
    errors = []
    page.on("pageerror", lambda e: errors.append(e))
    page.goto(PAGE + "?lang=ko")
    page.wait_for_selector(".music-text")
    page.evaluate("document.querySelector('.music-text').click()")
    page.wait_for_timeout(650)
    assert page.locator("#panel").bounding_box()["height"] < 390
    page.evaluate("""() => {
        const slider=document.querySelector('.volume input');
        slider.value='41'; slider.dispatchEvent(new Event('input',{bubbles:true}));
        document.querySelector('[data-a=mute]').click();
    }""")
    until(page, text_is(".show-volume output", "41%"))
    until(page, "document.querySelector('[data-a=mute]').ariaPressed === 'true'")
    assert page.locator(".show-volume output").inner_text() == "41%"
    assert page.locator(".volume input").input_value() == "41"
    assert page.locator("[data-a=mute]").get_attribute("aria-pressed") == "true"
    page.evaluate("document.querySelector('[data-a=mute]').click()")
    until(page, "document.querySelector('[data-a=mute]').ariaPressed === 'false'")
    until(page, "!document.querySelector('.show-volume')")
    assert not errors, errors
    page.close()


if __name__ == "__main__":
    main([test_embedded, lambda b: test_preview(b, "light"), lambda b: test_preview(b, "dark")])
