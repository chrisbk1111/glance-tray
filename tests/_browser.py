"""화면 시험용 브라우저 연결. Playwright가 있으면 그것을 쓰고, 없으면 이 PC의 Edge·Chrome을 직접 조종한다.

아래의 작은 구현은 이 폴더의 시험이 쓰는 Playwright 기능만 같은 이름으로 흉내 낸다(표준 라이브러리만 사용).
창 없는 모드와 임시 프로필만 쓰고, 소리는 항상 끈다."""
import base64
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ARGS = ["--headless", "--mute-audio", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-sync",
        "--disable-background-networking", "--disable-component-update", "--disable-default-apps", "--hide-scrollbars",
        "--disable-background-timer-throttling", "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding",
        "--force-color-profile=srgb", "--remote-debugging-port=0"]
WAIT = 30000


class Error(Exception):
    pass


class TimeoutError(Error):
    pass


def find_browser(channel):
    tail = {"msedge": r"Microsoft\Edge\Application\msedge.exe", "chrome": r"Google\Chrome\Application\chrome.exe"}[channel]
    for root in ("ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"):
        path = Path(os.environ.get(root, "")) / tail
        if path.is_file():
            return path
    raise Error(f"{channel}를 찾지 못했습니다")


def installed(channel):
    try:
        return bool(find_browser(channel))
    except Error:
        return False


