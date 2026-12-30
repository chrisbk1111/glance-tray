"""앱을 진짜로 켜 보는 시험. 켜 둔 상태창과 겹치지 않게 이름이 다른 시험용 사본을 만들어, 화면에 보이지 않는 데스크톱에서
가짜 작업 표시줄에 붙인다. 소리를 내거나 마우스·키보드를 움직이지 않는다. 시험하는 것:
붙는 자리, 앱 버튼과 다른 프로그램이 띄운 것 피하기, 두 번 켜기, 예전 이름의 앱 이어받기, 정보 창, 새 버전 알림, 탐색기 재시작, 작업 표시줄 크기와 자리 바뀜, 망가진 설정 파일, 메뉴 설정, 진짜 미디어 재생기, 확장 연결, 문제 기록.

    python tests/app_test.py [시험 이름...]     처음에는 빌드하느라 몇 분 걸린다
"""
import ctypes as C, ctypes.wintypes as W
import base64, hashlib, json, os, queue, shutil, socket, struct, subprocess, sys, tempfile, threading, time, traceback, urllib.request, winreg
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from _browser import RUN, Error, Socket
from _cargo import cargo
from strings_test import HANGUL, strings

ROOT = Path(__file__).resolve().parent.parent
WORK = ROOT / "src-tauri/target/apptest"
CONF = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
NAME, PAGE = CONF["productName"], CONF["bundle"]["homepage"]
REAL = CONF["identifier"], "com.winterproject.taskbarstatus"
OWNER = REAL[0].split(".")[2]
# OLD: 이름을 바꾸기 전의 앱, EARLY: 공개 전의 시험판 (앱 ID에서 만든 사람 부분만 다르다)
ID, OLD, EARLY = "com.example.gtprobe.taskbarstatus", "com.example.gtprobe-old", "com.example.gtearly.taskbarstatus"
FORK = "com.example.gtfork.taskbarstatus"       # 누가 고쳐서 따로 낸 앱
THEME, SOFTWARE = rf"Software\{ID}", rf"Software\{ID}-registry"      # 앱이 쓰는 레지스트리도 시험용 자리로 돌린다
RUN_KEY = SOFTWARE + r"\Microsoft\Windows\CurrentVersion\Run"
LOCAL, ROAMING, LOG = Path(os.environ["LOCALAPPDATA"]) / ID, Path(os.environ["APPDATA"]) / ID, Path(tempfile.gettempdir()) / "gtprobe.log"
OPENED = LOG.with_name("gtprobe-opened.txt")        # 브라우저로 열려고 한 주소
NO_WINDOW = 0x08000000
TEXT = strings()
TITLES = [NAME]             # 상태창 창의 제목
IDLE = TEXT["idle"][0]
# 알림 영역 메뉴는 숨은 데스크톱에서 펼칠 수 없어, 시험용 사본에만 메뉴를 읽고 고르는 명령을 넣는다
PROBE = """
fn list_menu(items: Vec<tauri::menu::MenuItemKind<tauri::Wry>>, all: &mut Vec<(String, String, bool)>) {
    use tauri::menu::MenuItemKind::*;
    for item in items {
        let on = matches!(&item, Check(c) if c.is_checked().unwrap());
        let text = match &item { Check(i) => i.text(), MenuItem(i) => i.text(), Submenu(i) => i.text(), _ => continue }.unwrap();
        let id = if matches!(item, Submenu(_)) { String::new() } else { item.id().0.clone() };     // 하위 메뉴의 id는 만들 때마다 다르다
        all.push((id, text, on));
        if let Submenu(s) = item { list_menu(s.items().unwrap(), all) }
    }
}
#[tauri::command]
fn probe_menu(app: AppHandle) -> Vec<(String, String, bool)> {
    let mut all = vec![];
    list_menu(build_menu(&app, &loaded_settings(&app)).unwrap().0.items().unwrap(), &mut all);
    all
}
#[tauri::command]
fn probe_click(app: AppHandle, id: String) { on_menu(&app, &id) }
#[tauri::command]
fn probe_sleep(app: AppHandle, seconds: u64) { set_sleep(&app, 15, std::time::Duration::from_secs(seconds)) }
"""


