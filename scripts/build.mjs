// 설치 파일을 만든다: npm run build
// Rust는 소스가 있던 폴더를 실행 파일 안에 적어 둔다. 빌드한 사람의 Windows 사용자 이름이 남지 않게 짧은 이름으로 바꾼다.
import { spawnSync } from 'node:child_process';
import { homedir } from 'node:os';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const { CARGO_HOME, RUSTUP_HOME, CARGO_ENCODED_RUSTFLAGS, RUSTFLAGS } = process.env;
// 여러 개가 맞으면 뒤에 적은 것이 쓰인다
const names = [[homedir(), '~'], [CARGO_HOME, 'cargo'], [RUSTUP_HOME, 'rustup'], [root, 'glance-tray']].filter(([path]) => path);
const flags = CARGO_ENCODED_RUSTFLAGS?.split('\x1f') ?? RUSTFLAGS?.split(' ').filter(Boolean) ?? [];
flags.push(...names.map(([path, name]) => `--remap-path-prefix=${path}=${name}`));

const cli = resolve(root, 'node_modules/@tauri-apps/cli/tauri.js');
const { status } = spawnSync(process.execPath, [cli, 'build', ...process.argv.slice(2)], {
  cwd: root, stdio: 'inherit', env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') },
});
process.exit(status ?? 1);
