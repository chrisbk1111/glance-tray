"""Firefox용 확장 프로그램을 Mozilla에 낼 zip으로 묶는다: python scripts/firefox_zip.py
extension/의 코드를 그대로 넣고, manifest.json에서 Chrome에서만 쓰는 항목만 뺀다. 결과는 release/mozilla/에 생긴다."""
import json
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "extension"
CODE = ["background.js", "bridge.js", "page.js", "welcome.html", "welcome.js", "icons/16.png", "icons/32.png", "icons/48.png", "icons/128.png",
        "_locales/en/messages.json", "_locales/ko/messages.json"]


def files():
    manifest = json.loads((SOURCE / "manifest.json").read_text(encoding="utf-8"))
    del manifest["key"], manifest["minimum_chrome_version"], manifest["background"]["service_worker"]
    # 설치하기 전에 열어 둔 탭에 직접 넣을 때만 쓴다. Firefox는 스스로 넣는다.
    manifest["permissions"].remove("scripting")
    out = {"manifest.json": (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode()}
    return out | {f: (SOURCE / f).read_bytes() for f in CODE}


def main():
    pack = files()
    out = ROOT / "release/mozilla" / f"glance-tray-firefox-{json.loads(pack['manifest.json'])['version']}.zip"
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w") as z:
        for name, data in pack.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)   # 다시 만들어도 같은 파일
    print(out, out.stat().st_size)


if __name__ == "__main__":
    main()
