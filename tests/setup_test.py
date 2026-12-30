"""설치 프로그램을 진짜로 돌려 보는 시험. app_test.py의 시험용 사본을 Tauri로 포장한 뒤, 설치 스크립트에서 폴더와 레지스트리 자리만
시험용으로 바꿔 다시 만들고, 화면에 보이지 않는 데스크톱에서 두 번 눌러 켠 것처럼 켠다. 이 PC에 설치되거나 남는 것은 없다.
설치 화면의 단추는 마우스 대신 그 창에 메시지를 보내 누른다. 처음 설치와 취소, 켜 둔 채 다시 설치, 새 버전과 예전 버전, 앱이 스스로 업데이트하기, 예전 이름의 앱이 깔린 PC, 제거를 본다. 어느 때든 상태창은 하나여야 한다.

    python tests/setup_test.py [시험 이름...]
"""
import os, re, shutil, socket, subprocess, sys, time, traceback, winreg
import ctypes as C, ctypes.wintypes as W
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from _cargo import cargo
from app_test import CONF, EACH, EARLY, FORK, HANGUL, ID, LOCAL, NAME, NO_WINDOW, OLD, REAL, ROAMING, ROOT, RUN_KEY, SOFTWARE, TEXT, THEME, WORK, App, Desktop, Site, build, clean, forget, leave_old_things, linked, until, values, k, u

BOX = WORK / "setup"
GECKO = "taskbar-status@gtprobe.github.io"
PLACE = {"$LOCALAPPDATA": BOX / "Local", "$SMPROGRAMS": BOX / "Programs", "$DESKTOP": BOX / "Desktop"}
OLD_NAME = "Taskbar Status"
UNINSTALL = SOFTWARE + r"\Microsoft\Windows\CurrentVersion\Uninstall"
WEBVIEW = BOX / "webview2.txt"          # WebView2를 받아 설치하려고 했는지
UPDATE = BOX / "webview2-update.txt"    # 오래된 WebView2를 업데이트하려고 했는지
MAKENSIS = Path(os.environ["LOCALAPPDATA"]) / "tauri/NSIS-3.13/makensis.exe"
EXE = PLACE["$LOCALAPPDATA"] / NAME / "taskbar-status.exe"
VERSION = CONF["version"]
KOREAN, ENGLISH = 1042, 1033
WORDS = {KOREAN: ("다음 >", "마침", "취소", f"{NAME} 실행하기(&R)"), ENGLISH: ("&Next >", "&Finish", "Cancel", f"&Run {NAME}")}
NEXT, FINISH, CANCEL, RUN = WORDS[KOREAN if k.GetUserDefaultUILanguage() & 0x3FF == 0x12 else ENGLISH]     # 설치 화면은 Windows의 언어를 따른다


