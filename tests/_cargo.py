"""cargo를 찾는다. PATH에 없거나 rustup 기본 도구가 정해지지 않은 PC에서도 돌게 한다."""
import os, shutil, subprocess
from pathlib import Path


def cargo(target=None):
    """(cargo 경로, 환경 변수)"""
    env = dict(os.environ, PATH=str(Path.home() / ".cargo/bin") + os.pathsep + os.environ["PATH"])
    if target:
        env["CARGO_TARGET_DIR"] = str(target)
    exe = shutil.which("cargo", path=env["PATH"])
    if not exe:
        raise SystemExit("cargo를 찾지 못했습니다. https://rustup.rs 에서 Rust를 설치하세요.")
    run = lambda *a: subprocess.run([shutil.which("rustup", path=env["PATH"]) or "rustup", *a], env=env, capture_output=True, text=True, creationflags=0x08000000)
    try:
        if "RUSTUP_TOOLCHAIN" not in env and run("show", "active-toolchain").returncode:
            env["RUSTUP_TOOLCHAIN"] = run("toolchain", "list").stdout.split()[0]
    except (OSError, IndexError):
        pass        # rustup 없이 설치한 Rust
    return exe, env
