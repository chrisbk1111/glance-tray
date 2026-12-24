"""올리기 전에 개인 정보가 남았는지 본다: python scripts/privacy.py 낱말파일 [더 볼 파일이나 폴더…]

찾을 말(이름, 이메일, PC 이름 등)은 이 저장소에 적지 않는다. 저장소 밖의 텍스트 파일에 한 줄에 하나씩 적어 넘긴다.
저장소에 올라갈 파일(.gitignore를 뺀 것)은 늘 보고, 빌드한 exe나 zip은 뒤에 적는다. 대소문자를 가리지 않고, 실행 파일에 쓰이는 UTF-16으로 적힌 것과 zip 속도 본다.
낱말과 상관없이 사용자 폴더 경로, 이메일 주소, 비밀 키와 토큰, 그림에 붙은 메타데이터도 찾는다."""
import io, os, re, subprocess, sys, tempfile, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# 시험에서 지어낸 사용자 이름
FAKE = rb"(?:a|someone|<[^>]+>|%\w+%)"
COMMON = {
    "사용자 폴더 경로": re.compile(rb"[a-z]:[\\/]{1,4}users[\\/]{1,4}(?!" + FAKE + rb"[\\/\"'`)\s])[^\\/\"'<>|\s\0]+", re.I),
    # 확장 프로그램의 id(…@아이디.github.io)와 example.com은 이메일이 아니다. foxsec@mozilla.com은 Mozilla의 서명에 든 주소다.
    "이메일": re.compile(rb"\b(?!foxsec@mozilla\.com)[\w.+-]{2,}@(?!(?:www\.)?example\.)(?![\w-]+\.github\.io\b)[\w-]+(?:\.[\w-]+)*\.(?:com|net|org|io|kr|dev|me)\b", re.I),
    "비밀 키": re.compile(rb"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
    "토큰": re.compile(rb"\b(?:gh[pousr]_\w{30,}|github_pat_\w{30,}|sk-[\w-]{30,}|AKIA[0-9A-Z]{16})\b"),
}
# 외부 라이선스에는 그 코드를 만든 사람들의 이메일이 그대로 있어야 한다
CREDITS = {"THIRD-PARTY-LICENSES.txt"}
PNG_OK = {b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"sRGB", b"gAMA", b"cHRM", b"pHYs", b"sBIT"}


def uploads():
    """git이 올릴 파일. 저장소가 아니면 임시 폴더를 저장소처럼 써서 목록만 뽑는다."""
    git = lambda *a: subprocess.run(["git", "-c", "core.quotepath=off", *a], cwd=ROOT, capture_output=True, check=True).stdout
    listing = ["ls-files", "-z", "--cached", "--others", "--exclude-standard"]
    if (ROOT / ".git").exists():
        out = git(*listing)
    else:
        with tempfile.TemporaryDirectory() as d:
            git(f"--git-dir={d}", "init", "-q")
            out = git(f"--git-dir={d}", f"--work-tree={ROOT}", *listing)
    return [ROOT / f for f in sorted(set(out.decode().split("\0"))) if f]


def chunks(png):
    at = 8
    while at + 8 <= len(png):
        size, kind = int.from_bytes(png[at:at + 4], "big"), png[at + 4:at + 8]
        yield kind
        at += 12 + size


def look(name, data, words):
    """[(어디, 무엇)]"""
    base, found = name.replace("\\", "/").rsplit("/", 1)[-1], []
    # UTF-16은 짝수·홀수 어느 자리에서 시작해도 읽히게 0만 뺀다
    texts = [data] + ([data.replace(b"\0", b"")] if b"\0" in data else [])
    for text in texts:
        low = text.lower()
        found += [f"낱말 {i + 1}번째 줄" for i, w in enumerate(words) if w and any(x.lower() in low for x in (w.lower().encode(), w.lower().encode("utf-16-le").replace(b"\0", b"")))]
        for what, pattern in COMMON.items():
            if not (what == "이메일" and base in CREDITS):
                found += [f"{what}: {m[0][:60].decode('utf-8', 'replace')}" for m in pattern.finditer(text)]
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        found += [f"그림 메타데이터 {k.decode()}" for k in chunks(data) if k not in PNG_OK]
    if data[:3] == b"\xff\xd8\xff" and (b"Exif\0" in data or b"ns.adobe.com/xap" in data):
        found.append("사진 메타데이터")
    found = [(name, f) for f in dict.fromkeys(found)]
    if data[:4] == b"PK\x03\x04":
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            for i in z.infolist():
                found += look(f"{name} > {i.filename}", z.read(i), words)
    return found + [(name, f"파일 이름, 낱말 {i + 1}번째 줄") for i, w in enumerate(words) if w and w.lower() in name.lower()]


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    if Path(sys.argv[1]).resolve().is_relative_to(ROOT):
        sys.exit("낱말 파일은 저장소 밖에 두세요.")
    words = Path(sys.argv[1]).read_text(encoding="utf-8-sig").splitlines()
    words = [w.strip() if not w.startswith("#") else "" for w in words]
    files = uploads()
    found = [x for f in files for x in look(f.relative_to(ROOT).as_posix(), f.read_bytes(), words)]
    for extra in map(Path, sys.argv[2:]):
        for f in sorted(p for p in extra.rglob("*") if p.is_file()) if extra.is_dir() else [extra]:
            files.append(f)
            found += look(f.relative_to(extra.parent).as_posix(), f.read_bytes(), words)
    for name, what in found:
        print(f"{name}: {what}")
    print(f"파일 {len(files)}개, 찾은 것 {len(found)}개")
    sys.exit(bool(found))


if __name__ == "__main__":
    main()