def build():
    """앱 ID, 뮤텍스, 기록 파일 이름만 바꾼 사본을 빌드한다. 브라우저 등록과 전체 화면 판정(숨은 데스크톱에서는 늘 참)은 뺀다."""
    WORK.mkdir(parents=True, exist_ok=True)
    for d in ("src", "extension"):
        shutil.copytree(ROOT / d, WORK / d, dirs_exist_ok=True)
    tauri = WORK / "src-tauri"
    for d in ("src", "examples", "icons", "capabilities", "windows", "signed"):
        shutil.copytree(ROOT / "src-tauri" / d, tauri / d, dirs_exist_ok=True)
    for f in ("LICENSE", "THIRD-PARTY-LICENSES.txt"):
        shutil.copy2(ROOT / f, tauri.parent)
    for f in ("Cargo.toml", "Cargo.lock", "build.rs", "tauri.conf.json"):
        shutil.copy2(ROOT / "src-tauri" / f, tauri / f)

    def change(file, old, new, times=1):
        p = tauri / file
        s = p.read_text(encoding="utf-8")
        assert s.count(old) == times, f"{file}에서 시험용으로 바꿀 곳이 달라졌다: {old}"
        p.write_text(s.replace(old, new), encoding="utf-8", newline="\n")

    change("tauri.conf.json", f'"{REAL[0]}"', f'"{ID}"')
    change("tauri.conf.json", f'"publisher": "{OWNER}"', '"publisher": "gtprobe"')
    change("../extension/manifest.json", f"@{OWNER}.", "@gtprobe.")
    change("src/lib.rs", REAL[1], OLD)
    # 시험용은 디버그 빌드라 콘솔 프로그램이 된다. 설치 프로그램이 켜면 쓰는 사람의 화면에 터미널 창이 뜨므로, 배포용처럼 콘솔 없이 켠다.
    change("src/main.rs", 'not(debug_assertions), windows_subsystem = "windows"', 'all(), windows_subsystem = "windows"')
    change("src/lib.rs", r'r"Software\taskbar-status-test" } else { "Software" }', f'"" }} else {{ r"{SOFTWARE}" }}')
    change("src/log.rs", '"taskbar-status.log"', '"gtprobe.log"')
    # 쓰는 사람의 브라우저를 열지 않고, 열려던 주소만 적는다
    change("src/about.rs", "fn browse(url: &str) {", f'fn browse(url: &str) {{\n    if true {{ return std::fs::write(std::env::temp_dir().join("{OPENED.name}"), url).unwrap() }}')
    change("src/connect.rs", "arg: Option<&str>) -> bool {", f'arg: Option<&str>) -> bool {{\n    if true {{ return std::fs::write(std::env::temp_dir().join("{OPENED.name}"), format!("{{}}|{{}}", program.display(), arg.unwrap_or_default())).is_ok() }}')
    # 켜 둔 진짜 상태창의 브라우저 중계는 건드리지 않는다
    change("src/old.rs", "fn ours(exe: &str) -> bool {", f'fn ours(exe: &str) -> bool {{\n    if !exe.starts_with(r"{WORK}") {{ return false }}')
    # 진짜 색 설정 대신 시험용 자리를 읽고, 구형 작업 표시줄에서는 Windows 10인 것처럼 돈다
    change("src/theme.rs", r'r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"', f'r"{THEME}"')
    change("src/taskprog.rs", "let win10 = windows_10();", 'let win10 = windows_10() || std::env::var_os("GTPROBE_WIN10").is_some();')
    # 보이지 않는 데스크톱에는 마우스가 없다
    change("src/desk.rs", "(crate::menu_now(app), cursor())", "(crate::menu_now(app), Some(POINT { x: 300, y: 600 }))")
    change("src/desk.rs", "fn fullscreen_app_running() -> bool {", "fn fullscreen_app_running() -> bool {\n    if true { return false }")
    # 재생 중인 진짜 미디어는 보지도 멈추지도 않는다. 시험용 재생기만 본다.
    change("src/media.rs", "        .filter_map(|i| list.GetAt(i).ok())\n        .map(|s| (s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default(), s))\n",
           "        .filter_map(|i| list.GetAt(i).ok())\n        .map(|s| (s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default(), s))\n        .filter(|(app, _)| app.ends_with(\"player.exe\"))\n")
    # 미디어 기능이 없는 Windows(N 에디션)인 것처럼
    change("src/media.rs", "self.list = Manager::RequestAsync()", 'self.list = if std::env::var_os("GTPROBE_NO_MEDIA").is_some() { None } else { Manager::RequestAsync()')
    change("src/media.rs", "op.join()).ok();\n", "op.join()).ok() };\n")
    change("src/lib.rs", "connect::connect_icon, connect::connect_open]", "connect::connect_icon, connect::connect_open, probe_menu, probe_click, probe_sleep]")
    change("src/lib.rs", "#[cfg(test)]\nmod tests {", PROBE + "\n#[cfg(test)]\nmod tests {")
    # 새 버전은 GitHub 대신 시험이 연 서버(Site)에서 찾고, 서버가 없으면 찾지 않는다
    change("src/update.rs", "const FIRST: Duration = Duration::from_secs(60);", 'const FIRST: Duration = Duration::from_secs(1);\nfn site() -> Option<String> { std::env::var("GTPROBE_SITE").ok() }')
    change("src/update.rs", "pub fn start(app: AppHandle) {", "pub fn start(app: AppHandle) {\n    if site().is_none() { return }")
    change("src/update.rs", "fn api() -> String {", 'fn api() -> String {\n    if let Some(s) = site() { return format!("{s}/list") }')
    change("src/update.rs", "fn files() -> String {", 'fn files() -> String {\n    if let Some(s) = site() { return format!("{s}/files/") }')
    left = [f.name for f in [*(tauri / "src").glob("*.rs"), tauri / "tauri.conf.json"] if any(id in f.read_text(encoding="utf-8") for id in REAL)]
    assert not left, left
    exe, env = cargo(WORK / "target")
    env |= {"CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_INCREMENTAL": "0"}       # 디스크를 덜 쓴다
    r = subprocess.run([exe, "build", "--features", "tauri/custom-protocol", "--bins", "--examples"], cwd=tauri, env=env, creationflags=NO_WINDOW,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if r.returncode:
        sys.exit("시험용 앱을 빌드하지 못했습니다.\n" + r.stdout.decode("utf-8", "replace")[-3000:])
    return WORK / "target/debug/taskbar-status.exe"


# ---------- 숨은 데스크톱 ----------
u, k = C.WinDLL("user32", use_last_error=True), C.WinDLL("kernel32", use_last_error=True)
PROC = C.WINFUNCTYPE(C.c_ssize_t, W.HWND, W.UINT, W.WPARAM, W.LPARAM)
EACH = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
u.CreateDesktopW.restype = C.c_void_p
u.CreateDesktopW.argtypes = [W.LPCWSTR, C.c_void_p, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]
u.SetThreadDesktop.argtypes = [C.c_void_p]
u.EnumDesktopWindows.argtypes = [C.c_void_p, EACH, W.LPARAM]
u.EnumChildWindows.argtypes = [W.HWND, EACH, W.LPARAM]
u.DefWindowProcW.restype, u.DefWindowProcW.argtypes = C.c_ssize_t, [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
u.CreateWindowExW.restype = W.HWND
u.CreateWindowExW.argtypes = [W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD] + [C.c_int] * 4 + [W.HWND, W.HANDLE, W.HANDLE, C.c_void_p]
u.SetWindowPos.argtypes = [W.HWND, W.HWND] + [C.c_int] * 4 + [W.UINT]
u.GetParent.restype, u.GetParent.argtypes = W.HWND, [W.HWND]
u.DestroyWindow.argtypes = u.IsWindowVisible.argtypes = u.GetDpiForWindow.argtypes = [W.HWND]
u.SetLayeredWindowAttributes.argtypes = [W.HWND, W.DWORD, W.BYTE, W.DWORD]
u.OpenDesktopW.restype, u.OpenDesktopW.argtypes = C.c_void_p, [W.LPCWSTR, W.DWORD, W.BOOL, W.DWORD]
u.SetWindowRgn.argtypes = [W.HWND, W.HANDLE, W.BOOL]
u.GetClassInfoW.argtypes = [W.HINSTANCE, W.LPCWSTR, C.c_void_p]
u.SendMessageW.restype, u.SendMessageW.argtypes = C.c_ssize_t, [W.HWND, W.UINT, W.WPARAM, C.c_void_p]


class WNDCLASS(C.Structure):
    _fields_ = [("style", W.UINT), ("proc", PROC), ("a", C.c_int), ("b", C.c_int), ("inst", W.HINSTANCE), ("icon", W.HANDLE),
                ("cursor", W.HANDLE), ("brush", W.HANDLE), ("menu", W.LPCWSTR), ("name", W.LPCWSTR)]


class STARTUP(C.Structure):
    _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desk", W.LPWSTR), ("title", W.LPWSTR)] + [(f"d{i}", W.DWORD) for i in range(8)] + \
               [("show", W.WORD), ("cb2", W.WORD), ("r2", C.c_void_p), ("h1", W.HANDLE), ("h2", W.HANDLE), ("h3", W.HANDLE)]


class PROCESS(C.Structure):
    _fields_ = [("p", W.HANDLE), ("t", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]


class TBBUTTON(C.Structure):
    _fields_ = [("image", C.c_int), ("id", C.c_int), ("state", C.c_ubyte), ("style", C.c_ubyte), ("pad", C.c_ubyte * 6), ("data", C.c_void_p), ("text", C.c_void_p)]


class TBBUTTONINFO(C.Structure):
    _fields_ = [("cb", W.UINT), ("mask", W.DWORD), ("id", C.c_int), ("image", C.c_int), ("state", C.c_ubyte), ("style", C.c_ubyte), ("cx", W.WORD),
                ("data", C.c_void_p), ("text", C.c_void_p), ("n", C.c_int)]


class COPYDATA(C.Structure):
    _fields_ = [("kind", C.c_void_p), ("size", W.DWORD), ("data", C.c_void_p)]

    def fields(self):
        return self.kind, self.size, self.data


def rect(h):
    r = W.RECT()
    u.GetWindowRect(W.HWND(h), C.byref(r))
    return r.left, r.top, r.right, r.bottom


def seen(h):
    """창에서 보이는 부분. 작업 표시줄에 붙은 상태창 창은 작업 표시줄만큼 넓고, 상태창 부분만 남기고 잘려 있다."""
    l, t, r, b = rect(h)
    box = W.RECT()
    if u.GetWindowRgnBox(W.HWND(h), C.byref(box)) > 1:
        # 둥근 모양은 끝이 1픽셀 모자라게 나온다
        return l + box.left, t, min(r, l + box.right), b
    return l, t, r, b


class Desktop:
    """가짜 작업 표시줄이 있는 보이지 않는 데스크톱"""
    def __init__(self):
        u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
        self.name = f"gtprobe-{os.getpid()}"
        self.handle = u.CreateDesktopW(self.name, None, None, 0, 0x10000000, None)
        assert self.handle, C.get_last_error()
        self.size = u.GetSystemMetrics(0), u.GetSystemMetrics(1)
        self.jobs, self.bar, self.tray, self.list = queue.Queue(), None, None, None
        self.takes_icons, self.icons = False, []       # 알림 영역 아이콘을 받아 주는지, 받은 요청 (할 일, 받아 줬는지)
        self.proc = PROC(self.answer)
        threading.Thread(target=self.run, daemon=True).start()

    def run(self):
        assert u.SetThreadDesktop(self.handle), C.get_last_error()
        for n in ("Shell_TrayWnd", "TrayNotifyWnd", "Windows.UI.Composition.DesktopWindowContentBridge"):
            u.RegisterClassW(C.byref(WNDCLASS(proc=self.proc, name=n)))
        self.serve()

    def answer(self, h, msg, w, l):
        """Windows는 알림 영역 아이콘을 넣고 빼는 요청(Shell_NotifyIcon)을 작업 표시줄에 WM_COPYDATA로 보낸다. 앞의 두 수는 표시와 할 일(0 넣기, 1 바꾸기, 2 빼기)."""
        if msg == 0x4A and h == self.bar:
            kind, size, data = C.cast(l, C.POINTER(COPYDATA)).contents.fields()
            if kind == 1 and size >= 8:
                what = C.cast(data, C.POINTER(W.DWORD))[1]
                # 넣은 적이 없는 아이콘을 바꾸거나 빼려 하면 진짜처럼 거절한다
                took = self.takes_icons and (what == 0 or (0, True) in self.icons)
                self.icons.append((what, took))
                return int(took)
        return u.DefWindowProcW(h, msg, w, l)

    def serve(self):
        msg = W.MSG()
        while True:
            while u.PeekMessageW(C.byref(msg), None, 0, 0, 1):
                u.DispatchMessageW(C.byref(msg))
            u.MsgWaitForMultipleObjects(0, None, False, 5, 0x4FF)       # 다른 프로세스가 물으면 곧바로 답한다. 진짜 탐색기처럼.
            try:
                work, answer = self.jobs.get_nowait()
                answer.put(work())
            except queue.Empty:
                pass

    def do(self, work):
        """창은 만든 스레드에서만 없앨 수 있어 그 스레드에 맡긴다"""
        answer = queue.Queue()
        self.jobs.put((work, answer))
        return answer.get(timeout=10)

    def taskbar(self, height=96, tray=700):
        def make():
            w, h = self.size
            bar = u.CreateWindowExW(0x88, "Shell_TrayWnd", "", 0x90000000, 0, h - height, w, height, None, None, None, None)
            xaml = u.CreateWindowExW(0, "Windows.UI.Composition.DesktopWindowContentBridge", "", 0x50000000, 0, 0, w, height, bar, None, None, None)
            return bar, u.CreateWindowExW(0, "TrayNotifyWnd", "", 0x50000000, w - tray, 0, tray, height, bar, None, None, None), xaml
        self.bar, self.tray, self.xaml = self.do(make)
        self.buttons = []

    def classic(self):
        """Windows 10까지의 작업 표시줄(시작 버튼 자리 100, 알림 영역 374). 앱 버튼은 창 안에 그려진 도구 모음이고, 목록은 버튼이 적어도 알림 영역까지 이어진다."""
        def make():
            (w, h), height = self.size, 96
            bar = u.CreateWindowExW(0x88, "Shell_TrayWnd", "", 0x90000000, 0, h - height, w, height, None, None, None, None)
            left, right = (round(v * u.GetDpiForWindow(bar) / 96) for v in (100, 374))
            at, wide, inner = left, w - right - left, bar
            for name in ("ReBarWindow32", "MSTaskSwWClass"):
                u.RegisterClassW(C.byref(WNDCLASS(proc=self.proc, name=name)))
                inner, at = u.CreateWindowExW(0, name, "", 0x50000000, at, 0, wide, height, inner, None, None, None), 0
            return bar, u.CreateWindowExW(0, "TrayNotifyWnd", "", 0x50000000, w - right, 0, right, height, bar, None, None, None), (inner, left, wide, height)
        self.bar, self.tray, at = self.do(make)
        self.list = TaskList(self, *at)

    def apps(self, *spans):
        """작업 표시줄에 그려진 앱 버튼들 (왼쪽 끝, 오른쪽 끝). 진짜처럼 접근성 정보로만 알 수 있다."""
        if self.list:
            return self.list.show(spans)
        def make():
            # 진짜 버튼은 창이 아니라서 여닫을 때 창이 없어지지 않는다. 있던 것을 옮기고 숨긴다.
            height = rect(self.bar)[3] - rect(self.bar)[1]
            while len(self.buttons) < len(spans):
                self.buttons.append(u.CreateWindowExW(0, "Button", "", 0x40000000, 0, 0, 1, height, self.xaml, None, None, None))
            for b in self.buttons[len(spans):]:
                u.ShowWindow(b, 0)
            for b, (l, r) in zip(self.buttons, spans):
                u.SetWindowPos(b, None, l, 0, r - l, height, 0x54)
        self.do(make)

    def no_taskbar(self):
        if self.bar:
            self.do(lambda: u.DestroyWindow(self.bar))
        self.bar = self.list = None

    def windows(self, titles=TITLES):
        """이 데스크톱에 있는 상태창 창 (작업 표시줄에 붙은 것까지)"""
        def look():
            found = []
            def each(h, _):
                text, kind = C.create_unicode_buffer(64), C.create_unicode_buffer(64)
                u.InternalGetWindowText(W.HWND(h), text, 64)
                u.GetClassNameW(W.HWND(h), kind, 64)
                if text.value in titles and kind.value == "Tauri Window":     # 안쪽의 웹 화면 창도 제목이 같다
                    found.append(h)
                return True
            u.EnumDesktopWindows(self.handle, EACH(each), 0)
            if self.bar:
                u.EnumChildWindows(self.bar, EACH(each), 0)
            return found
        return self.do(look)


class TaskList:
    """Windows 10 작업 표시줄의 앱 버튼 목록. 창 하나 안에 버튼들을 그리는 진짜 도구 모음(ToolbarWindow32)이라 접근성 정보도 Windows가 만든다.
    여러 창을 묶은 버튼처럼 눌러서 펼치는 버튼은 접근성에서 종류가 Button이 아니다. 혼자 멈춰 볼 수 있게 스레드를 따로 쓴다."""
    STYLES = (0x80, 0x00, 0x08)        # 펼치는 버튼, 보통 버튼, 화살표가 붙은 버튼

    def __init__(self, desk, parent, left, width, height):
        self.left, self.count = left, 0
        self.work = Desktop.__new__(Desktop)
        self.work.handle, self.work.jobs, self.work.proc = desk.handle, queue.Queue(), desk.proc
        threading.Thread(target=self.work.run, daemon=True).start()

        def make():
            C.WinDLL("comctl32").InitCommonControls()
            kind = WNDCLASS()
            assert u.GetClassInfoW(None, "ToolbarWindow32", C.byref(kind)), C.get_last_error()
            kind.name, kind.inst, kind.style = "MSTaskListWClass", None, kind.style & ~0x4000
            u.RegisterClassW(C.byref(kind))
            h = u.CreateWindowExW(0, "MSTaskListWClass", "실행 중인 응용 프로그램", 0x5000184C, 0, 0, width, height, parent, None, None, None)
            u.SendMessageW(h, 0x41E, C.sizeof(TBBUTTON), None)
            return h
        self.h = self.work.do(make)

    def show(self, spans):
        """왼쪽 끝부터 이어 붙은 버튼들"""
        spans = [(l - self.left, r - self.left) for l, r in spans]
        assert not spans or spans[0][0] == 0 and all(a[1] == b[0] for a, b in zip(spans, spans[1:])), spans

        def make():
            while self.count > len(spans):
                self.count -= 1
                assert u.SendMessageW(self.h, 0x416, self.count, None)
            while self.count < len(spans):
                assert u.SendMessageW(self.h, 0x444, 1, C.byref(TBBUTTON(image=-2, id=self.count, state=4, style=self.STYLES[self.count % 3])))
                self.count += 1
            for i, (l, r) in enumerate(spans):
                u.SendMessageW(self.h, 0x440, i, C.byref(TBBUTTONINFO(cb=C.sizeof(TBBUTTONINFO), mask=0x40, cx=r - l)))
            box = W.RECT()
            for i, (l, r) in enumerate(spans):
                assert u.SendMessageW(self.h, 0x41D, i, C.byref(box)) and (box.left, box.right) == (l, r), (i, (l, r), (box.left, box.right))
        self.work.do(make)

    def hang(self):
        """돌려준 것을 set()할 때까지 아무 물음에도 대답하지 않는다"""
        go = threading.Event()
        self.work.jobs.put((lambda: go.wait(20), queue.Queue()))
        return go


class Guest:
    """작업 표시줄에 자기 창을 띄우는 다른 프로그램. 진짜처럼 다른 프로세스가 만든다."""
    def __init__(self, desk, kind, left, right):
        self.p = subprocess.Popen([sys.executable, __file__, "--guest", desk.name, str(desk.bar), kind], stdin=subprocess.PIPE, stdout=subprocess.PIPE, creationflags=NO_WINDOW, text=True)
        self.move(left, right)

    def move(self, left, right):
        self.p.stdin.write(f"{left} {right}\n")
        self.p.stdin.flush()
        self.h = int(self.p.stdout.readline())
        self.span = left, right

    def close(self):
        self.p.kill()
        self.p.wait()


def guest(name, bar, kind):
    """Guest의 프로세스. child: 작업 표시줄의 자식(Argus, TrafficMonitor), top: 위에 떠 있는 창, cut: 작업 표시줄만 한 창을 필요한 만큼만 남기고 자른 것(FluentFlyout),
    app: 작업 표시줄에 버튼이 생기는 보통 앱 창"""
    u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
    assert u.SetThreadDesktop(u.OpenDesktopW(name, 0, False, 0x10000000)), C.get_last_error()
    d = Desktop.__new__(Desktop)
    d.jobs, d.proc = queue.Queue(), PROC(lambda *a: u.DefWindowProcW(*a))
    u.RegisterClassW(C.byref(WNDCLASS(proc=d.proc, name="SomeWidget")))
    l, t, r, b = rect(bar)
    ex = {"app": 0, "top": 0x080800A8}.get(kind, 0x08080088)
    h = u.CreateWindowExW(ex, "SomeWidget", "", 0x80000000, l, t, 10, b - t, None, None, None, None)
    if ex:
        u.SetLayeredWindowAttributes(h, 0, 200, 2)
    if kind in ("child", "cut"):
        u.SetWindowLongW(W.HWND(h), -16, 0x40000000)
        u.SetParent(W.HWND(h), W.HWND(bar))

    def place(left, right):
        _, t, r, b = rect(bar)
        if kind == "cut":
            u.SetWindowRgn(h, C.WinDLL("gdi32").CreateRectRgn(left, 10, right, b - t - 10), True)
            left, right = 0, r
        u.SetWindowPos(h, None, left, {"top": t, "app": 100}.get(kind, 0), right - left, b - t, 0x50)

    def listen():
        for line in sys.stdin:
            d.do(lambda: place(*map(int, line.split())))
            print(h, flush=True)
        os._exit(0)
    threading.Thread(target=listen, daemon=True).start()
    d.serve()


def until(ok, what, timeout=20):
    end = time.time() + timeout
    while True:
        r = ok()
        if r:
            return r
        assert time.time() < end, f"{timeout}초 안에 되지 않음: {what}"
        time.sleep(.05)


def clean():
    """시험용 앱이 PC에 남기는 것을 모두 지운다"""
    for d in (top.with_name(id) for top in (LOCAL, ROAMING) for id in (ID, OLD, EARLY, FORK)):
        assert d.name.startswith("com.example.gt")
        shutil.rmtree(d, ignore_errors=True)
    LOG.unlink(missing_ok=True)
    OPENED.unlink(missing_ok=True)
    forget(SOFTWARE)


def forget(key):
    """시험용 레지스트리 자리를 통째로 지운다"""
    assert key.startswith(rf"Software\{ID}")
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as h:
            inner = [winreg.EnumKey(h, i) for i in range(winreg.QueryInfoKey(h)[0])]
    except FileNotFoundError:
        return
    for name in inner:
        forget(key + "\\" + name)
    winreg.DeleteKey(winreg.HKEY_CURRENT_USER, key)


def values(key):
    """레지스트리 자리에 있는 값들"""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as h:
            return {name: value for name, value, _ in (winreg.EnumValue(h, i) for i in range(winreg.QueryInfoKey(h)[1]))}
    except FileNotFoundError:
        return {}


class App:
    env = {}            # 켤 때 더 넣을 환경 변수

    def __init__(self, exe, desk, settings=None, taskbar=True, before=None, env={}):
        """before: 켜기 직전에 할 일"""
        self.env = env
        clean()
        ROAMING.mkdir(parents=True)
        (ROAMING / "settings.json").write_text(settings if isinstance(settings, str) else json.dumps({"lang": "ko", **(settings or {})}), encoding="utf-8")
        self.exe, self.desk = exe, desk
        if taskbar and not desk.bar:
            desk.taskbar()
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        if before:
            before()
        self.process = self.launch()

    def launch(self, *args, exe=None):
        env = dict(os.environ, **self.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={self.port} --mute-audio --remote-allow-origins=*")
        si, pi = STARTUP(cb=C.sizeof(STARTUP), desk=self.desk.name), PROCESS()
        block = C.create_unicode_buffer("\0".join(f"{a}={b}" for a, b in env.items()) + "\0\0")
        line = C.create_unicode_buffer(subprocess.list2cmdline([str(exe or self.exe), *args]))
        assert k.CreateProcessW(None, line, None, None, False, NO_WINDOW | 0x400, block, None, C.byref(si), C.byref(pi)), C.get_last_error()
        return pi

    def pids(self):
        out = subprocess.run(["tasklist", "/FO", "CSV", "/NH", "/FI", f"IMAGENAME eq {self.exe.name}"], capture_output=True, creationflags=NO_WINDOW).stdout.decode("cp949", "replace")
        mine = []
        for line in out.splitlines():
            if not line.startswith('"'):
                continue
            pid = int(line.split('","')[1])
            h = k.OpenProcess(0x1000, False, pid)
            path, n = C.create_unicode_buffer(1024), W.DWORD(1024)
            if h and k.QueryFullProcessImageNameW(W.HANDLE(h), 0, path, C.byref(n)) and Path(path.value) == self.exe:
                mine.append(pid)
            k.CloseHandle(W.HANDLE(h))
        return mine

    def left(self, process, seconds=15):
        """켠 프로세스가 끝나면서 남긴 값"""
        assert k.WaitForSingleObject(process.p, seconds * 1000) == 0, f"{seconds}초 안에 끝나지 않음"
        code = W.DWORD()
        k.GetExitCodeProcess(process.p, C.byref(code))
        return code.value

    def pill(self, shown=True):
        """상태창 창. 떠 있고 보이는 것이 하나일 때까지 기다린다"""
        def look():
            w = [h for h in self.desk.windows() if bool(u.IsWindowVisible(h)) == shown]
            return w if len(w) == 1 else None
        return until(look, "상태창이 " + ("보임" if shown else "숨음"))[0]

    def ev(self, js, window="pill"):
        """상태창 화면(또는 다른 창의 화면)에서 js를 계산한다"""
        for p in json.load(urllib.request.urlopen(f"http://127.0.0.1:{self.port}/json", timeout=3)):
            if p["type"] != "page":
                continue
            s = Socket(self.port, "/" + p["webSocketDebuggerUrl"].split("/", 3)[3])
            src = f"async () => window.__TAURI__?.webviewWindow.getCurrentWebviewWindow().label === '{window}' ? [{js}] : null"
            s.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": f"{RUN}({json.dumps(src)}, null)", "awaitPromise": True, "returnByValue": True}}))
            r = s.recv(10)["result"]
            assert "exceptionDetails" not in r, r
            v = r["result"].get("value")
            if v and json.loads(v):
                return json.loads(v)[0]
        raise Error(f"{window} 화면을 찾지 못함")

    def look(self, js, window="pill"):
        """ev와 같지만, 앱이 아직 켜지는 중이면 None"""
        try:
            return self.ev(js, window)
        except (OSError, Error, TypeError, ValueError):
            return None

    def shows(self, text, timeout=20):
        shown = "getComputedStyle(document.querySelector('#pill')).opacity === '1' ? document.querySelector('#pill').innerText : ''"
        until(lambda: text in (self.look(shown) or ""), f"화면에 '{text}'", timeout)

    def close(self):
        for pid in self.pids():
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(pid)], capture_output=True, creationflags=NO_WINDOW)
        until(lambda: not self.pids(), "앱이 꺼짐")


def beside_tray(app):
    """상태창이 트레이 바로 왼쪽, 작업 표시줄 안에 있다"""
    def look():
        found = app.desk.windows()
        if len(found) != 1 or u.GetParent(found[0]) != app.desk.bar:
            return False
        (l, t, r, b), bar, tray = seen(found[0]), rect(app.desk.bar), rect(app.desk.tray)
        return 0 <= tray[0] - r <= 40 and bar[1] <= t and b <= bar[3] and r - l > 200
    until(look, "트레이 왼쪽에 붙음")


def test_sits_beside_the_tray(app):
    app = app()
    app.pill()
    beside_tray(app)
    app.shows(IDLE)
    # 작업 표시줄의 두께와 트레이 너비가 바뀌어도(배율, 아이콘 수) 따라간다
    w, h = app.desk.size
    for height, tray in ((60, 500), (120, 1100), (96, 700)):
        app.desk.do(lambda: (u.SetWindowPos(app.desk.bar, None, 0, h - height, w, height, 0x14), u.SetWindowPos(app.desk.tray, None, w - tray, 0, tray, height, 0x14)))
        beside_tray(app)
    # 자동 숨김: 작업 표시줄이 내려가면 같이 내려간다
    app.desk.do(lambda: u.SetWindowPos(app.desk.bar, None, 0, h - 2, 0, 0, 0x15))
    assert rect(app.pill())[1] >= h - 2


class Row:
    """작업 표시줄에서 상태창이 있는 자리를 지켜본다. 좌표는 작업 표시줄 왼쪽 끝부터."""
    def __init__(self, app):
        self.app, self.desk = app, app.desk

    def at(self):
        """상태창의 (왼쪽 끝, 오른쪽 끝). 작업 표시줄에 붙어 있지 않으면 None"""
        found = self.desk.windows()
        if len(found) != 1 or not u.IsWindowVisible(found[0]) or u.GetParent(found[0]) != self.desk.bar:
            return None
        l, _, r, _ = seen(found[0])
        return l, r

    def settled(self, want, what, timeout=8):
        """자리가 want(왼쪽 끝, 오른쪽 끝)를 만족한 뒤, 이어서 한동안 그대로인지"""
        # 미끄러지는 동안에는 창이 지나온 자리까지 보이므로, 다 움직일 때까지 기다린다
        until(lambda: (at := self.at()) and want(*at) and (time.sleep(.15) or self.at() == at), f"{what} (지금 {self.at()})", timeout)
        at, end = self.at(), time.time() + 1
        while time.time() < end:
            assert self.at() == at, f"{what}: 자리가 흔들림 {at} -> {self.at()}"
            time.sleep(.02)
        return at


# 화면이 상태창을 그린 자리 (작업 표시줄 왼쪽 끝부터, 픽셀)
DRAWN = "(r => [r.left, r.right].map(v => Math.round(v * devicePixelRatio)))(document.querySelector('#pill').getBoundingClientRect())"


def css(desk, v):
    return round(v * u.GetDpiForWindow(desk.bar) / 96)


def fill(desk, left, right):
    """left부터 right까지 앱 버튼으로 채운다"""
    one = css(desk, 44)
    desk.apps(*[(x, min(x + one, right)) for x in range(left, right, one)])


def crowded(desk):
    """붐비는 작업 표시줄(3840x2160, 200%): 앱 버튼이 오른쪽까지 차 있고, Argus가 알림 영역 바로 왼쪽에 있다.
    알림 영역·Argus·앱 버튼 끝의 자리를 오른쪽 끝부터의 거리로 옮긴다."""
    w, px = desk.size[0], lambda v: desk.size[0] - css(desk, v)
    desk.do(lambda: u.SetWindowPos(desk.tray, None, px(374), 0, css(desk, 374), 96, 0x14))
    end = px(721)
    fill(desk, 0, end)
    return end, (px(517.5), px(378)), px(374)


def test_makes_room_for_argus(app):
    """상태창이 떠 있는데 Argus의 작업 표시줄 모니터를 켠다. 그다음 껐다 켜기, 폭 바뀜, 반대 순서."""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    buttons, argus, tray = crowded(desk)
    app = app()
    row = Row(app)
    home = row.settled(lambda l, r: 0 <= tray - r <= css(desk, 20), "처음에는 알림 영역 옆")
    assert home[1] - home[0] == css(desk, 280)
    other = Guest(desk, "child", *argus)
    try:
        # 온전한 폭은 들어가지 않으니, 앱 버튼과 Argus 사이에 좁은 상태창으로
        clear = lambda l, r: buttons <= l and r <= other.span[0]
        aside = row.settled(clear, "앱 버튼과 Argus 사이")
        assert css(desk, 132) <= aside[1] - aside[0] < css(desk, 280)
        until(lambda: app.ev(DRAWN) == list(aside), "화면도 좁아짐", 5)
        # Argus의 폭이 조금 바뀌면 그만큼만 따라가고, 줄었다 늘었다 해도 겹치지 않는다
        for wide in (14, 0, 14, 0, 6):
            other.move(argus[0] - css(desk, wide), argus[1])
            end = time.time() + 1
            until(lambda: clear(*row.at()), "넓어진 Argus에서 비킴", 2)
            while time.time() < end:
                assert clear(*row.at()), (row.at(), other.span)
                time.sleep(.02)
    finally:
        other.close()
    # 끄면 원래 자리로, 원래 크기로
    assert row.settled(lambda l, r: (l, r) == home, "Argus를 끄면 제자리") == home
    # 반대 순서: Argus가 먼저 떠 있다
    app.close()
    other = Guest(desk, "child", *argus)
    try:
        app.process = app.launch()
        seen = []
        until(lambda: (at := row.at()) and (seen.append(at) or True), "상태창이 뜸")
        end = time.time() + 2
        while time.time() < end:
            seen.append(row.at())
            time.sleep(.02)
        assert all(at and clear(*at) for at in seen), f"켜질 때 겹쳤다가 비켰다: {set(seen)}"
    finally:
        other.close()


def test_makes_room_for_every_kind_of_window(app):
    """작업 표시줄에 붙은 창, 위에 떠 있는 창, 잘라 낸 창이 어디에 있든 비킨다. 둘 이상이면 모두 피한다."""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    _, _, tray = crowded(desk)
    fill(desk, 0, css(desk, 300))
    app = app()
    row = Row(app)
    home = row.settled(lambda l, r: 0 <= tray - r <= css(desk, 20), "처음 자리")
    here = (tray - css(desk, 220), tray - css(desk, 100))       # 상태창 자리 한가운데
    guests = []
    try:
        for kind in ("child", "top", "cut"):
            guests.append(Guest(desk, kind, *here))
            left = here[0]
            row.settled(lambda l, r: r <= left and r - l == css(desk, 280), f"{kind}: 왼쪽으로 비킴")
            guests.pop().close()
            row.settled(lambda l, r: (l, r) == home, f"{kind}: 없어지면 제자리")
        guests.append(Guest(desk, "child", *here))
        guests.append(Guest(desk, "top", here[0] - css(desk, 200), here[0] - css(desk, 150)))
        row.settled(lambda l, r: r <= here[0] - css(desk, 200), "둘 다 피함")
        # 하나가 다른 하나를 피하며 따라오는 프로그램이어도 겹치지 않는 자리에서 멈춘다
        guests[1].move(row.at()[0] + css(desk, 20), row.at()[0] + css(desk, 70))
        row.settled(lambda l, r: all(r <= g.span[0] or l >= g.span[1] for g in guests), "따라온 창에서 비킴")
    finally:
        for g in guests:
            g.close()


def test_app_buttons_push_the_pill(app):
    """앱을 많이 열어 버튼이 상태창 자리까지 오면 비키고, 닫으면 돌아온다"""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    _, _, tray = crowded(desk)
    app = app()
    row = Row(app)
    home = row.settled(lambda l, r: 0 <= tray - r <= css(desk, 20), "처음 자리")
    fill(desk, css(desk, 300), home[0] + css(desk, 60))        # 가운데 정렬: 왼쪽 300이 비어 있다
    row.settled(lambda l, r: r <= css(desk, 300) and r - l == css(desk, 280) or l >= home[0] + css(desk, 60), "버튼과 겹치지 않는 자리")
    # 어디에도 자리가 없으면 작업 표시줄 바로 위에 떠서, 겹치지도 사라지지도 않는다
    fill(desk, 0, tray)
    def above():
        found = [h for h in desk.windows() if u.IsWindowVisible(h)]
        return len(found) == 1 and u.GetParent(found[0]) != desk.bar and rect(found[0])[3] <= rect(desk.bar)[1]
    try:
        until(above, "작업 표시줄 위에 뜸", 8)
    except AssertionError:
        raise AssertionError(f"작업 표시줄 위에 뜨지 않음: {[(bool(u.IsWindowVisible(h)), u.GetParent(h) == desk.bar, rect(h)) for h in desk.windows()]}")
    until(lambda: app.ev("document.querySelector('#pill').classList.contains('floating')"), "비치지 않게 그림", 5)
    fill(desk, 0, css(desk, 300))
    row.settled(lambda l, r: (l, r) == home, "자리가 나면 제자리")
    until(lambda: not app.ev("document.querySelector('#pill').classList.contains('floating')"), "원래 모습", 5)


def windows_10(test):
    """Windows 10인 것처럼 도는 앱과 Windows 10의 작업 표시줄에서 시험한다"""
    def run(app):
        desk = app.desk
        desk.no_taskbar()
        desk.classic()
        os.environ["GTPROBE_WIN10"] = "1"
        try:
            test(app)
        finally:
            del os.environ["GTPROBE_WIN10"]
    run.__name__ = test.__name__
    return run


@windows_10
def test_classic_buttons_of_any_kind(app):
    """Windows 10: 접근성에서 무엇이라고 부르든, 앱 버튼이 상태창 자리까지 오면 비키고 닫으면 돌아온다"""
    desk = app.desk
    first, tray = desk.list.left, rect(desk.tray)[0]
    desk.apps((first, first + css(desk, 160)))
    app = app()
    row = Row(app)
    home = row.settled(lambda l, r: 0 <= tray - r <= css(desk, 20) and r - l == css(desk, 280), "처음 자리")
    # 작업 표시줄이 거의 찰 때까지 버튼이 늘어난다. 마지막 버튼의 종류를 바꿔 가며 본다.
    for last in (100, 120, 140):
        end = home[0] + css(desk, last)
        cuts = [first + (end - first) * i // (6 + last // 20 % 3) for i in range(7 + last // 20 % 3)]
        desk.apps(*zip(cuts, cuts[1:]))
        row.settled(lambda l, r: end <= l and r <= tray, f"버튼({end}까지)과 알림 영역 사이")
    # 모두 닫으면(버튼이 하나도 없으면) 온전한 크기로 돌아온다
    desk.apps()
    row.settled(lambda l, r: (l, r) == home, "다 닫으면 제자리")


@windows_10
def test_classic_buttons_not_read_yet(app):
    """Windows 10: 켰을 때 탐색기가 바빠 앱 버튼을 읽지 못하면, 버튼이 없는 줄 알고 그 위에 뜨지 않는다"""
    desk = app.desk
    first, tray = desk.list.left, rect(desk.tray)[0]
    end = tray - css(desk, 200)
    cuts = [first + (end - first) * i // 9 for i in range(10)]
    desk.apps(*zip(cuts, cuts[1:]))
    answer = desk.list.hang()
    app = app()
    row, places = Row(app), set()
    try:
        until(desk.windows, "앱이 켜짐")
        def watch(seconds):
            stop = time.time() + seconds
            while time.time() < stop:
                places.add(row.at())
                time.sleep(.01)
        watch(1.6)          # 첫 물음은 1초 뒤에 실패한다
    finally:
        answer.set()
    until(row.at, "상태창이 뜸", 3)
    watch(1.5)
    places.discard(None)
    assert places and all(end <= l and r <= tray for l, r in places), f"버튼은 {end}까지인데 {places}"


def test_text_follows_the_taskbar_color(app):
    """밝은 앱 + 어두운 작업 표시줄(또는 그 반대)에서도 글자가 보이고, Windows의 색 설정을 바꾸면 다시 켜지 않아도 따라 바뀐다"""
    def mode(light):
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, THEME) as key:
            winreg.SetValueEx(key, "SystemUsesLightTheme", 0, winreg.REG_DWORD, light)
    ink = "[...getComputedStyle(document.querySelector('#idle')).color.matchAll(/[\\d.]+/g)].slice(0, 3).reduce((a, m) => a + +m[0], 0) / 3"
    try:
        winreg.CreateKey(winreg.HKEY_CURRENT_USER, THEME).Close()      # 값이 없으면(1903 이전) 어두운 작업 표시줄
        app = app()
        app.shows(IDLE)
        assert app.ev(ink) > 200, "값이 없을 때"
        for light in (1, 0, 1):
            mode(light)
            until(lambda: (app.ev(ink) < 60) == bool(light), f"작업 표시줄이 {'밝아' if light else '어두워'}짐", 3)
        # 앱을 다시 켜면 처음부터 그 색
        app.close()
        mode(0)
        app.process = app.launch()
        app.shows(IDLE)
        assert app.ev(ink) > 200, "어두운 작업 표시줄에서 켰을 때"
    finally:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, THEME)


# 화면이 매 프레임 상태창을 그린 자리: [시각(ms), 왼쪽 끝, 오른쪽 끝, 프레임 시각]
FILM = """(() => { window.film = []; const pill = document.querySelector('#pill'), end = performance.now() + 1100;
  const f = now => { const r = pill.getBoundingClientRect(), d = devicePixelRatio;
    film.push([performance.timeOrigin + performance.now(), Math.round(r.left * d), Math.round(r.right * d), now]); if (now < end) requestAnimationFrame(f); };
  requestAnimationFrame(f); return 1 })()"""


def test_slides_quickly_and_smoothly(app):
    """둘레가 바뀌면 0.2초쯤 안에 움직이기 시작하고, 창은 가만히 둔 채 상태창만 매 프레임 미끄러진다. 그리는 자리가 창 밖으로 잘리지 않는다."""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    buttons, argus, tray = crowded(desk)
    app = app()
    row = Row(app)
    app.shows(IDLE)
    home = row.settled(lambda l, r: 0 <= tray - r <= css(desk, 20), "처음 자리")
    window = desk.windows()[0]
    whole = rect(window)
    assert whole[0] == rect(desk.bar)[0] and whole[2] == rect(desk.bar)[2], "창은 작업 표시줄만큼 넓다"
    # 창에서 상태창이 없는 부분은 비어 있다: 그 자리를 누르면 작업 표시줄이 받는다
    under = lambda x: desk.do(lambda: u.GetAncestor(W.HWND(u.WindowFromPoint(W.POINT(x, whole[1] + css(desk, 20)))), 1) == desk.bar)
    pill_at = lambda x: desk.do(lambda: u.GetParent(W.HWND(u.WindowFromPoint(W.POINT(x, whole[1] + css(desk, 20))))) == window or u.IsChild(W.HWND(window), W.HWND(u.WindowFromPoint(W.POINT(x, whole[1] + css(desk, 20))))))
    assert pill_at(sum(home) // 2) and not any(pill_at(x) for x in (css(desk, 50), home[0] - 20, home[1] + 20, whole[2] - 30))

    def film(change):
        app.ev(FILM)
        time.sleep(.1)
        change()
        start, seen_at = time.time(), []
        while time.time() - start < 1:
            seen_at.append((time.time() * 1000, *seen(window)[::2]))
            assert rect(window) == whole, "창은 움직이지 않는다"
            time.sleep(.001)
        time.sleep(.15)
        frames = app.ev("film")
        move = [i for i in range(1, len(frames)) if frames[i][1:3] != frames[i - 1][1:3]]
        assert len(move) >= 8, f"중간 모습 없이 바뀌었다 {[f[1:3] for f in frames][-3:]}"
        began, over = frames[move[0]][0] - start * 1000, frames[move[-1]][0] - frames[move[0]][0]
        gaps = [frames[i][3] - frames[i - 1][3] for i in range(move[0], move[-1] + 1)]
        # 화면에 나올 때(그린 뒤 두 프레임쯤)까지 창에 그 자리가 남아 있어야 한다
        lost = [(f, s) for f in frames[move[0]:move[-1] + 1] for s in seen_at if f[0] - 1 <= s[0] <= f[0] + 34 and (s[1] > f[1] + 1 or s[2] < f[2] - 1)]
        assert not lost, f"그린 것이 잘렸다 {lost[0]}"
        assert 200 <= over <= 450, f"움직이는 데 {over:.0f}ms"
        assert sorted(gaps)[len(gaps) // 2] <= 17.5 and sum(g > 40 for g in gaps) <= 1, f"프레임이 빠졌다 {gaps}"
        return began

    other = Guest(desk, "child", *argus)
    try:
        row.settled(lambda l, r: buttons <= l and r <= argus[0], "비켜 있는 자리")
        began = film(other.close)
        assert began <= 300, f"다른 창이 사라지고 {began:.0f}ms 뒤에야 움직였다"
        assert row.settled(lambda l, r: (l, r) == home, "제자리") == home
    finally:
        other.close()


def test_stays_put_while_the_taskbar_is_cloaked(app):
    """Windows가 작업 표시줄을 통째로 가렸다가 보이면(화면 전환 등) 그 안의 다른 창도 함께 가려졌다고 나온다. 없어진 것으로 알고 그 자리로 돌아가면 안 된다."""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    buttons, argus, _ = crowded(desk)
    other = Guest(desk, "child", *argus)
    cloak = lambda on: desk.do(lambda: C.WinDLL("dwmapi").DwmSetWindowAttribute(W.HWND(desk.bar), 13, C.byref(C.c_int(on)), 4))
    try:
        app = app()
        row = Row(app)
        aside = row.settled(lambda l, r: buttons <= l and r <= argus[0], "비켜 있는 자리")
        assert cloak(1) == 0
        end = time.time() + 3
        while time.time() < end:
            assert row.at() == aside, f"가려진 동안 움직였다 {aside} -> {row.at()}"
            time.sleep(.02)
        cloak(0)
        assert row.settled(lambda l, r: (l, r) == aside, "다시 보인 뒤에도 그 자리") == aside
    finally:
        cloak(0)
        other.close()


def test_follows_apps_opening_and_closing(app):
    """앱을 여닫으면 버튼이 바뀐 것을 바로 알아채고, 잇달아 여닫을 때는 커졌다 작아졌다 하지 않는다"""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    buttons, argus, _ = crowded(desk)
    other, window = Guest(desk, "child", *argus), Guest(desk, "app", 100, 900)
    few = css(desk, 300)
    try:
        app = app()
        row = Row(app)
        tight = row.settled(lambda l, r: buttons <= l and r <= argus[0], "좁은 자리")
        window.close()
        fill(desk, 0, few)
        start = time.time()
        until(lambda: row.at() != tight, "넓어지기 시작", 3)
        assert time.time() - start <= .45, f"{time.time() - start:.2f}초 뒤에야 넓어졌다"
        wide = row.settled(lambda l, r: r <= argus[0] and r - l == css(desk, 280), "온전한 폭")
        # 앱을 0.4초마다 여닫는다: 겹치지 않으면서, 매번 따라 커지지는 않는다
        sizes = []
        for i in range(8):
            fill(desk, 0, buttons if i % 2 == 0 else few)
            window = Guest(desk, "app", 100, 900) if i % 2 == 0 else window.close()
            end = time.time() + .4
            while time.time() < end:
                if (at := row.at()) in (tight, wide) and at != (sizes or [None])[-1]:
                    sizes.append(at)
                time.sleep(.01)
        assert len(sizes) <= 5, f"여닫을 때마다 폭이 바뀐다 {sizes}"
        row.settled(lambda l, r: (l, r) == wide, "다 닫으면 온전한 폭", 12)
    finally:
        other.close()
        if window:
            window.close()


def test_moves_with_an_auto_hiding_taskbar(app):
    """자동 숨김 작업 표시줄이 내려갔다 올라오는 동안 자리가 튀지 않는다"""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    buttons, argus, _ = crowded(desk)
    other = Guest(desk, "child", *argus)
    try:
        app = app()
        row = Row(app)
        aside = row.settled(lambda l, r: buttons <= l and r <= argus[0], "비켜 있는 자리")
        w, h = desk.size
        for _ in range(2):
            for y in [*range(h - 96, h - 1, 12), *[h - 2] * 60, *range(h - 2, h - 97, -12), *[h - 96] * 60]:
                desk.do(lambda: u.SetWindowPos(desk.bar, None, 0, y, 0, 0, 0x15))
                time.sleep(.016)
                assert row.at() == aside, (y, row.at(), aside)
    finally:
        other.close()


def test_long_titles_rest_while_out_of_sight(app):
    """긴 제목은 상태창이 보일 때만 흐른다: 작업 표시줄이 숨거나 다른 창이 덮으면 멈춘다"""
    desk = app.desk
    app = app()
    app.shows(IDLE)
    browser = Extension()
    title = "화면에 한 번에 다 들어가지 않을 만큼 길고 긴 노래 제목입니다"
    browser.tabs([{"id": 1, "name": title, "title": "t", "url": "https://music.example/", "playing": True, "active": time.time() * 1000, "level": 100}])
    card(app, title)
    moving = lambda: app.ev("document.getAnimations().filter(a => a.playState === 'running' && a.effect.target.parentElement?.classList.contains('line')).length")
    w, h = desk.size
    cover = None
    try:
        until(lambda: moving() == 1, "제목이 흐름", 5)
        desk.do(lambda: u.SetWindowPos(desk.bar, None, 0, h - 2, 0, 0, 0x15))
        until(lambda: moving() == 0, "작업 표시줄이 숨으면 멈춤", 2)
        time.sleep(2.5)
        assert moving() == 0
        desk.do(lambda: u.SetWindowPos(desk.bar, None, 0, h - 96, 0, 0, 0x15))
        until(lambda: moving() == 1, "다시 올라오면 흐름", 5)
        l, t, r, b = rect(desk.bar)
        cover = desk.do(lambda: u.CreateWindowExW(0x08000088, "TrayNotifyWnd", "", 0x90000000, l, t - 300, r - l, 396, None, None, None, None))
        until(lambda: moving() == 0, "다른 창이 덮으면 멈춤", 2)
    finally:
        if cover:
            desk.do(lambda: u.DestroyWindow(cover))
        browser.s.close()


def test_open_list_follows_the_pill(app):
    """목록을 펼쳐 둔 채 상태창이 비키면 목록도 따라간다. 카드의 폭은 그대로다."""
    desk = app.desk
    desk.taskbar() if not desk.bar else None
    buttons, argus, _ = crowded(desk)
    app = app()
    row = Row(app)
    app.shows(IDLE)
    browser = Extension()
    tab = {"title": "t", "url": "https://music.example/", "playing": True, "active": time.time() * 1000, "level": 100}
    browser.tabs([dict(tab, id=1, name="첫 곡"), dict(tab, id=2, name="둘째 곡")])
    card(app, "둘째 곡")
    app.ev("(__TAURI__.event.emit('pill-input', { kind: 'right', x: document.querySelector('#pill').getBoundingClientRect().left + 100, y: 20, dy: 0 }), 0)")
    lists = lambda: [h for h in desk.windows([f"{NAME} - {TEXT['panel'][0]}"]) if u.IsWindowVisible(h)]
    until(lambda: len(lists()) == 1, "목록이 열림")
    middle = lambda r: (r[0] + r[-2 if len(r) == 4 else -1]) / 2
    def over():
        at = row.at()
        return at and len(lists()) == 1 and abs(middle(rect(lists()[0])) - middle(at)) <= 2 and rect(lists()[0])[3] <= rect(desk.bar)[3]
    until(over, "목록이 상태창 위에", 3)
    other = Guest(desk, "child", *argus)
    try:
        row.settled(lambda l, r: buttons <= l and r <= argus[0], "앱 버튼과 Argus 사이")
        until(over, "목록이 따라옴", 1)
    finally:
        other.close()
        browser.s.close()


def test_second_launch_leaves_quietly(app):
    app = app()
    app.pill()
    first, door = app.pids(), (LOCAL / "link.json").read_text()
    assert app.left(app.launch(), 10) == 0
    assert app.pids() == first and (LOCAL / "link.json").read_text() == door
    assert len(app.desk.windows()) == 1


class OldApp:
    """이름을 바꾸기 전의 앱이 켜져 있는 것처럼 꾸민다 (examples/old_app.rs)"""
    def __init__(self, app, *args):
        self.exe = WORK / "old/taskbar-status.exe"
        self.exe.parent.mkdir(exist_ok=True)
        shutil.copy2(WORK / "target/debug/examples/old_app.exe", self.exe)
        self.app, self.process = app, app.launch(rf"Local\{OLD}.app", *args, exe=self.exe)
        until(lambda: app.desk.windows(["작업 상태창"]), "예전 앱이 켜짐")

    def close(self):
        k.TerminateProcess(W.HANDLE(self.process.p), 1)
        k.WaitForSingleObject(self.process.p, 5000)


def leave_old_things(id=OLD, exe=WORK / "old/taskbar-status.exe", autostart=True, folder=None):
    """예전 앱이 설정과 등록을 남긴 PC. folder: 설치 프로그램이 적어 둔 설치 폴더 (앱 ID에서 만든 사람을 알 수 있을 때)"""
    (ROAMING / "settings.json").unlink(missing_ok=True)
    ROAMING.with_name(id).mkdir()
    (ROAMING.with_name(id) / "settings.json").write_text('{"mode":"B","place":"tray","nudge":-24,"lang":"en"}', encoding="utf-8")
    LOCAL.with_name(id).mkdir()
    for f in ("host-chromium.json", "host-firefox.json", "link.json"):
        (LOCAL.with_name(id) / f).write_text("{}")
    winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\{id}", winreg.REG_SZ, str(LOCAL.with_name(id) / "host-firefox.json"))
    if autostart:
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, RUN_KEY) as h:
            winreg.SetValueEx(h, id, 0, winreg.REG_SZ, f'"{exe}"')
    if folder:
        winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\{id.split('.')[2]}\{NAME}", winreg.REG_SZ, str(folder))


def linked(id, exe):
    """그 ID로 연결한 확장 프로그램이 이 앱을 찾아온다"""
    at = until(lambda: next((p for p in [Path(values(rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\{id}").get("", ""))] if p.parent == LOCAL), None), f"확장 연결 등록 {id}")
    host = json.loads(at.read_text(encoding="utf-8"))
    assert (host["name"], host["path"]) == (id, str(exe)), host
    assert host["allowed_extensions"] == ["taskbar-status@winterproject" if id == OLD else f"taskbar-status@{id.split('.')[2]}.github.io"], host


def test_takes_over_from_the_old_app(app):
    """이름을 바꾸기 전의 앱이 켜져 있으면 닫고, 설정과 자동 시작과 확장 연결을 이어받는다. 상태창은 늘 하나다."""
    first = app()
    first.pill()
    first.close()
    for args, code in ((), 7), (("stubborn",), 0):          # 닫으라는 말을 들은 앱과, 듣지 않아 끝낸 앱
        old = []
        def before():
            leave_old_things()
            old.append(OldApp(first, *args))
        a = app(before=before)
        try:
            assert first.left(old[0].process) == code
            a.pill()
            a.shows(TEXT["idle"][1])
            s = a.ev("await __TAURI__.core.invoke('get_settings')")
            assert (s["mode"], s["nudge"], s["lang"]) == ("B", -24, "en"), s
            assert values(RUN_KEY) == {ID: f'"{a.exe}"'}, values(RUN_KEY)
            linked(ID, a.exe)
            linked(OLD, a.exe)
            assert sorted(p.name for p in LOCAL.with_name(OLD).iterdir()) == ["host-chromium.json", "host-firefox.json", "link.json"]
            # 나중에 켜지는 예전 앱은 자리가 찬 것을 보고 스스로 꺼진다: 뮤텍스가 있다
            h = k.OpenMutexW(0x100000, False, rf"Local\{OLD}.app")
            assert h
            k.CloseHandle(W.HANDLE(h))
        finally:
            old[0].close()
            a.close()


def test_takes_over_from_an_earlier_id(app):
    """공개 전의 시험판은 앱 ID의 일부가 달랐다. 같은 폴더에 깔렸던 것이면 이어받고, 다른 폴더의 비슷한 앱은 그대로 둔다."""
    exe = WORK / "target/debug/taskbar-status.exe"
    for autostart in (True, False):
        def before():
            leave_old_things(EARLY, exe, autostart, exe.parent)
            leave_old_things(FORK, WORK / "fork/taskbar-status.exe", True, WORK / "fork")
            (ROAMING.with_name(FORK) / "settings.json").write_text('{"mode":"A","place":"desk"}')
        a = app(before=before)
        try:
            a.pill()
            a.shows(TEXT["idle"][1])
            s = a.ev("await __TAURI__.core.invoke('get_settings')")
            assert (s["mode"], s["place"], s["nudge"], s["lang"]) == ("B", "tray", -24, "en"), s
            mine = {ID: f'"{a.exe}"'} if autostart else {}
            assert values(RUN_KEY) == mine | {FORK: rf'"{WORK}\fork\taskbar-status.exe"'}, values(RUN_KEY)
            linked(ID, a.exe)
            linked(EARLY, a.exe)
            assert values(rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\{FORK}")[""] == str(LOCAL.with_name(FORK) / "host-firefox.json")
            assert (ROAMING.with_name(EARLY) / "settings.json").exists(), "예전 폴더는 그대로 둔다"
        finally:
            a.close()


def test_installer_can_close_every_copy(app):
    """설치 프로그램은 파일을 놓기 전과 놓은 뒤에 --setup으로 부른다. 어디에 있는 앱이든 켜져 있던 것은 모두 꺼지고, 부른 것은 조용히 끝난다."""
    a = app()
    a.pill()
    # 다른 폴더에 설치된 같은 앱
    other = WORK / "installed/taskbar-status.exe"
    other.parent.mkdir(exist_ok=True)
    shutil.copy2(a.exe, other)
    first, start = a.process, time.time()
    assert a.left(a.launch("--setup", exe=other)) == 0
    assert a.left(first, 1) == 0 and time.time() - start < 3, "대답이 없어 억지로 끝냈다. 그러면 알림 영역에 아이콘이 남는다."
    until(lambda: not a.desk.windows(), "상태창이 없어짐")
    old = OldApp(a)
    try:
        assert a.left(a.launch("--setup", exe=other)) == 0
        assert a.left(old.process, 1) == 7
        # 켜진 것이 없어도 된다
        assert a.left(a.launch("--setup", exe=other)) == 0
    finally:
        old.close()
    a.process = a.launch()
    a.pill()


def test_about_window(app):
    app = app()
    app.shows(IDLE)
    click = lambda id: app.ev(f"await __TAURI__.core.invoke('probe_click', {{ id: '{id}' }})")
    ids = [i for i, *_ in app.ev("await __TAURI__.core.invoke('probe_menu')")]
    assert ids[-2:] == ["about", "quit"] and not [i for i in ids if i.startswith("demo") or i == "version"], ids
    pages = lambda: len([p for p in json.load(urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json", timeout=3)) if p["type"] == "page"])
    windows = lambda n=0: [h for h in app.desk.windows([TEXT["about"][n].replace("{app}", NAME)]) if u.IsWindowVisible(h)]
    assert pages() == 2, "닫혀 있는 동안에는 화면도 없다"
    for _ in range(2):
        click("about")
        click("about")
        h = until(windows, "정보 창")
        text = until(lambda: app.look("document.body.innerText.includes('GitHub') && document.body.innerText", "about"), "정보 창의 글")
        assert NAME in text and version() in text and PAGE.removeprefix("https://") in text, text
        assert app.look("document.querySelector('img').naturalWidth > 0", "about")
        time.sleep(.5)
        assert windows() == h and len(h) == 1, "두 번 눌러도 하나"
        # 켜 둔 채 언어를 바꾸면 따라 바뀐다
        click("lang:en")
        until(lambda: windows(1) == h and TEXT["about.version"][1].split(" ")[0] in (app.look("document.body.innerText", "about") or ""), "영어로 바뀜")
        click("lang:ko")
        until(windows, "다시 한국어")
        # 깃허브 주소를 기본 브라우저로 연다
        OPENED.unlink(missing_ok=True)
        app.ev("document.querySelector('button').click()", "about")
        until(OPENED.exists, "주소를 엶")
        assert OPENED.read_text() == PAGE
        for i, address in enumerate((f"https://github.com/sponsors/{OWNER}", "https://buymeacoffee.com/chrisbk")):
            OPENED.unlink()
            app.ev(f"document.querySelectorAll('#sponsor button')[{i}].click()", "about")
            until(OPENED.exists, "후원 주소를 엶")
            assert OPENED.read_text() == address
        u.PostMessageW(W.HWND(h[0]), 0x10, 0, 0)
        until(lambda: pages() == 2 and not windows(), "창을 닫으면 화면도 없어짐")
        app.pill()


class Site:
    """릴리스 목록과 설치 파일을 주는 서버. GitHub 대신 이 PC 안에서만 연다."""
    def __init__(self, version, file):
        self.asked, self.file, site = [], file, self

        class Answer(BaseHTTPRequestHandler):
            def do_GET(self):
                site.asked.append(self.path)
                body = json.dumps(site.list).encode() if self.path == "/list" else site.file
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_):
                pass
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Answer)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        self.env = {"GTPROBE_SITE": self.url}
        name = f"Glance.Tray_{version}_x64-setup.exe"
        self.list = [{"tag_name": f"v{version}", "draft": False, "prerelease": True, "assets": [
            {"name": name, "size": len(file), "digest": "sha256:" + hashlib.sha256(file).hexdigest(), "browser_download_url": f"{self.url}/files/{name}"}]}]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def test_settings_menu_from_the_pill(app):
    """상태창에서 연 설정 메뉴: 뜬 동안에도 화면은 살아 있고, 고른 것이 그대로 된다"""
    app = app()
    app.shows(IDLE)
    app.ev("(window.shut = 0, __TAURI__.event.listen('menu-closed', () => window.shut++), 1)")
    ask = lambda: app.ev("(__TAURI__.core.invoke('show_menu'), 1)")
    closed = lambda n: until(lambda: app.ev("window.shut") == n, f"메뉴가 {n}번 닫힘")
    def menus():
        name = C.create_unicode_buffer(16)
        found = []
        def each(h, _):
            u.GetClassNameW(W.HWND(h), name, 16)
            if name.value == "#32768" and u.IsWindowVisible(h):
                found.append(h)
            return True
        u.EnumDesktopWindows(app.desk.handle, EACH(each), 0)
        return found
    key = lambda k: u.PostMessageW(W.HWND(menus()[0]), 0x100, k, 0)
    assert not menus()
    ask()
    until(menus, "메뉴")
    assert app.ev("document.querySelector('#pill').innerText").strip(), "메뉴가 떠 있어도 화면은 답한다"
    # 뜬 채로 또 누르면 닫힌다
    ask()
    until(lambda: not menus(), "메뉴가 닫힘")
    closed(1)
    # 아래에서 두 번째(정보)를 고른다
    ask()
    until(menus, "다시 뜬 메뉴")
    for k in (0x26, 0x26, 0x0D):
        key(k)
        time.sleep(.2)
    closed(2)
    until(lambda: [h for h in app.desk.windows([TEXT["about"][0].replace("{app}", NAME)]) if u.IsWindowVisible(h)], "정보 창")
    # 맨 아래(종료)를 고르면 꺼지고, 확장이 찾아올 주소도 지운다
    assert (LOCAL / "link.json").exists()
    ask()
    until(menus, "세 번째 메뉴")
    for k in (0x26, 0x0D):
        key(k)
        time.sleep(.2)
    assert app.left(app.process) == 0
    assert not (LOCAL / "link.json").exists()


def test_new_version(app):
    """새 버전이 있으면 카드와 메뉴로 알리고, 누를 때만 받는다. 다른 파일이 오면 열지 않는다. 받아서 바꾸는 데까지는 setup_test.py가 본다."""
    site = Site("99.0.0", b"MZ the file GitHub described")
    site.file = b"MZ something else"
    try:
        a = app(env=site.env)
        press = lambda what: a.ev(f"__TAURI__.event.emit('ui-action', {{ id: document.querySelector('.layer').dataset.id, a: '{what}' }})")
        menu = lambda: a.ev("await __TAURI__.core.invoke('probe_menu')")
        a.shows(TEXT["update.new"][0])
        a.pill()
        assert menu()[0][:2] == ["update", TEXT["menu.update"][0].replace("{version}", "99.0.0")], menu()[0]
        time.sleep(2)
        assert site.asked == ["/list"], "누르기 전에는 받지 않는다"
        OPENED.unlink(missing_ok=True)
        press("notes")
        until(OPENED.exists, "주소를 엶")
        assert OPENED.read_text() == f"{PAGE}/releases/tag/v99.0.0"
        press("start")
        a.shows(TEXT["update.failed"][0])
        assert len(site.asked) == 2 and not (LOCAL / "update/setup.exe").exists(), site.asked
        # 나중에: 카드는 사라지고 메뉴에는 남는다. 껐다 켜도 같은 버전은 다시 알리지 않는다.
        press("later")
        a.shows(IDLE)
        assert menu()[0][0] == "update"
        a.close()
        a.process = a.launch()
        a.shows(IDLE)
        until(lambda: len(site.asked) == 3 and menu()[0][0] == "update", "다시 찾음")
        time.sleep(1)
        assert TEXT["update.new"][0] not in a.ev("document.querySelector('#pill').innerText")
        # 메뉴에서 끄면 그만 알리고, 껐다 켜도 접속하지 않는다
        a.ev("await __TAURI__.core.invoke('probe_click', { id: 'updates' })")
        until(lambda: menu()[0][0] != "update", "메뉴에서 없어짐")
        a.close()
        a.process = a.launch()
        a.shows(IDLE)
        time.sleep(4)
        assert len(site.asked) == 3, site.asked
    finally:
        site.close()


def test_connect_window(app):
    """앱을 켜기만 해도 브라우저에 등록되고, 메뉴로 연 창에 이 PC의 브라우저와 연결된 상태가 나온다."""
    app = app()
    app.shows(IDLE)
    until(lambda: values(rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\{ID}").get(""), "켜자마자 등록")
    page = lambda js: app.look(js, "connect")
    windows = lambda: [h for h in app.desk.windows([TEXT["connect"][0]]) if u.IsWindowVisible(h)]
    app.ev("await __TAURI__.core.invoke('probe_click', { id: 'extension' })")
    h = until(windows, "연결 창")
    assert len(h) == 1
    list = until(lambda: page("data && JSON.stringify(data)"), "브라우저 목록")
    list = json.loads(list)
    names = [b["name"] for b in list["browsers"]]
    assert names and "Edge" in names and Path(list["folder"], "manifest.json").exists(), list
    until(lambda: page("!!document.querySelector('.browser[data-name=Edge] .icon :is(img, canvas)')"), "Edge의 아이콘")
    assert all(b["state"] == "off" for b in list["browsers"]), list
    # 확장이 이어지면 창이 스스로 바뀌고, 끊긴 뒤에는 전에 연결한 것으로 남는다
    state = lambda: page("data.browsers.find(b => b.name === 'Edge').state")
    link = Extension(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
    until(lambda: state() == "on" and page("!!document.querySelector('.browser.on[data-name=Edge]')"), "연결됨")
    link.s.close()
    until(lambda: state() == "before", "전에 연결함")
    # 브라우저를 열 때 앱이 정한 실행 파일만 쓴다
    ask = lambda name, what: app.ev(f"await __TAURI__.core.invoke('connect_open', {{ name: '{name}', what: '{what}' }})", "connect")
    OPENED.unlink(missing_ok=True)
    assert ask("Edge", "browser") is True and OPENED.read_text(encoding="utf-8").lower().endswith("msedge.exe|")
    assert ask("Edge", "folder") is True and OPENED.read_text(encoding="utf-8") == f"explorer.exe|{list['folder']}"
    OPENED.unlink()
    assert ask("calc.exe", "browser") is False and ask("Edge", "file") is False and not OPENED.exists()
    assert ask("Edge", "store") is True and OPENED.read_text(encoding="utf-8").endswith("msedge.exe|https://chromewebstore.google.com/detail/ffkblppohckobpbckhmldkmknifgalgk")
    for fox in [b["name"] for b in list["browsers"] if b["gecko"]]:
        assert ask(fox, "file") is True
        file = Path(OPENED.read_text(encoding="utf-8").split("|")[1])
        assert file.parent == LOCAL and file.read_bytes() == (ROOT / "src-tauri/signed/extension.xpi").read_bytes(), file
    u.PostMessageW(W.HWND(h[0]), 0x10, 0, 0)
    until(lambda: not windows(), "창을 닫음")
    app.pill()


def test_comes_back_after_explorer_restarts(app):
    app = app()
    app.pill()
    for _ in range(2):
        old = app.pids()
        app.desk.no_taskbar()
        time.sleep(1)
        assert app.pids() == old, "새 작업 표시줄이 생기기 전에는 다시 켜지 않는다"
        app.desk.taskbar()
        until(lambda: len(app.pids()) == 1 and app.pids() != old, "앱이 새로 켜짐")
        app.pill()
        beside_tray(app)
        app.shows(IDLE)


def test_waits_for_the_taskbar_at_sign_in(app):
    app.desk.no_taskbar()
    app = app(taskbar=False)
    until(lambda: (LOCAL / "link.json").exists(), "앱이 켜짐")
    end = time.time() + 4
    while time.time() < end:
        assert not [h for h in app.desk.windows() if u.IsWindowVisible(h)], "작업 표시줄이 없는데 화면에 떴다"
        time.sleep(.05)
    app.desk.taskbar()
    app.pill()
    beside_tray(app)


def test_tray_icon_when_explorer_was_busy(app):
    """로그인 직후처럼 탐색기가 바쁘면 알림 영역 아이콘을 넣지 못한다. 그대로 두면 메뉴를 열 수도, 앱을 끌 수도 없다."""
    desk = app.desk
    desk.icons.clear()
    app = app()
    app.pill()
    until(lambda: (0, False) in desk.icons, "아이콘을 넣으려 함")
    desk.takes_icons = True
    try:
        until(lambda: (0, True) in desk.icons, "아이콘을 다시 넣음", 15)
        time.sleep(9)
        assert desk.icons.count((0, True)) == 1, f"들어간 뒤에는 다시 넣지 않는다: {desk.icons}"
    finally:
        desk.takes_icons = False


def test_broken_settings_file(app):
    app = app(settings='{"mode":"B","place":"desk","desk_pos":[300,')
    app.pill()
    beside_tray(app)
    assert app.ev("await __TAURI__.core.invoke('get_settings')")["mode"] == "C"


def test_saved_place_on_the_screen(app):
    # 뺀 모니터에 놓았던 자리면 가까운 화면 안으로 들인다
    app = app(settings={"place": "desk", "desk_pos": [99999, 99999], "mode": "B"})
    h = app.pill()
    l, t, r, b = rect(h)
    left, top = u.GetSystemMetrics(76), u.GetSystemMetrics(77)
    assert u.GetParent(h) != app.desk.bar
    assert left <= l and top <= t and r <= left + u.GetSystemMetrics(78) and b <= top + u.GetSystemMetrics(79), (l, t, r, b)


def test_hides_when_nothing_plays(app):
    app = app(settings={"show_idle": False})
    until(lambda: (LOCAL / "link.json").exists(), "앱이 켜짐")
    time.sleep(3)
    app.pill(shown=False)
    browser = Extension()
    browser.tabs([{"id": 1, "title": "노래 - 사이트", "url": "https://music.example/", "name": "숨어 있다 나온 노래", "playing": True, "active": time.time() * 1000, "level": 100}])
    app.shows("숨어 있다 나온 노래")
    app.pill()
    browser.tabs([])
    app.pill(shown=False)


def test_language_from_the_menu(app):
    app = app()
    app.shows(IDLE)
    title = lambda n: until(lambda: len(app.desk.windows([f"{NAME} - {TEXT['panel'][n]}"])) == 1, f"패널 창의 제목이 '{TEXT['panel'][n]}'")
    menu = lambda: app.ev("await __TAURI__.core.invoke('probe_menu')")
    click = lambda id: app.ev(f"await __TAURI__.core.invoke('probe_click', {{ id: '{id}' }})")
    title(0)
    ko = menu()
    assert [i for i, _, on in ko if on and i.startswith("lang:")] == ["lang:ko"]
    click("lang:en")
    app.shows(TEXT["idle"][1])
    title(1)
    en = menu()
    assert [i for i, *_ in en] == [i for i, *_ in ko]
    assert [i for i, _, on in en if on and i.startswith("lang:")] == ["lang:en"]
    assert {t for _, t, _ in en if HANGUL.search(t)} == {TEXT["menu.language"][1], "한국어"}, en
    assert not [t for _, t, _ in ko if not HANGUL.search(t) and t != "English"], ko
    # 다른 설정은 언어와 상관없이 그대로이고, 껐다 켜도 고른 언어로 뜬다
    click("mode:B")
    saved = json.loads((ROAMING / "settings.json").read_text(encoding="utf-8"))
    assert (saved["lang"], saved["mode"], saved["place"]) == ("en", "B", "tray")
    app.close()
    app.process = app.launch()
    app.shows(TEXT["idle"][1])
    title(1)
    # 자동이면 Windows의 언어
    click("lang:auto")
    n = 0 if k.GetUserDefaultUILanguage() & 0x3ff == 0x12 else 1
    app.shows(TEXT["idle"][n])
    title(n)
    assert app.ev("document.documentElement.lang") == ("ko", "en")[n]


def test_hide_and_show_again(app):
    app = app()
    app.shows(IDLE)
    menu = lambda: app.ev("await __TAURI__.core.invoke('probe_menu')")
    assert not [i for i, *_ in menu() if i.startswith("show-app")], "숨긴 것이 없으면 메뉴에도 없다"
    player = Player("숨길 노래")
    try:
        hide_and_show_again(app, player, menu)
    finally:
        player.close()


def hide_and_show_again(app, player, menu):
    app.shows("숨길 노래")
    # 화면이 하는 것과 같은 명령으로 숨긴다
    app.ev("__TAURI__.event.emit('ui-action', { id: document.querySelector('.layer').dataset.id, a: 'hide' })")
    app.shows(TEXT["idle.hidden"][0])
    saved = json.loads((ROAMING / "settings.json").read_text(encoding="utf-8"))["hidden"]
    assert len(saved) == 1 and saved[0]["app"] and saved[0]["name"], saved
    assert player.heard.empty(), "숨겨도 재생에는 아무것도 시키지 않는다"
    # 껐다 켜도 숨어 있고, 메뉴에서 되돌리면 바로 나온다
    app.close()
    app.process = app.launch()
    app.shows(TEXT["idle.hidden"][0])
    items = [(i, t) for i, t, _ in menu() if i.startswith("show-") and i != "show-idle"]
    assert len(items) == 1 and saved[0]["name"] in items[0][1], items
    app.ev(f"await __TAURI__.core.invoke('probe_click', {{ id: {json.dumps(items[0][0])} }})")
    app.shows("숨길 노래")
    assert not [i for i, *_ in menu() if i.startswith("show-app")]


def test_sleep_timer(app):
    app = app()
    app.shows(IDLE)
    menu = lambda: {i: (t, on) for i, t, on in app.ev("await __TAURI__.core.invoke('probe_menu')")}
    sleep = lambda s: app.ev(f"await __TAURI__.core.invoke('probe_sleep', {{ seconds: {s} }})")
    on = lambda: [i for i, (_, on) in menu().items() if on and i.startswith("sleep:")]
    assert on() == ["sleep:0"], "켜면 늘 꺼져 있다"
    playing, paused = Player("자장가"), Player("멈춰 둔 곡")
    browser = Extension()
    tab = {"title": "t", "url": "https://music.example/", "active": time.time() * 1000, "level": 100}
    browser.tabs([dict(tab, id=1, name="멈춘 탭", playing=False), dict(tab, id=2, name="재생 탭", playing=True)])
    try:
        press(app, card(app, "멈춰 둔 곡")[0], "toggle")
        assert paused.heard.get(timeout=5) == "pause"
        until(lambda: card(app, "멈춰 둔 곡")[1] is False, "멈춘 것으로 보임", 5)
        card(app, "재생 탭")
        # 껐으면 아무것도 멈추지 않는다
        sleep(2)
        assert on() == ["sleep:15"]
        app.ev("await __TAURI__.core.invoke('sleep_cmd', { minutes: 0 })")
        assert on() == ["sleep:0"]
        time.sleep(3)
        assert playing.heard.empty()
        # 시간이 되면 재생 중인 것만 한 번씩 멈춘다. 멈춰 있던 것은 다시 켜지지 않는다.
        app.ev("__TAURI__.event.emit('ui-action', { id: [...document.querySelectorAll('.layer')].find(e => e.textContent.includes('자장가')).dataset.id, a: 'goto' })")
        app.shows("자장가")
        sleep(3)
        app.shows("초 뒤 일시정지")
        assert playing.heard.get(timeout=6) == "pause"
        msg = browser.heard("pause", 5)
        assert msg["tab"] == 2
        until(lambda: on() == ["sleep:0"], "타이머가 꺼짐", 5)
        time.sleep(1.5)
        assert playing.heard.empty() and paused.heard.empty()
        browser.s.settimeout(.5)
        try:
            more = browser.s.recv(1)
        except TimeoutError:
            more = b""
        assert not more, "탭에도 한 번만 보낸다"
        # 그 뒤에 다시 튼 것은 그대로 둔다
        press(app, card(app, "자장가")[0], "toggle")
        assert playing.heard.get(timeout=5) == "play"
        time.sleep(1.5)
        assert playing.heard.empty()
        # 켜 둔 채 앱을 다시 켜면 타이머는 사라진다
        sleep(3)
        app.close()
        app.process = app.launch()
        card(app, "자장가")
        assert on() == ["sleep:0"]
        time.sleep(3)
        assert playing.heard.empty()
    finally:
        playing.close()
        paused.close()
        browser.s.close()


def test_sleep_timer_leaves_hidden_apps_alone(app):
    app = app()
    app.shows(IDLE)
    player = Player("숨긴 곡")
    try:
        app.shows("숨긴 곡")
        app.ev("__TAURI__.event.emit('ui-action', { id: document.querySelector('.layer').dataset.id, a: 'hide' })")
        app.shows(TEXT["idle.hidden"][0])
        app.ev("await __TAURI__.core.invoke('probe_sleep', { seconds: 1 })")
        time.sleep(3)
        assert player.heard.empty()
    finally:
        player.close()


class Extension:
    """브라우저 확장 프로그램인 척 link.json을 보고 앱에 붙는다"""
    def __init__(self, browser=r"C:\test\browser.exe"):
        door = json.loads((LOCAL / "link.json").read_text())
        self.s = socket.create_connection(("127.0.0.1", door["port"]), 3)
        self.send({"token": door["token"], "browser": browser})

    def send(self, msg):
        body = json.dumps(msg).encode()
        self.s.sendall(struct.pack("<I", len(body)) + body)

    def tabs(self, tabs):
        self.send({"type": "tabs", "tabs": tabs})

    def heard(self, what, timeout):
        """앱이 보낸 명령 가운데 what이 올 때까지 읽는다"""
        self.s.settimeout(timeout)
        def read(n):
            data = b""
            while len(data) < n:
                more = self.s.recv(n - len(data))
                assert more, "앱이 연결을 끊었다"
                data += more
            return data
        while True:
            msg = json.loads(read(struct.unpack("<I", read(4))[0]))
            if what in msg.values():
                return msg


def test_browser_disconnects_and_returns(app):
    app = app()
    app.shows(IDLE)
    for i in range(3):
        browser = Extension()
        browser.tabs([{"id": i, "title": "t", "url": "https://music.example/", "name": f"<b>노래</b> {i} 🎵", "playing": True, "active": time.time() * 1000, "level": 100}])
        app.shows(f"<b>노래</b> {i} 🎵")
        browser.s.close()
        app.shows(IDLE)
    assert app.pids() == [app.process.pid]


class Player:
    """창과 소리 없는 진짜 Windows 미디어 재생기 (src-tauri/examples/player.rs)"""
    def __init__(self, title):
        # 숨은 데스크톱에서 켜면 Windows가 미디어로 등록하지 않는다. 창이 없어 화면에는 아무것도 뜨지 않는다.
        self.p = subprocess.Popen([str(WORK / "target/debug/examples/player.exe"), title], stdin=subprocess.PIPE, stdout=subprocess.PIPE, creationflags=NO_WINDOW)
        self.heard = queue.Queue()
        threading.Thread(target=lambda: [self.heard.put(line.decode().strip()) for line in self.p.stdout], daemon=True).start()
        assert self.heard.get(timeout=10) == "ready"

    def say(self, line):
        self.p.stdin.write((line + "\n").encode())
        self.p.stdin.flush()

    def freeze(self, on):
        """'응답 없음'이 된 프로그램처럼 통째로 멈춘다"""
        nt = C.WinDLL("ntdll")
        (nt.NtSuspendProcess if on else nt.NtResumeProcess)(W.HANDLE(int(self.p._handle)))

    def close(self):
        self.p.kill()
        self.p.wait()


# 앱이 화면에 보낸 미디어 목록
CARD = """(window.media ??= (__TAURI__.event.listen('media', e => window.media = e.payload), []))
          .filter(m => m.title === {!r}).map(m => [m.id, m.playing, m.artist])[0] || null"""


def card(app, title):
    return until(lambda: app.look(CARD.format(title)), f"카드 '{title}'")


def press(app, id, action):
    app.ev(f"await __TAURI__.core.invoke('media_cmd', {{id:{id!r}, action:{action!r}, value:null}})")


def test_without_windows_media(app):
    """미디어 기능을 뺀 Windows(N 에디션)나 그 기능이 고장 난 PC. 상태창은 그래도 뜨고, 확장 프로그램이 알려 준 탭은 그대로 보인다."""
    app = app(env={"GTPROBE_NO_MEDIA": "1"})
    app.shows(IDLE)
    app.pill()
    browser = Extension()
    browser.tabs([{"id": 1, "title": "노래 - 사이트", "url": "https://music.example/", "name": "탭에서 나오는 노래", "playing": True, "active": time.time() * 1000, "level": 100}])
    app.shows("탭에서 나오는 노래")


def test_real_player(app):
    app = app()
    app.shows(IDLE)
    app.ev("(window.arts = [], __TAURI__.event.listen('media-art', e => arts.push(e.payload.art)), 0)")
    player = Player("시험 곡")
    try:
        app.shows("시험 곡")
        id, playing, artist = card(app, "시험 곡")
        assert playing and artist == "시험 가수"
        picture = "data:image/png;base64," + base64.b64encode((ROOT / "src-tauri/icons/32x32.png").read_bytes()).decode()
        until(lambda: app.ev("arts.at(-1) ?? ''") == picture, "앨범 그림", 5)
        press(app, id, "toggle")
        assert player.heard.get(timeout=5) == "pause"
        until(lambda: card(app, "시험 곡")[1] is False, "멈춘 것으로 보임", 5)
        press(app, id, "next")
        assert player.heard.get(timeout=5) == "next"
        player.say("title 다음 시험 곡")
        assert card(app, "다음 시험 곡")[0] == id
    finally:
        player.close()
    app.shows(IDLE)


def test_two_players_of_one_app(app):
    """같은 앱으로 켠 재생 둘: 버튼은 누른 카드에만 가고, 하나를 꺼도 남은 카드의 번호는 그대로다"""
    app = app()
    app.shows(IDLE)
    first, second = Player("첫째 곡"), Player("둘째 곡")
    try:
        a, b = card(app, "첫째 곡")[0], card(app, "둘째 곡")[0]
        assert a != b
        press(app, b, "toggle")
        assert second.heard.get(timeout=5) == "pause"
        until(lambda: card(app, "둘째 곡")[1] is False, "둘째만 멈춤", 5)
        assert card(app, "첫째 곡")[1] is True and first.heard.empty()
        first.close()
        until(lambda: app.ev(CARD.format("첫째 곡")) is None, "첫째 카드가 사라짐", 10)
        assert card(app, "둘째 곡")[0] == b
        press(app, b, "toggle")
        assert second.heard.get(timeout=5) == "play"
    finally:
        first.close()
        second.close()
    app.shows(IDLE)


def test_frozen_player_does_not_stop_others(app):
    """재생기 하나가 '응답 없음'이 되어도 다른 카드의 버튼과 표시는 그대로 움직인다"""
    app = app()
    app.shows(IDLE)
    player = Player("얼어붙을 곡")
    browser = Extension()
    song = {"id": 7, "title": "t", "url": "https://music.example/", "name": "다른 곡", "playing": True, "active": time.time() * 1000, "level": 100}
    browser.tabs([song])
    try:
        frozen, other = card(app, "얼어붙을 곡")[0], card(app, "다른 곡")[0]
        player.freeze(True)
        press(app, frozen, "next")               # 얼어 있는 앱의 버튼을 눌러도 마찬가지다
        time.sleep(1)
        slowest = 0
        for i in range(8):
            start = time.time()
            press(app, other, "toggle")
            assert browser.heard("toggle", 15)
            browser.tabs([dict(song, name=f"다른 곡 {i}")])
            card(app, f"다른 곡 {i}")
            slowest = max(slowest, time.time() - start)
            time.sleep(.3)
        assert slowest < 3, f"다른 카드가 {slowest:.1f}초 동안 멈췄다"
        # 풀리면 다시 조작할 수 있다
        player.freeze(False)
        until(lambda: app.ev(CARD.format("얼어붙을 곡")), "풀린 재생기의 카드")
        assert player.heard.get(timeout=5) == "next"
        press(app, frozen, "toggle")
        assert player.heard.get(timeout=5) == "pause"
    finally:
        player.close()
        browser.s.close()


def test_log_is_opt_in(app):
    title = "기록에 남으면 안 되는 제목"
    for on in (False, True):
        a = app(settings={"log": on})
        a.shows(IDLE)
        browser = Extension()
        browser.tabs([{"id": 1, "title": title, "url": "https://secret.example/x", "name": title, "playing": True, "active": time.time() * 1000, "level": 100}])
        a.shows(title)
        a.ev(f"await __TAURI__.core.invoke('close_cmd', {{id:'P#0', appId:'C:/Users/someone/no-such-player.exe', title:'{title}', artist:'', playing:true, waitOpen:false}})")
        if not on:
            assert not LOG.exists()
            a.close()
            continue
        text = LOG.read_text(encoding="utf-8")
        assert f"version={version()}" in text and "close no-such-player.exe" in text, text
        assert not [w for w in (title, "secret", "someone", Path.home().name) if w in text], text


def test_page_cannot_reach_out(app):
    """제목 같은 바깥 글자가 혹시 화면의 코드로 섞여 들어가도, 실행되거나 다른 곳에 접속하지 못한다"""
    a = app()
    a.shows(IDLE)
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.settimeout(2)
        url = f"http://127.0.0.1:{server.getsockname()[1]}/"
        a.ev(f"""(document.body.insertAdjacentHTML('beforeend', `<img src="{url}a"><img src="data:," onerror="window.ran = 1">`),
              fetch('{url}b').catch(() => 0), new Promise(r => setTimeout(r, 500)))""")
        try:
            server.accept()
            raise AssertionError("화면이 바깥 주소에 접속했다")
        except TimeoutError:
            pass
    assert a.ev("typeof window.ran") == "undefined"
    # 상태창이 쓰는 모양, 그림(data:), 앱과의 통신은 그대로 된다
    assert a.ev("getComputedStyle(document.querySelector('#pill')).borderRadius") == "12px"
    assert a.ev("(document.body.insertAdjacentHTML('beforeend', '<i id=x style=\"width:7px;display:block\"></i>'), getComputedStyle(document.querySelector('#x')).width)") == "7px"
    assert a.ev("await new Promise(r => { const i = new Image(); i.onload = () => r('ok'); i.onerror = () => r('막힘'); i.src = 'data:image/svg+xml,<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"/>'; })") == "ok"
    assert a.ev("await __TAURI__.core.invoke('get_settings')")["place"] == "tray"


def version():
    return CONF["version"]


TESTS = [test_classic_buttons_of_any_kind, test_classic_buttons_not_read_yet, test_text_follows_the_taskbar_color, test_long_titles_rest_while_out_of_sight, test_slides_quickly_and_smoothly, test_stays_put_while_the_taskbar_is_cloaked, test_follows_apps_opening_and_closing, test_sits_beside_the_tray, test_makes_room_for_argus, test_makes_room_for_every_kind_of_window, test_app_buttons_push_the_pill,
         test_moves_with_an_auto_hiding_taskbar, test_open_list_follows_the_pill, test_second_launch_leaves_quietly, test_takes_over_from_the_old_app, test_takes_over_from_an_earlier_id, test_installer_can_close_every_copy, test_about_window, test_settings_menu_from_the_pill, test_new_version, test_connect_window, test_comes_back_after_explorer_restarts, test_waits_for_the_taskbar_at_sign_in,
         test_tray_icon_when_explorer_was_busy, test_broken_settings_file, test_saved_place_on_the_screen, test_hides_when_nothing_plays, test_browser_disconnects_and_returns, test_without_windows_media, test_real_player, test_two_players_of_one_app,
         test_frozen_player_does_not_stop_others, test_log_is_opt_in,
         test_page_cannot_reach_out, test_language_from_the_menu, test_hide_and_show_again, test_sleep_timer, test_sleep_timer_leaves_hidden_apps_alone]


def main():
    exe = build()
    desk, failed = Desktop(), 0
    first = App(exe, desk)
    try:
        first.shows(IDLE, 15)
    except AssertionError:
        sys.exit("시험용 앱이 켜지지 않거나 안내 문구가 나오지 않습니다.")
    finally:
        first.close()
    for t in TESTS:
        if sys.argv[1:] and t.__name__ not in sys.argv[1:]:
            continue
        apps = []
        def app(**kw):
            apps.append(App(exe, desk, **kw))
            return apps[-1]
        app.desk = desk
        start = time.time()
        try:
            t(app)
            print(f"ok   {t.__name__} {time.time() - start:.1f}s", flush=True)
        except Exception:
            failed += 1
            print(f"FAIL {t.__name__}", flush=True)
            traceback.print_exc()
        for a in apps:
            a.close()
        desk.no_taskbar()       # 다음 시험은 처음 모습의 작업 표시줄에서
    clean()
    forget(THEME)
    print("app", "OK" if not failed else f"FAILED {failed}")
    sys.exit(bool(failed))


if __name__ == "__main__":
    guest(sys.argv[2], int(sys.argv[3]), sys.argv[4]) if sys.argv[1:2] == ["--guest"] else main()