def package():
    """시험용 사본을 Tauri로 포장해, 진짜 설치 파일과 같은 설치 스크립트를 얻는다"""
    _, env = cargo(WORK / "target")
    cli = ROOT / "node_modules/@tauri-apps/cli/tauri.js"
    r = subprocess.run(["node", str(cli), "bundle", "--debug", "--bundles", "nsis", "--ci"], cwd=WORK / "src-tauri", env=env, creationflags=NO_WINDOW, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if r.returncode:
        sys.exit("시험용 설치 파일을 만들지 못했습니다.\n" + r.stdout.decode("utf-8", "replace")[-3000:])
    return WORK / "target/debug/nsis/x64"


def setup(source, version=VERSION, old=False, early=False, exe=None, lang=None):
    """설치 파일을 만든다. old: 이름을 바꾸기 전의 앱 (예전 훅을 쓰고, 앱 대신 old_app.exe가 들어 있다). early: 공개 전의 시험판 (앱 ID의 일부가 다르다). lang: 그 언어의 Windows인 것처럼"""
    at = BOX / ("script-old" if old else "script-early" if early else f"script-{version}{lang or ''}")
    shutil.copytree(source, at, ignore=shutil.ignore_patterns("*.exe"))
    hooks = ROOT / ("tests/old/hooks.nsh" if old else "src-tauri/windows/hooks.nsh")
    shutil.copy2(hooks, at / "hooks.nsh")
    out = BOX / f"{at.name}.exe"
    define = {"VERSION": version, "OUTFILE": out}
    if old:
        define |= {"PRODUCTNAME": OLD_NAME, "MANUFACTURER": "winterproject", "BUNDLEID": OLD, "MAINBINARYSRCPATH": BOX / "old/taskbar-status.exe"}
    if early:
        define |= {"MANUFACTURER": "gtearly", "BUNDLEID": EARLY, "MAINBINARYSRCPATH": exe or BOX / "old/taskbar-status.exe"}
    swaps = {
        '"Software\\': f'"{SOFTWARE}\\',                    # HKCU만. WebView2를 찾는 곳은 HKLM의 "SOFTWARE\...
        'HKCU "Software" ': f'HKCU "{SOFTWARE}" ',
        REAL[1]: OLD,
        '$INSTDIR "$LOCALAPPDATA\\': f'$INSTDIR "{PLACE["$LOCALAPPDATA"]}\\',
        "$SMPROGRAMS": str(PLACE["$SMPROGRAMS"]), "$DESKTOP": str(PLACE["$DESKTOP"]),
        'SetCompressor /SOLID "lzma"': "SetCompress off",
        # 탐색기를 통해 켜면 진짜 데스크톱에서 켜진다
        'nsis_tauri_utils::RunAsUser "$INSTDIR\\${MAINBINARYNAME}.exe"': "Exec '\"$INSTDIR\\${MAINBINARYNAME}.exe\"' ;",
        # WebView2가 없는 PC인 것처럼. 받는 대신 표시만 남긴다.
        "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}": "{gtprobe}",
        'NSISdl::download "https://go.microsoft.com/fwlink/p/?LinkId=2124703" "$TEMP\\MicrosoftEdgeWebview2Setup.exe"': f'FileOpen $0 "{WEBVIEW}" w\n FileClose $0\n Push "success"',
        'ExecWait "$Webview2InstallerPath ${WEBVIEW2INSTALLERARGS} /install" $Webview2InstallExitCode': "StrCpy $Webview2InstallExitCode 0",
        # 오래된 WebView2가 있는 PC인 것처럼. Edge 업데이트를 부르는 대신 표시만 남긴다.
        'ReadRegStr $Webview2Version HKCU "SOFTWARE\\': f'ReadRegStr $Webview2Version HKCU "{SOFTWARE}\\',
        'ExecWait `"$EdgeUpdatePath" /install appguid=${WEBVIEW2APPGUID}&needsadmin=true` $Webview2InstallExitCode': f'FileOpen $0 "{UPDATE}" w\n FileClose $0\n StrCpy $Webview2InstallExitCode 0',
    }
    used = set()
    for f in [p for p in at.rglob("*") if p.suffix in (".nsi", ".nsh")]:
        s = f.read_text(encoding="utf-8-sig")
        for a, b in swaps.items():
            if a in s:
                used.add(a)
                s = s.replace(a, str(b))
        if f.name == "installer.nsi":
            s, n = re.subn(r'!include "[^"\n]*hooks\.nsh"', lambda _: f'!include "{at / "hooks.nsh"}"', s)
            assert n == 1
            for name, v in define.items():
                s, n = re.subn(rf'(?m)^!define {name} ".*"$', lambda _: f'!define {name} "{v}"', s)
                assert n == 1, name
            if lang:
                assert s.count("Function .onInit\n") == 1
                s = s.replace("Function .onInit\n", f"Function .onInit\n  StrCpy $LANGUAGE {lang}\n")
        f.write_text(s, encoding="utf-8-sig", newline="\n")
    assert used >= swaps.keys() - {REAL[1], 'HKCU "Software" ' if old else None}, swaps.keys() - used
    r = subprocess.run([MAKENSIS, "-V2", "-INPUTCHARSET", "UTF8", "-OUTPUTCHARSET", "UTF8", at / "installer.nsi"], cwd=at, capture_output=True, creationflags=NO_WINDOW)
    assert r.returncode == 0, (r.stdout + r.stderr).decode("utf-8", "replace")[-2000:]
    return out


class PC(App):
    """아무것도 깔리지 않은 시험용 PC"""
    def __init__(self, desk, files):
        clean()
        self.desk, self.files, self.exe, self.setups = desk, files, EXE, []
        for d in (*PLACE.values(), *(BOX / d for d in ("Dev", "Mine"))):
            shutil.rmtree(d, ignore_errors=True)
            d.mkdir()
        WEBVIEW.unlink(missing_ok=True)
        UPDATE.unlink(missing_ok=True)
        if not desk.bar:
            desk.taskbar()
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]

    def install(self, what=VERSION, *args, seconds=30):
        """설치 파일을 연다. 아무것도 누르지 않아도 끝나야 한다."""
        return self.left(self.open(what, *args), seconds)

    def first(self, what=VERSION):
        """처음 설치한다. 다음과 마침을 한 번씩만 누르면 된다."""
        setup = self.open(what)
        self.press(setup, NEXT)
        self.press(setup, FINISH)
        return self.left(setup)

    def open(self, what=VERSION, *args):
        self.setups.append(self.launch(*args, exe=self.files[what]))
        return self.setups[-1]

    def running(self, process):
        return k.WaitForSingleObject(process.p, 0) != 0

    def screen(self, setup):
        """설치 화면에 보이는 글자와 그 글자가 있는 창"""
        def look():
            found = {}
            def each(h, _):
                pid, text = W.DWORD(), C.create_unicode_buffer(2048)
                u.GetWindowThreadProcessId(W.HWND(h), C.byref(pid))
                if pid.value == setup.pid and u.IsWindowVisible(h):
                    u.InternalGetWindowText(W.HWND(h), text, 2048)
                    found[text.value] = h
                return True
            def top(h, _):
                return each(h, 0) and (u.EnumChildWindows(h, EACH(each), 0) or True)
            u.EnumDesktopWindows(self.desk.handle, EACH(top), 0)
            return found
        return self.desk.do(look)

    def button(self, setup, text):
        """누를 수 있는 단추가 나올 때까지 기다린다"""
        def look():
            assert self.running(setup), f"'{text}' 단추가 나오기 전에 끝남"
            h = self.screen(setup).get(text)
            return h if h and u.IsWindowEnabled(W.HWND(h)) else None
        return until(look, f"설치 화면의 '{text}' 단추")

    def press(self, setup, text):
        h = self.button(setup, text)
        self.desk.do(lambda: u.PostMessageW(W.HWND(u.GetParent(h)), 0x111, u.GetDlgCtrlID(W.HWND(h)), W.LPARAM(h)))

    def uncheck(self, setup, text):
        h = self.button(setup, text)
        self.desk.do(lambda: u.SendMessageW(h, 0xF1, 0, None))

    def shut(self, setup):
        """창의 X"""
        h = self.button(setup, NEXT)
        self.desk.do(lambda: u.PostMessageW(W.HWND(u.GetParent(h)), 0x10, 0, 0))

    def state(self):
        """설치하면 달라지는 것 전부: 폴더, 바로 가기, 레지스트리"""
        def tree(key):
            try:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as h:
                    inner = [winreg.EnumKey(h, i) for i in range(winreg.QueryInfoKey(h)[0])]
            except FileNotFoundError:
                return None
            return values(key), {n: tree(rf"{key}\{n}") for n in inner}
        return sorted(p for d in PLACE.values() for p in d.rglob("*")), tree(SOFTWARE)

    def entries(self):
        """Windows 설정의 설치된 앱: 이름과 버전"""
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL) as h:
                names = [winreg.EnumKey(h, i) for i in range(winreg.QueryInfoKey(h)[0])]
        except FileNotFoundError:
            return {}
        return {n: values(rf"{UNINSTALL}\{n}").get("DisplayVersion") for n in names}

    def shortcuts(self):
        return sorted(str(p.relative_to(BOX)) for d in ("Programs", "Desktop") for p in (BOX / d).rglob("*.lnk"))

    def one(self):
        """새 앱 하나만 켜져 있고 설치된 앱도 하나다"""
        self.pill()
        time.sleep(1.5)                 # 뒤늦게 하나 더 뜨지 않는지
        assert len(self.desk.windows()) == 1 and not self.desk.windows(["작업 상태창"])
        assert self.pids(), "설치된 앱이 아닌 것이 켜져 있음"
        assert list(self.entries()) == [NAME], self.entries()

    def settings(self):
        return self.ev("await __TAURI__.core.invoke('get_settings')")

    def close(self):
        for setup in filter(self.running, self.setups):
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(setup.pid)], capture_output=True, creationflags=NO_WINDOW)
        for exe in (EXE, BOX / "Dev/taskbar-status.exe"):
            self.exe = exe
            super().close()
        self.exe = EXE


