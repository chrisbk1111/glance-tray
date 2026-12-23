"""시험을 한 번에 돌린다: Rust 시험, 문구 시험, 화면 시험(설치된 Edge와 Chrome), 앱을 숨은 데스크톱에서 켜 보는 시험, 설치 프로그램을 돌려 보는 시험.

    npm test                 전부
    npm test -- --no-app     앱을 켜 보고 설치해 보는 시험은 빼고 (처음에는 그 시험의 빌드가 몇 분 걸린다)

화면 시험은 창 없는 브라우저에서 돌고, 어느 시험도 소리를 내거나 마우스·키보드를 움직이지 않는다."""
import os, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from _browser import installed
from _cargo import cargo

HERE = Path(__file__).resolve().parent
ENV = dict(os.environ, PYTHONIOENCODING="utf-8")
# 움직임의 시간을 재는 시험. PC가 바쁘면 늦어져 실패하므로 다른 시험이 끝난 뒤 둘씩만 돌린다.
TIMED = {"draw_ui", "flow_ui", "ride_ui"}


def run(name, command, cwd=HERE.parent, env=ENV):
    start = time.time()
    r = subprocess.run(command, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, creationflags=0x08000000)
    out = r.stdout.decode("utf-8", "replace")
    print(f"{'ok  ' if r.returncode == 0 else 'FAIL'} {name} ({time.time() - start:.0f}초)", flush=True)
    return name, r.returncode, out


def main():
    exe, env = cargo()
    channels = [c for c in ("msedge", "chrome") if installed(c)]
    if not channels:
        sys.exit("Edge나 Chrome이 필요합니다.")
    jobs = [("Rust", [exe, "test", "--lib"], HERE.parent / "src-tauri", env)]
    jobs += [("문구", [sys.executable, str(HERE / "strings_test.py")])]
    jobs += [(f"{f.stem} {c}", [sys.executable, str(f), c]) for f in sorted(HERE.glob("*_ui.py")) for c in channels]
    timed = [j for j in jobs if j[0].split()[0] in TIMED]
    results = []
    for group, at_once in ([j for j in jobs if j not in timed], max(2, min(8, (os.cpu_count() or 4) // 2))), (timed, 2):
        with ThreadPoolExecutor(at_once) as pool:
            results += pool.map(lambda j: run(*j), group)
    if "--no-app" not in sys.argv:
        results.append(run("앱 켜 보기", [sys.executable, str(HERE / "app_test.py")]))
        results.append(run("설치해 보기", [sys.executable, str(HERE / "setup_test.py")]))
    bad = [r for r in results if r[1]]
    for name, _, out in bad:
        print(f"\n===== {name}\n{out[-6000:]}")
    print(f"\n{len(results)}개 묶음 중 {len(results) - len(bad)}개 통과")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
