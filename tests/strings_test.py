"""문구 시험: 빠진 번역, 없는 문구, 안 쓰는 문구, src/strings.js를 거치지 않고 화면에 나오는 한국어, 서로 다른 이름·ID·버전을 찾는다."""
import json
import re
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HANGUL = re.compile("[ㄱ-ㅎㅏ-ㅣ가-힣]")
OWN_NAME = {"menu.language", "menu.language-ko", "menu.language-en"}   # 언어 이름은 어느 언어에서나 그 언어로 쓴다
PAGES = [ROOT / "src/index.html", ROOT / "src/about.html", ROOT / "src/connect.html"]
HOLES = re.compile(r"\{[\w-]+\}")


def strings():
    text = (ROOT / "src/strings.js").read_text(encoding="utf-8")
    pairs = json.loads(text[text.index("{"):text.rindex("}") + 1], object_pairs_hook=list)
    assert len(dict(pairs)) == len(pairs), "같은 이름이 두 번 나온다"
    return dict(pairs)


def code(path):
    """주석을 뺀 코드. Rust는 시험도 뺀다."""
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".rs":
        text = text.split("#[cfg(test)]\nmod ")[0]
    text = re.sub(r"/\*.*?\*/|<!--.*?-->", lambda m: "\n" * m[0].count("\n"), text, flags=re.S)
    return re.sub(r"(^|\s)//.*$", r"\1", text, flags=re.M)


def test_translations(all):
    for key, (ko, en) in all.items():
        assert ko.strip() == ko and en.strip() == en and ko and en, key
        assert sorted(HOLES.findall(ko)) == sorted(HOLES.findall(en)), f"{key}: 채울 자리가 다르다"
        if key not in OWN_NAME:
            assert not HANGUL.search(en), f"{key}: 영어에 한국어가 남았다"
        # 채우는 이름 뒤의 조사는 받침에 따라 달라져 틀리기 쉽다
        assert not re.search(r"\}(을|를|이|가|은|는|와|과|으로|로)(\s|$)", ko), f"{key}: 조사"


def test_every_string_is_used(all):
    places = [*PAGES, *(ROOT / "src-tauri/src").glob("*.rs")]
    text = {p.name: code(p) for p in places}
    used = set()
    for name, body in text.items():
        used |= {k for q in ("'", '"') for k in re.findall(rf"{q}([a-z0-9.-]+){q}", body) if k in all}
        for key in re.findall(r"""\btr\(\s*['"]([^'"]+)['"]\s*[,)]|data-tr(?:-label)?="([^"]+)\"""", body):
            assert (key[0] or key[1]) in all, f"{name}: 없는 문구 {key}"
    unused = {k for k in all if k not in used and not k.startswith("site.")}
    assert not unused, f"안 쓰는 문구: {unused}"


def test_no_text_outside(all):
    # 화면에 나오지 않는 것: 기록 파일, 프로그램 오류, 다른 프로그램의 글자를 알아보는 낱말
    hidden = re.compile(r"log::log\(|\.expect\(|\bErr\(|\.ok_or\(|has\(&\[|=> 0,|\"플레이어\"|const doneTitle|설치 방법\.txt")
    for path in [*PAGES, *(ROOT / "src-tauri/src").glob("*.rs"), *(ROOT / "extension").glob("*.js")]:
        for i, line in enumerate(code(path).split("\n"), 1):
            assert not HANGUL.search(line) or hidden.search(line), f"{path.name}:{i} {line.strip()}"


def test_extension(texts):
    """확장 프로그램의 이름과 설명도 두 언어로 나온다."""
    ext = ROOT / "extension"
    manifest = json.loads((ext / "manifest.json").read_text(encoding="utf-8"))
    assert manifest["default_locale"] == "en"
    words = {lang: json.loads((ext / f"_locales/{lang}/messages.json").read_text(encoding="utf-8")) for lang in ("ko", "en")}
    assert words["ko"].keys() == words["en"].keys()
    shown = [manifest["name"], manifest["description"], manifest["action"]["default_title"]]
    page = (ext / "welcome.html").read_text(encoding="utf-8")
    used = {k[6:-2] for k in shown} | set(re.findall(r'data-i18n="(\w+)"', page))
    assert words["en"].keys() == used, words["en"].keys() ^ used
    for lang, line in zip(("ko", "en"), texts["connect.agree"]):      # 연결 창에 적은 버튼 이름이 확장의 것과 같다
        assert words[lang]["agree"]["message"] in line, line
    name = manifest["name"][6:-2]       # 이름은 두 언어에서 같다. test_names가 본다
    for key in words["en"].keys() - {name}:
        assert HANGUL.search(words["ko"][key]["message"]) and not HANGUL.search(words["en"][key]["message"]), key
    # Chrome 웹 스토어의 제한
    assert all(len(w[k[6:-2]]["message"]) <= n for w in words.values() for k, n in zip(shown, (75, 132, 1000)))
    # 앱이 꺼내 놓는 파일 목록에 빠진 것이 없다
    link = (ROOT / "src-tauri/src/link.rs").read_text(encoding="utf-8")
    for p in ext.rglob("*"):
        if p.is_file():
            assert f'("{p.relative_to(ext).as_posix()}", include_bytes!' in link, f"link.rs의 FILES에 없음: {p.name}"