BOTH = [rf"Desktop\{NAME}.lnk", rf"Programs\{NAME}.lnk"]


def test_first_time(pc):
    """처음 설치. 다음을 누르기 전에는 아무것도 깔리지 않고, 다 깔린 뒤에는 마침을 누를 때까지 기다렸다가 앱을 켠다."""
    before = pc.state()
    setup = pc.open()
    pc.button(setup, NEXT)
    time.sleep(1)
    assert pc.running(setup) and pc.state() == before and not WEBVIEW.exists()
    pc.press(setup, NEXT)
    pc.button(setup, FINISH)
    time.sleep(1)
    assert pc.running(setup) and pc.entries() == {NAME: VERSION} and not pc.pids()
    assert WEBVIEW.exists(), "WebView2가 없는 PC에서는 받아서 설치해야 한다"
    pc.press(setup, FINISH)
    assert pc.left(setup) == 0
    pc.one()
    assert pc.shortcuts() == BOTH and pc.entries() == {NAME: VERSION}
    assert values(RUN_KEY) == {}, "자동 시작은 고른 사람만"


def test_cancel(pc):
    """안내 화면에서 취소하거나 창을 닫으면 아무것도 깔리거나 등록되지 않는다"""
    before = pc.state()
    for close in (lambda: pc.press(setup, CANCEL), lambda: pc.shut(setup)):
        setup = pc.open()
        close()
        assert pc.left(setup) == 1
        assert pc.state() == before and not WEBVIEW.exists() and not pc.desk.windows()