class Socket:
    """서버가 보내는 글자 메시지만 다루는 WebSocket"""

    def __init__(self, port, path):
        self.sock = socket.create_connection(("127.0.0.1", port), 10)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall((f"GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                           f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        self.data, self.parts = b"", []
        while b"\r\n\r\n" not in self.data:
            self.data += self.sock.recv(65536)
        head, self.data = self.data.split(b"\r\n\r\n", 1)
        if b" 101 " not in head.split(b"\r\n", 1)[0]:
            raise Error("브라우저에 연결하지 못했습니다")

    def send(self, text, kind=1):
        body, mask = text if isinstance(text, bytes) else text.encode(), os.urandom(4)
        n = len(body)
        head = bytes([0x80 | kind]) + (bytes([0x80 | n]) if n < 126 else bytes([0xFE]) + struct.pack(">H", n) if n < 65536
                                       else bytes([0xFF]) + struct.pack(">Q", n))
        pad = (mask * (n // 4 + 1))[:n]
        self.sock.sendall(head + mask + (int.from_bytes(body, "big") ^ int.from_bytes(pad, "big")).to_bytes(n, "big"))

    def frame(self):
        if len(self.data) < 2:
            return None
        n, at = self.data[1] & 127, 2
        if n > 125:
            size = 2 if n == 126 else 8
            if len(self.data) < 2 + size:
                return None
            n, at = int.from_bytes(self.data[2:2 + size], "big"), 2 + size
        if len(self.data) < at + n:
            return None
        head, body, self.data = self.data[0], self.data[at:at + n], self.data[at + n:]
        return head, body

    def recv(self, timeout):
        """다음 메시지. timeout초 안에 오지 않으면 None"""
        end = time.monotonic() + timeout
        while True:
            while got := self.frame():
                head, body = got
                if head & 15 == 9:
                    self.send(body, 10)
                elif head & 15 == 8:
                    raise Error("브라우저가 연결을 끊었습니다")
                elif head & 15 in (0, 1):
                    self.parts.append(body)
                    if head & 128:
                        text, self.parts = b"".join(self.parts), []
                        return json.loads(text)
            self.sock.settimeout(max(.001, end - time.monotonic()))
            try:
                more = self.sock.recv(1 << 20)
            except (socket.timeout, BlockingIOError):
                return None
            if not more:
                raise Error("브라우저가 꺼졌습니다")
            self.data += more


class Browser:
    def __init__(self, channel):
        self.dir = tempfile.mkdtemp(prefix="taskbar-status-test-")
        self.proc = subprocess.Popen([str(find_browser(channel)), *ARGS, f"--user-data-dir={self.dir}", "about:blank"],
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        file, end = Path(self.dir) / "DevToolsActivePort", time.monotonic() + 30
        while True:
            try:
                port, path = file.read_text().split("\n")[:2]
                break
            except (OSError, ValueError):
                if time.monotonic() > end:
                    self.proc.kill()
                    raise Error("브라우저가 켜지지 않았습니다") from None
                time.sleep(.02)
        self.ws, self.n, self.pages, self.done = Socket(int(port), path.strip()), 0, {}, {}

    def pump(self, timeout):
        m = self.ws.recv(timeout)
        if m is None:
            return False
        if "id" in m:
            self.done[m["id"]] = m
        elif page := self.pages.get(m.get("sessionId")):
            page.event(m["method"], m["params"])
        return True

    def send(self, method, params=None, session=None):
        self.n += 1
        n = self.n
        self.ws.send(json.dumps({"id": n, "method": method, "params": params or {}} | ({"sessionId": session} if session else {})))
        end = time.monotonic() + 60
        while n not in self.done:
            self.pump(1)
            if time.monotonic() > end:
                raise TimeoutError(method)
        m = self.done.pop(n)
        if "error" in m:
            raise Error(f"{method}: {m['error'].get('message')}")
        return m["result"]

    def new_page(self, viewport=None, color_scheme="light"):
        context = self.send("Target.createBrowserContext")["browserContextId"]
        target = self.send("Target.createTarget", {"url": "about:blank", "browserContextId": context})["targetId"]
        session = self.send("Target.attachToTarget", {"targetId": target, "flatten": True})["sessionId"]
        return Page(self, context, session, viewport or {"width": 1280, "height": 720}, color_scheme)

    def close(self):
        try:
            self.send("Browser.close")
        except (Error, OSError):
            pass
        try:
            self.proc.wait(10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        for _ in range(20):
            shutil.rmtree(self.dir, ignore_errors=True)
            if not os.path.exists(self.dir):
                break
            time.sleep(.1)


# 글자가 식이면 그 값, 함수면 인자를 넣어 부른 값, 문장이면 마지막 값
RUN = """(async (src, arg) => {
  let whole = true;
  try { new Function('return (' + src + '\\n)') } catch { whole = false }
  let v = (0, eval)(whole ? '(' + src + '\\n)' : src);
  if (typeof v === 'function') v = v(arg);
  v = await v;
  try { return JSON.stringify(v) } catch { return undefined }
})"""
# 선택 단계를 차례로 따라가 요소를 찾는다
FIND = """(steps) => {
  let at = [document];
  for (const s of steps) {
    if ('nth' in s) { at = at.slice(s.nth, s.nth + 1); continue }
    at = [...new Set(at.flatMap(e => [...e.querySelectorAll(s.css)]))];
    if (s.text != null) { const flat = t => t.replace(/\\s+/g, ' ').trim().toLowerCase(); at = at.filter(e => flat(e.textContent).includes(flat(s.text))) }
  }
  return at;
}"""
SHOWN = "(e => { const r = e.getBoundingClientRect(); return e.isConnected && r.width > 0 && r.height > 0 && getComputedStyle(e).visibility === 'visible' })"


class Page:
    def __init__(self, browser, context, session, viewport, scheme):
        self.browser, self.context, self.session, self.handlers, self.loads = browser, context, session, {}, 0
        browser.pages[session] = self
        for domain in ("Page", "Runtime"):
            self.send(domain + ".enable")
        self.send("Emulation.setFocusEmulationEnabled", {"enabled": True})
        self.send("Emulation.setEmulatedMedia", {"features": [{"name": "prefers-color-scheme", "value": scheme},
                                                              {"name": "prefers-reduced-motion", "value": "no-preference"}]})
        self.set_viewport_size(viewport)
        self.mouse, self.keyboard = Mouse(self), Keyboard(self)

    def send(self, method, params=None):
        return self.browser.send(method, params, self.session)

    def event(self, method, p):
        if method == "Page.loadEventFired":
            self.loads += 1
        elif method == "Runtime.exceptionThrown":
            d = p["exceptionDetails"]
            for f in self.handlers.get("pageerror", []):
                f(Error(d.get("exception", {}).get("description") or d.get("text")))

    def on(self, name, f):
        self.handlers.setdefault(name, []).append(f)

    def set_viewport_size(self, size):
        self.send("Emulation.setDeviceMetricsOverride", {**size, "deviceScaleFactor": 1, "mobile": False})

    def add_init_script(self, source):
        self.send("Page.addScriptToEvaluateOnNewDocument", {"source": source})

    def goto(self, url):
        loads = self.loads
        if text := self.send("Page.navigate", {"url": url}).get("errorText"):
            raise Error(f"{url}: {text}")
        self.poll(lambda: self.loads > loads, WAIT, url, 0)

    def poll(self, check, timeout, what, gap=.015):
        end = time.monotonic() + timeout / 1000
        while True:
            if got := check():
                return got
            if time.monotonic() > end:
                raise TimeoutError(f"{timeout}ms 안에 되지 않음: {what}")
            self.wait_for_timeout(gap * 1000) if gap else self.browser.pump(.05)

    def evaluate(self, source, arg=None):
        r = self.send("Runtime.evaluate", {"expression": f"{RUN}({json.dumps(source)}, {json.dumps(arg)})", "awaitPromise": True, "returnByValue": True})
        if "exceptionDetails" in r:
            d = r["exceptionDetails"]
            raise Error(d.get("exception", {}).get("description") or d.get("text"))
        value = r["result"].get("value")
        return None if value is None else json.loads(value)

    def wait_for_timeout(self, ms):
        end = time.monotonic() + ms / 1000
        while (left := end - time.monotonic()) > 0:
            self.browser.pump(left)

    def wait_for_function(self, source, arg=None, timeout=WAIT):
        return self.poll(lambda: self.evaluate(source, arg), timeout, source)

    def wait_for_selector(self, selector, timeout=WAIT):
        self.poll(self.locator(selector).first.is_visible, timeout, selector)

    def locator(self, css, has_text=None):
        return Locator(self, [{"css": css, "text": has_text}])

    def content(self):
        return self.evaluate("document.documentElement.outerHTML")

    def close(self):
        self.browser.pages.pop(self.session, None)
        self.browser.send("Target.disposeBrowserContext", {"browserContextId": self.context})


class Mouse:
    BITS = {"left": 1, "right": 2, "middle": 4}

    def __init__(self, page):
        self.page, self.x, self.y, self.buttons, self.button = page, 0, 0, 0, "none"

    def event(self, kind, **more):
        self.page.send("Input.dispatchMouseEvent", {"type": kind, "x": self.x, "y": self.y, "buttons": self.buttons, "button": self.button} | more)

    def move(self, x, y):
        self.x, self.y = x, y
        self.event("mouseMoved")

    def down(self, button="left"):
        self.buttons |= self.BITS[button]
        self.button = button
        self.event("mousePressed", clickCount=1)

    def up(self, button="left"):
        self.buttons &= ~self.BITS[button]
        self.event("mouseReleased", button=button, clickCount=1)
        self.button = "none"

    def click(self, x, y, button="left"):
        self.move(x, y)
        self.down(button)
        self.up(button)

    def wheel(self, dx, dy):
        self.event("mouseWheel", deltaX=dx, deltaY=dy, button="none")


class Keyboard:
    CODES = {"Escape": 27, "Enter": 13, "Tab": 9, "ArrowUp": 38, "ArrowDown": 40, "ArrowLeft": 37, "ArrowRight": 39}

    def __init__(self, page):
        self.page = page

    def press(self, key):
        for kind in ("rawKeyDown", "keyUp"):
            self.page.send("Input.dispatchKeyEvent", {"type": kind, "key": key, "code": key, "windowsVirtualKeyCode": self.CODES[key]})


class Locator:
    def __init__(self, page, steps):
        self.page, self.steps = page, steps

    def locator(self, css, has_text=None):
        return Locator(self.page, self.steps + [{"css": css, "text": has_text}])

    def nth(self, i):
        return Locator(self.page, self.steps + [{"nth": i}])

    @property
    def first(self):
        return self.nth(0)

    def all(self, body, arg=None):
        """찾은 요소 전부(all)로 body를 계산한다."""
        return self.page.evaluate(f"([steps, arg]) => {{ const all = ({FIND})(steps); return {body} }}", [self.steps, arg])

    def one(self, body, arg=None, timeout=WAIT, ready="true"):
        """하나뿐인 요소(e)가 준비될 때까지 기다려 body를 계산한다."""
        def look():
            got = self.all(f"all.length === 1 ? (e => ({ready}) ? {{v: ({body}) ?? null}} : null)(all[0]) : all.length", arg)
            if isinstance(got, int) and got > 1:
                raise Error(f"{self.steps}: 요소가 {got}개")
            return got if isinstance(got, dict) else None
        return self.page.poll(look, timeout, self.steps)["v"]

    def count(self):
        return self.all("all.length")

    def evaluate(self, source, arg=None):
        return self.one(f"({source})(e, arg)", arg)

    def all_text_contents(self):
        return self.all("all.map(e => e.textContent)")

    def inner_text(self):
        return self.one("e.innerText")

    def get_attribute(self, name):
        return self.one("e.getAttribute(arg)", name)

    def input_value(self):
        return self.one("e.value")

    def is_visible(self):
        n, seen = self.all(f"[all.length, all.length === 1 && {SHOWN}(all[0])]")
        if n > 1:
            raise Error(f"{self.steps}: 요소가 {n}개")
        return seen

    def is_hidden(self):
        return not self.is_visible()

    def is_disabled(self):
        return self.one("e.matches(':disabled')")

    def is_enabled(self):
        return not self.is_disabled()

    def bounding_box(self):
        return self.one("(r => r.width || r.height ? {x: r.x, y: r.y, width: r.width, height: r.height} : null)(e.getBoundingClientRect())")

    def dispatch_event(self, name):
        self.one("e.dispatchEvent(new Event(arg, {bubbles: true, cancelable: true, composed: true}))", name)

    def point(self, position, timeout):
        """움직임이 멎고 그 자리에서 실제로 눌리는 요소가 될 때까지 기다린 뒤의 좌표"""
        end, last = time.monotonic() + timeout / 1000, None
        while True:
            left = max(1, (end - time.monotonic()) * 1000)
            now = self.one("(r => { const x = r.x + (arg ? arg.x : r.width/2), y = r.y + (arg ? arg.y : r.height/2), h = document.elementFromPoint(x, y);"
                           " return [x, y, !!h && (e === h || e.contains(h))] })(e.getBoundingClientRect())", position, left, f"{SHOWN}(e) && !e.matches(':disabled')")
            if now == last and now[2]:
                return now[:2]
            if time.monotonic() > end:
                raise TimeoutError(f"누를 수 없음: {self.steps}")
            last = now
            self.page.wait_for_timeout(20)

    def hover(self, position=None, timeout=WAIT):
        self.page.mouse.move(*self.point(position, timeout))

    def click(self, position=None, timeout=WAIT):
        self.page.mouse.click(*self.point(position, timeout))

    def screenshot(self):
        box = self.bounding_box()
        return base64.b64decode(self.page.send("Page.captureScreenshot", {"format": "png", "clip": {**box, "scale": 1}})["data"])


class _Playwright:
    """with sync_playwright() as pw: pw.chromium.launch(...)"""

    def __enter__(self):
        self.open = []
        self.chromium = self
        return self

    def launch(self, channel="msedge", headless=True):
        self.open.append(Browser(channel))
        return self.open[-1]

    def __exit__(self, *_):
        for b in self.open:
            if b.proc.poll() is None:
                b.close()


try:
    from playwright.sync_api import sync_playwright
except ImportError:
    sync_playwright = _Playwright


def main(tests):
    """파일 하나로 실행할 때: 인자로 준 브라우저(없으면 둘 다)에서 시험을 차례로 돌린다."""
    with sync_playwright() as pw:
        for channel in sys.argv[1:] or ["msedge", "chrome"]:
            browser = pw.chromium.launch(channel=channel, headless=True)
            for test in tests:
                test(browser)
            browser.close()
            print(channel, "OK", flush=True)
