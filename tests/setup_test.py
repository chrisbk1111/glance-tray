"""설치 프로그램을 진짜로 돌려 보는 시험. app_test.py의 시험용 사본을 Tauri로 포장한 뒤, 설치 스크립트에서 폴더와 레지스트리 자리만
시험용으로 바꿔 다시 만들고, 화면에 보이지 않는 데스크톱에서 두 번 눌러 켠 것처럼 켠다. 이 PC에 설치되거나 남는 것은 없다.
처음 설치, 켜 둔 채 다시 설치, 새 버전과 예전 버전, 예전 이름의 앱이 깔린 PC, 제거를 본다. 어느 때든 상태창은 하나여야 한다.

    python tests/setup_test.py [시험 이름...]
"""
import json, os, re, shutil, socket, subprocess, sys, time, traceback, winreg
from pathlib import Path
from _cargo import cargo
from app_test import CONF, EARLY, FORK, ID, LOCAL, NAME, NO_WINDOW, OLD, REAL, ROAMING, ROOT, RUN_KEY, SOFTWARE, THEME, WORK, App, Desktop, build, clean, forget, leave_old_things, linked, until, values, u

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


def package():
    """시험용 사본을 Tauri로 포장해, 진짜 설치 파일과 같은 설치 스크립트를 얻는다"""
    _, env = cargo(WORK / "target")
    cli = ROOT / "node_modules/@tauri-apps/cli/tauri.js"
    r = subprocess.run(["node", str(cli), "bundle", "--debug", "--bundles", "nsis", "--ci"], cwd=WORK / "src-tauri", env=env, creationflags=NO_WINDOW, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if r.returncode:
        sys.exit("시험용 설치 파일을 만들지 못했습니다.\n" + r.stdout.decode("utf-8", "replace")[-3000:])
    return WORK / "target/debug/nsis/x64"


def setup(source, version=VERSION, old=False, early=False, exe=None):
    """설치 파일을 만든다. old: 이름을 바꾸기 전의 앱 (예전 훅을 쓰고, 앱 대신 old_app.exe가 들어 있다). early: 공개 전의 시험판 (앱 ID의 일부가 다르다)"""
    at = BOX / ("script-old" if old else "script-early" if early else f"script-{version}")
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
        f.write_text(s, encoding="utf-8-sig", newline="\n")
    assert used >= swaps.keys() - {REAL[1], 'HKCU "Software" ' if old else None}, swaps.keys() - used
    r = subprocess.run([MAKENSIS, "-V2", "-INPUTCHARSET", "UTF8", "-OUTPUTCHARSET", "UTF8", at / "installer.nsi"], cwd=at, capture_output=True, creationflags=NO_WINDOW)
    assert r.returncode == 0, (r.stdout + r.stderr).decode("utf-8", "replace")[-2000:]
    return out


class PC(App):
    """아무것도 깔리지 않은 시험용 PC"""
    def __init__(self, desk, files):
        clean()
        self.desk, self.files, self.exe = desk, files, EXE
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

    def install(self, what=VERSION, *args, seconds=60):
        """설치 파일을 연다. 아무것도 누르지 않아도 끝나야 한다."""
        process = self.launch(*args, exe=self.files[what])
        try:
            return self.left(process, seconds)
        finally:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True, creationflags=NO_WINDOW) if self.running(process) else None

    def running(self, process):
        from app_test import k
        return k.WaitForSingleObject(process.p, 0) != 0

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
        for exe in (EXE, BOX / "Dev/taskbar-status.exe"):
            self.exe = exe
            super().close()
        self.exe = EXE


BOTH = [rf"Desktop\{NAME}.lnk", rf"Programs\{NAME}.lnk"]


def test_first_time(pc):
    assert pc.install() == 0
    pc.one()
    assert WEBVIEW.exists(), "WebView2가 없는 PC에서는 받아서 설치해야 한다"
    assert pc.shortcuts() == BOTH and pc.entries() == {NAME: VERSION}
    assert values(RUN_KEY) == {}, "자동 시작은 고른 사람만"


def test_old_webview2(pc):
    """화면에 쓰는 CSS(light-dark)를 모르는 WebView2면 업데이트하고, 충분히 새것이면 그대로 둔다."""
    for version, old in (("122.0.2365.106", True), ("123.0.2420.47", False), ("143.0.3650.80", False)):
        winreg.SetValueEx(winreg.CreateKey(winreg.HKEY_CURRENT_USER, rf"{SOFTWARE}\Microsoft\EdgeUpdate\Clients\{{gtprobe}}"), "pv", 0, winreg.REG_SZ, version)
        assert pc.install() == 0
        pc.one()
        assert UPDATE.exists() == old, version
        assert not WEBVIEW.exists()
        UPDATE.unlink(missing_ok=True)


def test_again_while_running(pc):
    """같은 설치 파일을 또 열어도 상태창은 하나고, 설정과 자동 시작은 그대로다. 버전이 높거나 낮아도 같다."""
    pc.install()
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


def test_after_a_copy_from_elsewhere(pc):
    """설치하지 않고 켜 둔 같은 앱(개발용)이 있으면 그것도 끄고, 설치된 하나만 남는다"""
    dev = BOX / "Dev/taskbar-status.exe"
    shutil.copy2(WORK / "target/debug/taskbar-status.exe", dev)
    pc.exe = dev
    process = pc.launch()
    pc.pill()
    pc.exe = EXE
    assert pc.install() == 0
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
    """폴더를 손으로 지워 등록만 남은 PC. 예전 이름의 것은 목록에서 빠지고, 새 이름의 것은 처음처럼 설치된다."""
    pc.install("old", "/S")
    pc.install()
    pc.one()
    pc.close()
    shutil.rmtree(EXE.parent)
    for f in BOTH:
        (BOX / f).unlink()
    winreg.SetValue(winreg.HKEY_CURRENT_USER, rf"{UNINSTALL}\{OLD_NAME}", winreg.REG_SZ, "")
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, rf"{UNINSTALL}\{OLD_NAME}") as h:
        winreg.SetValueEx(h, "UninstallString", 0, winreg.REG_SZ, f'"{PLACE["$LOCALAPPDATA"] / OLD_NAME}\\uninstall.exe"')
    assert pc.install() == 0
    pc.one()
    assert pc.shortcuts() == BOTH


def test_uninstall(pc):
    """켜 둔 채 제거해도 앱이 꺼지고, 자동 시작과 확장 연결 등록까지 없어진다. 다른 프로그램의 등록은 남는다."""
    def remove(*args):
        assert pc.left(pc.launch("/S", *args, exe=EXE.with_name("uninstall.exe"))) == 0
        until(lambda: not EXE.parent.exists() and not pc.entries(), "제거")
    def fill():
        pc.install()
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


TESTS = [test_first_time, test_old_webview2, test_again_while_running, test_after_a_copy_from_elsewhere, test_replaces_the_old_name, test_replaces_an_earlier_id, test_leftovers_of_a_deleted_app, test_uninstall]


def main():
    build()
    source = package()
    shutil.rmtree(BOX, ignore_errors=True)
    (BOX / "old").mkdir(parents=True)
    shutil.copy2(WORK / "target/debug/examples/old_app.exe", BOX / "old/taskbar-status.exe")
    files = {v: setup(source, v) for v in (VERSION, "9.0.0", "0.1.0")} | {"old": setup(source, "0.2.0-beta.6", old=True), "early": setup(source, "0.2.0-beta.8", early=True)}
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
