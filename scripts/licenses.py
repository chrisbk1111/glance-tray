"""앱에 들어가는 외부 코드의 목록과 라이선스 전문을 THIRD-PARTY-LICENSES.txt로 만든다. 의존성을 바꾸면 다시 돌린다.

    python scripts/licenses.py

배포 파일에 전문이 빠져 있는 것은 저장소에서 받아 scripts/licenses에 넣어 두었다."""
import json, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tests"))
from _cargo import cargo

exe, env = cargo()
meta = json.loads(subprocess.run([exe, "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"],
                                 cwd=ROOT / "src-tauri", env=env, capture_output=True, check=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
# 실행 파일에 들어가는 것만: 빌드할 때나 시험할 때만 쓰는 것과, 컴파일 중에만 도는 매크로는 뺀다
is_macro = lambda p: any("proc-macro" in t["kind"] for t in p["targets"])
seen, todo = set(), [meta["resolve"]["root"]]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"]) and not is_macro(packages[d["pkg"]])]
seen.discard(meta["resolve"]["root"])
used = sorted((packages[i] for i in seen), key=lambda p: (p["name"].lower(), p["version"]))

EXTRA = {
    "webview2-com": "webview2-com.txt",
    "webview2-com-sys": "webview2-com.txt",
}
SAME_AS = {"alloc-stdlib": "alloc-no-stdlib", "selectors": "cssparser"}      # 같은 저장소이거나 같은 라이선스 전문
texts, missing, homes = {}, [], {}
for p in used:
    folder = Path(p["manifest_path"]).parent
    files = [f for f in sorted(folder.rglob("*")) if f.is_file() and f.suffix.lower() in ("", ".md", ".txt", ".mit", ".apache", ".html")
             and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"))]
    if p["name"] in EXTRA:
        files.append(ROOT / "scripts/licenses" / EXTRA[p["name"]])
    homes[p["name"]] = files = files or homes.get(SAME_AS.get(p["name"]), [])
    for f in files:
        body = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
        texts.setdefault(body, []).append(f"{p['name']} {p['version']}")
    if not files:
        missing.append(p)

# webview2-com-sys가 함께 묶는 Microsoft의 WebView2Loader
sdk = ROOT / "scripts/licenses/Microsoft WebView2 SDK 1.0.3650.58.txt"
texts[sdk.read_text(encoding="utf-8").strip()] = ["Microsoft WebView2 SDK (WebView2Loader) 1.0.3650.58"]

line = "=" * 78
out = [f"Glance Tray에 들어 있는 외부 코드 ({len(used)}개)", "Third-party software included in Glance Tray", line, ""]
out += [f"{p['name']} {p['version']} — {p['license'] or '표기 없음'} — {p['repository'] or 'https://crates.io/crates/' + p['name']}" for p in used]
out += ["Microsoft WebView2 SDK (WebView2Loader) 1.0.3650.58 — BSD 방식 — https://www.nuget.org/packages/Microsoft.Web.WebView2",
        "Rust 표준 라이브러리 — MIT OR Apache-2.0 — https://github.com/rust-lang/rust"]
out += ["", "MPL-2.0인 것은 고치지 않고 그대로 썼으며, 소스는 위 주소와 https://crates.io 에서 받을 수 있다."]
if missing:
    out += ["", "아래는 배포 파일에 라이선스 전문이 들어 있지 않아 표기만 적는다.", *(f"- {p['name']} {p['version']}: {p['license']}, {', '.join(p['authors']) or '만든 사람 표기 없음'}" for p in missing)]
for body, names in sorted(texts.items(), key=lambda t: t[1][0].lower()):
    out += ["", line, ", ".join(dict.fromkeys(names)), line, "", body]
(ROOT / "THIRD-PARTY-LICENSES.txt").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
kinds = {}
for p in used:
    kinds.setdefault(p["license"], []).append(p["name"])
for k, v in sorted(kinds.items(), key=lambda t: -len(t[1])):
    print(len(v), k, "" if len(v) > 8 else v)
print("전문 없음:", [p["name"] for p in missing])