def test_finish(pc):
    """완료 화면이 떠 있는 동안 앱을 먼저 켜도 상태창은 하나고, 켜지 않기로 하면 켜지 않는다"""
    setup = pc.open()
    pc.press(setup, NEXT)
    pc.button(setup, FINISH)
    pc.launch()
    pc.pill()
    pc.press(setup, FINISH)
    assert pc.left(setup) == 0
    pc.one()
    pc.close()
    PC.__init__(pc, pc.desk, pc.files)
    setup = pc.open()
    pc.press(setup, NEXT)
    pc.button(setup, FINISH)
    pc.uncheck(setup, RUN)
    pc.press(setup, FINISH)
    assert pc.left(setup) == 0
    time.sleep(2)
    assert not pc.pids() and pc.entries() == {NAME: VERSION} and pc.shortcuts() == BOTH


def test_languages(pc):
    """설치 화면은 한국어나 영어로만 나온다"""
    for lang, (next, finish, cancel, run) in WORDS.items():
        setup = pc.open(lang)
        pc.button(setup, next)
        first = pc.screen(setup)
        pc.press(setup, next)
        pc.button(setup, finish)
        last = pc.screen(setup)
        assert cancel in first and run in last
        for text in [*first, *last]:
            korean = bool(HANGUL.search(text))
            assert korean if lang == KOREAN and len(text) > 40 else lang == KOREAN or not korean, text
        pc.uncheck(setup, run)
        pc.press(setup, finish)
        assert pc.left(setup) == 0
        PC.__init__(pc, pc.desk, pc.files)


def test_silent(pc):
    """/S는 화면 없이 깔기만 하고 앱을 켜지 않는다"""
    assert pc.install(VERSION, "/S") == 0
    time.sleep(2)
    assert pc.entries() == {NAME: VERSION} and pc.shortcuts() == BOTH and WEBVIEW.exists() and not pc.pids()