def test_names(_):
    """이름, 앱 ID, 버전은 tauri.conf.json에서 정한다. 거기서 받아 쓰지 못해 따로 적은 곳이 어긋나지 않았는지 본다. (docs/이름 바꾸기.md)"""
    read = lambda f: (ROOT / f).read_text(encoding="utf-8")
    conf, manifest = json.loads(read("src-tauri/tauri.conf.json")), json.loads(read("extension/manifest.json"))
    name, id, version = conf["productName"], conf["identifier"], conf["version"]
    # 네이티브 메시징의 이름 규칙(Chrome, Firefox)과 Firefox 확장 id 규칙
    assert re.fullmatch(r"[a-z0-9_]+(\.[a-z0-9_]+)*", id), id
    assert re.fullmatch(r"[A-Za-z0-9-._]*@[A-Za-z0-9-._]+", manifest["browser_specific_settings"]["gecko"]["id"])
    assert f"const HOST = '{id}';" in read("extension/background.js")
    assert {w["title"] for w in conf["app"]["windows"]} == {name} == {conf["bundle"]["shortDescription"]}
    assert f"<title>{name}</title>" in read("src/index.html")
    for lang in ("ko", "en"):
        words = json.loads(read(f"extension/_locales/{lang}/messages.json"))
        assert words[manifest["name"][6:-2]]["message"] == name and name in words[manifest["description"][6:-2]]["message"], lang
    for f in ("README.md", "README.ko.md"):       # GitHub는 올린 파일 이름의 빈칸을 점으로 바꾼다
        assert read(f).startswith(f"# {name}\n") and f"{name.replace(' ', '.')}_…_x64-setup.exe" in read(f), f
    for f in ("extension/How to install.txt", "extension/설치 방법.txt", "THIRD-PARTY-LICENSES.txt", "scripts/licenses.py"):
        assert name in read(f), f
    # 만든 사람(깃허브 아이디)은 홈페이지 주소에서 정한다
    owner = re.fullmatch(r"https://github\.com/([A-Za-z0-9-]+)/glance-tray", conf["bundle"]["homepage"])[1]
    assert id == f"io.github.{owner}.taskbarstatus" and conf["bundle"]["publisher"] == owner
    assert manifest["browser_specific_settings"]["gecko"]["id"] == f"taskbar-status@{owner}.github.io"
    # 후원 주소는 앱(about.rs)과 저장소의 Sponsor 버튼, README 두 개가 같다
    fund = dict(line.split(": ") for line in read(".github/FUNDING.yml").split("\n") if line)
    pages = [f"https://github.com/sponsors/{fund['github']}", f"https://buymeacoffee.com/{fund['buy_me_a_coffee']}"]
    assert fund["github"] == owner and re.findall(r'\("[^"]+", "(https://[^"]+)"\)', read("src-tauri/src/about.rs")) == pages, pages
    for f in ("README.md", "README.ko.md"):
        assert all(re.search(rf'(\]\(|href="){re.escape(p)}[)"]', read(f)) for p in pages), f
    cargo, credit = read("src-tauri/Cargo.toml"), f"Copyright (c) 2026 {owner}"
    assert f'authors = ["{owner}"]' in cargo and f'repository = "{conf["bundle"]["homepage"]}"' in cargo
    assert 'license = "MIT"' in cargo and json.loads(read("package.json"))["license"] == conf["bundle"]["license"] == "MIT"
    assert credit in read("LICENSE") and conf["bundle"]["copyright"] == credit and json.loads(read("package.json"))["author"] == owner
    package, lock = json.loads(read("package.json")), json.loads(read("package-lock.json"))
    assert version == package["version"] == lock["version"] == lock["packages"][""]["version"]
    assert f'name = "taskbar-status"\nversion = "{version}"' in read("src-tauri/Cargo.toml") and f'name = "taskbar-status"\nversion = "{version}"' in read("src-tauri/Cargo.lock")
    # 다른 아이디로 적은 주소나 ID가 남지 않았다. 시험에서 쓰는 가짜는 gt나 ts로 시작한다.
    skip = {"node_modules", "target", "gen", "release", "backups", "private", "__pycache__"}
    for f in ROOT.rglob("*"):
        if f.is_file() and f.suffix not in (".png", ".ico", ".icns", ".xpi") and not skip & set(f.relative_to(ROOT).parts):
            for m in re.finditer(r"github\.com/([A-Za-z0-9-]+)/glance-tray|io\.github\.([A-Za-z0-9-]+)\.taskbarstatus|taskbar-status@([A-Za-z0-9-]+)\.github\.io", f.read_text(encoding="utf-8")):
                found = next(filter(None, m.groups()))
                assert found == owner or re.match("gt|ts", found), f"{f.relative_to(ROOT)}: {found}"
    # 앱에 넣은 서명된 확장이 이 확장의 것이고, 서명이 들어 있다
    with zipfile.ZipFile(ROOT / "src-tauri/signed/extension.xpi") as z:
        assert json.loads(z.read("manifest.json"))["browser_specific_settings"]["gecko"]["id"] == manifest["browser_specific_settings"]["gecko"]["id"] and "META-INF/mozilla.rsa" in z.namelist()
    # 예전 이름이 남지 않았다 (안내문은 이름이 바뀐 것을 알려야 해서 뺀다)
    for f in [*PAGES, ROOT / "src/strings.js", *(p for p in (ROOT / "extension").rglob("*") if p.suffix in (".json", ".js"))]:
        assert not re.search("Taskbar Status|작업 표시줄 상태창", f.read_text(encoding="utf-8")), f.name


