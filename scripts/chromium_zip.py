"""Chrome 웹 스토어와 Edge 추가 기능에 낼 zip을 만든다: python scripts/chromium_zip.py
두 곳에 같은 파일을 낸다. extension/의 코드를 그대로 넣고 manifest.json만 줄인다. 결과는 release/chrome-edge/에 생긴다."""
import json
import zipfile

from firefox_zip import CODE, ROOT, SOURCE


def files():
    manifest = json.loads((SOURCE / "manifest.json").read_text(encoding="utf-8"))
    # 스토어는 key가 든 새 항목을 받지 않고 ID를 스스로 정한다. 정해진 ID는 link.rs의 CHROMIUM_IDS에 넣는다.
    del manifest["key"], manifest["background"]["scripts"], manifest["browser_specific_settings"]
    # 탭의 제목과 주소는 <all_urls>만으로 읽힌다. 스토어는 꼭 필요한 권한만 받는다.
    manifest["permissions"].remove("tabs")
    out = {"manifest.json": (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode()}
    return out | {f: (SOURCE / f).read_bytes() for f in CODE}


def main():
    pack = files()
    out = ROOT / "release/chrome-edge" / f"glance-tray-chrome-edge-{json.loads(pack['manifest.json'])['version']}.zip"
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w") as z:
        for name, data in pack.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)   # 다시 만들어도 같은 파일
    print(out, out.stat().st_size)


if __name__ == "__main__":
    main()