def test_old_webview2(pc):
    """화면에 쓰는 CSS(light-dark)를 모르는 WebView2면 업데이트하고, 충분히 새것이면 그대로 둔다."""
    for version, old in (("122.0.2365.106", True), ("123.0.2420.47", False), ("143.0.3650.80", False)):
        winreg.SetValueEx(winreg.CreateKey(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\Microsoft\EdgeUpdate\Clients\{{gtprobe}}"), "pv", 0, winreg.REG_SZ, version)
        assert (pc.install if pc.entries() else pc.first)() == 0
        pc.one()
        assert UPDATE.exists() == old, version
        assert not WEBVIEW.exists()
        UPDATE.unlink(missing_ok=True)


def test_again_while_running(pc):
    """같은 설치 파일을 또 열어도 상태창은 하나고, 설정과 자동 시작은 그대로다. 버전이 높거나 낮아도 같다."""
    pc.first()
    pc.pill()
    pc.ev("await __TAURI__.core.invoke('probe_click', { id: 'mode:B' })")
    pc.ev("await __TAURI__.core.invoke('probe_click', { id: 'autostart' })")
    until(lambda: values(RUN_KEY), "자동 시작")
    want = pc.settings(), values(RUN_KEY)
    assert want[0]["mode"] == "B" and want[1] == {ID: f'"{EXE}"'}
    (BOX / BOTH[0]).unlink()            # 지운 바로 가기는 업데이트가 되살리지 않는다
    WEBVIEW.unlink()
    for version in (VERSION, "9.0.0", "0.1.0", VERSION):
        note = EXE.with_name("THIRD-PARTY-LICENSES.txt")
        note.write_text("예전 파일")
        # 브라우저가 띄워 둔 중계도 같은 실행 파일이라, 끄지 않으면 파일을 바꿀 수 없다
        relay = subprocess.Popen([EXE, "manifest.json", GECKO], stdin=subprocess.PIPE, stdout=subprocess.PIPE, creationflags=NO_WINDOW)
        assert relay.stdout.read(4), "중계가 앱에 연결됨"
        before = pc.pids()
        assert relay.pid in before and len(before) == 2
        start = time.time()
        assert pc.install(version) == 0, version
        took = time.time() - start
        pc.one()
        assert not set(before) & set(pc.pids()) and took < 5, (version, took)
        assert note.stat().st_size > 1000, "파일이 바뀌지 않음"
        assert pc.entries() == {NAME: version}
        assert (pc.settings(), values(RUN_KEY)) == want, version
        assert pc.shortcuts() == BOTH[1:] and not WEBVIEW.exists()


def test_updates_itself(pc):
    """새 버전 카드에서 ‘업데이트’를 누르면 받아서 바꾸고 다시 켜진다. 상태창은 하나고 설정은 그대로다."""
    site = Site("9.0.0", Path(pc.files["9.0.0"]).read_bytes())
    pc.env = site.env
    try:
        pc.first()
        pc.shows(TEXT["update.new"][0])
        pc.ev("await __TAURI__.core.invoke('probe_click', { id: 'mode:B' })")
        want, before = pc.settings(), pc.pids()
        assert want["mode"] == "B" and pc.entries() == {NAME: VERSION} and site.asked == ["/list"]
        pc.ev("__TAURI__.event.emit('ui-action', { id: document.querySelector('.layer').dataset.id, a: 'start' })")
        until(lambda: pc.entries() == {NAME: "9.0.0"} and pc.pids() and not set(before) & set(pc.pids()), "새 버전으로 바뀌어 다시 켜짐", 40)
        pc.one()
        assert pc.settings() == want and site.asked[1].startswith("/files/")
        # 받은 설치 파일은 다시 켜진 앱이 새 버전을 찾을 때 치운다
        until(lambda: not (LOCAL / "update").exists(), "받은 파일을 치움")
    finally:
        site.close()


def test_after_a_copy_from_elsewhere(pc):
    """설치하지 않고 켜 둔 같은 앱(개발용)이 있으면 그것도 끄고, 설치된 하나만 남는다"""
    dev = BOX / "Dev/taskbar-status.exe"
    shutil.copy2(WORK / "target/debug/taskbar-status.exe", dev)
    pc.exe = dev
    process = pc.launch()
    pc.pill()
    pc.exe = EXE
    assert pc.first() == 0
    pc.left(process, 1)
    pc.one()


def test_replaces_the_old_name(pc):
    """예전 이름의 앱이 깔려 켜져 있는 PC. 예전 앱은 꺼지고 지워지며, 설정과 자동 시작과 확장 연결은 새 앱으로 이어진다."""
    assert pc.install("old", "/S") == 0
    old = PLACE["$LOCALAPPDATA"] / OLD_NAME / "taskbar-status.exe"
    assert list(pc.entries()) == [OLD_NAME] and pc.shortcuts() == [rf"Desktop\{OLD_NAME}.lnk", rf"Programs\{OLD_NAME}.lnk"]
    leave_old_things(OLD, old)
    process = pc.launch(rf"Local\{OLD}.app", exe=old)
    until(lambda: pc.desk.windows(["작업 상태창"]), "예전 앱이 켜짐")
    assert pc.install() == 0
    assert pc.left(process, 1) == 7, "예전 앱에 꺼 달라고 부탁해야 한다"
    pc.one()
    assert not old.parent.exists() and pc.shortcuts() == BOTH
    assert not values(rf"{SOFTWARE}\winterproject\{OLD_NAME}")
    assert values(RUN_KEY) == {ID: f'"{EXE}"'}, values(RUN_KEY)
    s = pc.settings()
    assert (s["mode"], s["nudge"], s["lang"]) == ("B", -24, "en"), s
    linked(ID, EXE)
    linked(OLD, EXE)


def test_replaces_an_earlier_id(pc):
    """공개 전의 시험판이 깔려 켜져 있는 PC. 같은 폴더에서 바뀌고, 상태창도 설치된 앱도 하나다. 자동 시작은 켜 둔 사람만 켜진다."""
    for autostart in (True, False):
        assert pc.install("early", "/S") == 0
        assert pc.entries() == {NAME: "0.2.0-beta.8"} and values(rf"{SOFTWARE}\gtearly\{NAME}")[""] == str(EXE.parent)
        leave_old_things(EARLY, EXE, autostart)
        process = pc.launch(rf"Local\{OLD}.app", exe=EXE)
        until(lambda: pc.desk.windows(["작업 상태창"]), "시험판이 켜짐")
        assert pc.install() == 0
        pc.left(process, 1)
        pc.one()
        assert pc.entries() == {NAME: VERSION} and pc.shortcuts() == BOTH
        assert values(RUN_KEY) == ({ID: f'"{EXE}"'} if autostart else {}), values(RUN_KEY)
        s = pc.settings()
        assert (s["mode"], s["nudge"], s["lang"]) == ("B", -24, "en"), s
        linked(ID, EXE)
        linked(EARLY, EXE)
        pc.close()
        PC.__init__(pc, pc.desk, pc.files)


def test_leftovers_of_a_deleted_app(pc):
    """폴더를 손으로 지워 등록만 남은 PC. 예전 이름의 것은 목록에서 빠지고, 새 이름의 것은 처음처럼 안내부터 나온다."""
    assert pc.first() == 0
    pc.one()
    pc.close()
    shutil.rmtree(EXE.parent)
    for f in BOTH:
        (BOX / f).unlink()
    winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{UNINSTALL}\{OLD_NAME}", winreg.REG_SZ, "")
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, rf"{UNINSTALL}\{OLD_NAME}") as h:
        winreg.SetValueEx(h, "UninstallString", 0, winreg.REG_SZ, f'"{PLACE["$LOCALAPPDATA"] / OLD_NAME}\\uninstall.exe"')
    before = pc.state()
    setup = pc.open()
    pc.press(setup, CANCEL)
    assert pc.left(setup) == 1 and pc.state() == before
    assert pc.first() == 0
    pc.one()
    assert pc.shortcuts() == BOTH


def test_uninstall(pc):
    """켜 둔 채 제거해도 앱이 꺼지고, 자동 시작과 확장 연결 등록까지 없어진다. 다른 프로그램의 등록은 남는다."""
    def remove(*args):
        # 확장을 연결해 둔 브라우저가 켜져 있으면 창 없는 중계도 같은 실행 파일을 잡고 있다
        relay = subprocess.Popen([EXE, "manifest.json", GECKO], stdin=subprocess.PIPE, stdout=subprocess.PIPE, creationflags=NO_WINDOW)
        assert relay.stdout.read(4), "중계가 앱에 연결됨"
        start = time.time()
        assert pc.left(pc.launch("/S", *args, exe=EXE.with_name("uninstall.exe"))) == 0
        until(lambda: not EXE.parent.exists() and not pc.entries(), "제거")
        assert time.time() - start < 10, f"제거에 {time.time() - start:.0f}초"
    def fill():
        pc.first()
        pc.pill()
        pc.ev("await __TAURI__.core.invoke('probe_click', { id: 'autostart' })")
        for name in (ID, OLD, EARLY):
            winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\{name}", winreg.REG_SZ, str(LOCAL / f"{name}-host-firefox.json"))
        winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\com.example.other", winreg.REG_SZ, r"C:\other\host.json")
        for id, folder in ((EARLY, EXE.parent), (FORK, BOX / "Mine")):
            ROAMING.with_name(id).mkdir(exist_ok=True)
            winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\{id.split('.')[2]}\{NAME}", winreg.REG_SZ, str(folder))
        winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\Google\Chrome\NativeMessagingHosts\{OLD}", winreg.REG_SZ, str(LOCAL.with_name(OLD) / "host-chromium.json"))
        until(lambda: values(RUN_KEY), "자동 시작")
        pc.ev("await __TAURI__.core.invoke('probe_click', { id: 'mode:B' })")
        ROAMING.with_name(OLD).mkdir(exist_ok=True)
        (ROAMING.with_name(OLD) / "settings.json").write_text("{}")
    fill()
    remove()
    assert not pc.pids() and not pc.desk.windows() and pc.shortcuts() == [] and values(RUN_KEY) == {}
    for name in (ID, OLD, EARLY):
        assert not values(rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\{name}"), name
    assert values(rf"{SOFTWARE}\Mozilla\NativeMessagingHosts\com.example.other"), "다른 프로그램의 등록"
    assert values(rf"{SOFTWARE}\Google\Chrome\NativeMessagingHosts\{OLD}"), "예전 앱을 가리키는 등록은 이 앱의 것이 아니다"
    assert (ROAMING / "settings.json").exists() and ROAMING.with_name(EARLY).exists(), "설정은 고른 사람만 지운다"
    # 설정까지 지우면 예전 ID의 설정도 남기지 않는다. 남으면 다시 설치했을 때 되살아난다.
    fill()
    remove("/DELETEAPPDATA")
    until(lambda: not any(ROAMING.with_name(id).exists() for id in (ID, OLD, EARLY)), "설정까지 지움")
    assert ROAMING.with_name(FORK).exists() and values(rf"{SOFTWARE}\gtfork\{NAME}"), "다른 폴더에 깔린 비슷한 앱의 것은 남긴다"
    assert not values(rf"{SOFTWARE}\gtearly\{NAME}")


TESTS = [test_first_time, test_cancel, test_finish, test_languages, test_silent, test_old_webview2, test_again_while_running, test_updates_itself, test_after_a_copy_from_elsewhere, test_replaces_the_old_name, test_replaces_an_earlier_id, test_leftovers_of_a_deleted_app, test_uninstall]


def main():
    build()
    source = package()
    shutil.rmtree(BOX, ignore_errors=True)
    (BOX / "old").mkdir(parents=True)
    shutil.copy2(WORK / "target/debug/examples/old_app.exe", BOX / "old/taskbar-status.exe")
    want = {v: dict(version=v) for v in (VERSION, "9.0.0", "0.1.0")} | {lang: dict(lang=lang) for lang in WORDS}
    want |= {"old": dict(version="0.2.0-beta.6", old=True), "early": dict(version="0.2.0-beta.8", early=True)}
    with ThreadPoolExecutor() as pool:
        files = dict(zip(want, pool.map(lambda options: setup(source, **options), want.values())))
    desk, failed = Desktop(), 0
    for t in TESTS:
        if sys.argv[1:] and t.__name__ not in sys.argv[1:]:
            continue
        pc, start = PC(desk, files), time.time()
        try:
            t(pc)
            print(f"ok   {t.__name__} {time.time() - start:.1f}s", flush=True)
        except Exception:
            failed += 1
            print(f"FAIL {t.__name__}", flush=True)
            traceback.print_exc()
        pc.close()
    clean()
    forget(THEME)
    shutil.rmtree(BOX, ignore_errors=True)
    print("setup", "OK" if not failed else f"FAILED {failed}")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