def test_for_mozilla(_):
    """Firefox에 낼 묶음. PC의 앱에 보내는 것도 Mozilla 정책에서는 '전송'이라 무엇을 보내는지 신고해야 한다. (scripts/firefox_zip.py)"""
    sys.path.insert(0, str(ROOT / "scripts"))
    from firefox_zip import files
    pack = files()
    ext = ROOT / "extension"
    assert set(pack) == {p.relative_to(ext).as_posix() for p in ext.rglob("*") if p.is_file() and p.suffix != ".txt"}, set(pack)
    manifest, source = json.loads(pack["manifest.json"]), json.loads((ROOT / "extension/manifest.json").read_text(encoding="utf-8"))
    for m in (manifest, source):
        gecko = m["browser_specific_settings"]["gecko"]
        # 재생 중인 탭의 주소, 제목·그림, 재생 상태와 다운로드 진행률
        assert set(gecko["data_collection_permissions"]["required"]) == {"browsingActivity", "websiteContent", "websiteActivity"}
        assert int(gecko["strict_min_version"].split(".")[0]) >= 140, "신고한 내용을 설치할 때 보여 주는 첫 버전"
    # Chrome에서만 쓰는 것은 뺀다. 이미 열린 탭에는 Firefox가 스스로 넣으므로 scripting 권한도 필요 없다.
    assert not {"key", "minimum_chrome_version"} & set(manifest) and manifest["background"] == {"scripts": ["background.js"]}
    assert set(manifest["permissions"]) == {"nativeMessaging", "tabs", "storage"} and source["version"] == manifest["version"]



def test_for_chrome(_):
    """Chrome 웹 스토어와 Edge에 낼 묶음 (scripts/chromium_zip.py)"""
    from chromium_zip import files
    from firefox_zip import files as firefox
    pack = files()
    assert set(pack) == set(firefox())
    manifest = json.loads(pack["manifest.json"])
    assert not {"key", "browser_specific_settings"} & set(manifest) and manifest["background"] == {"service_worker": "background.js"}
    assert set(manifest["permissions"]) == {"nativeMessaging", "scripting", "storage"} and manifest["optional_permissions"] == ["downloads"]
    for size, name in manifest["icons"].items():
        assert pack[name][:8] == b"\x89PNG\r\n\x1a\n" and int.from_bytes(pack[name][16:20], "big") == int.from_bytes(pack[name][20:24], "big") == int(size), name
    assert manifest["icons"].keys() >= {"16", "48", "128"}


if __name__ == "__main__":
    all_strings, bad = strings(), 0
    for test in (test_translations, test_every_string_is_used, test_no_text_outside, test_extension, test_names, test_for_mozilla, test_for_chrome):
        try:
            test(all_strings)
            print("ok  ", test.__name__)
        except (AssertionError, OSError, KeyError, ImportError) as e:
            bad += 1
            print("FAIL", test.__name__, repr(e))
    raise SystemExit(bad)
