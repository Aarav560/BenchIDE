// Builds the Windows installer with Arduino's own tools inside: `npm run installer` in app/.
// Off Windows it needs `makensis`, `unzip` and the x86_64-pc-windows-gnu target.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const windows = process.platform === 'win32';
const target = windows ? 'x86_64-pc-windows-msvc' : 'x86_64-pc-windows-gnu';
const root = fileURLToPath(new URL('..', import.meta.url));
const folder = `${root}target/tools`;
const from = 'https://downloads.arduino.cc/';
// Fixed versions and contents. A changed download stops the build.
const TOOLS = [
  ['arduino-cli', 'arduino-cli/arduino-cli_1.6.1_Windows_64bit.zip', 'arduino-cli.exe', 'af2575009a30a0e7963985322857c8ec2439f8ed026c06f293219ee314f99d87'],
  ['arduino-language-server', 'arduino-language-server/arduino-language-server_0.7.7_Windows_64bit.zip', 'arduino-language-server.exe', '1b034b53b13df7e5126eccfae9b6bbfa2b99d72ebdd888812713db8347eebfea'],
  ['clangd', 'tools/clangd_14.0.0_Windows_64bit.tar.bz2', 'clang_Windows_64bit/clangd.exe', '7768d34c9669de8b54f58ca8d03395babfc320f621b2a2bfb80e82b5732968e1'],
];

for (const [name, path, inside, hash] of TOOLS) {
  const dir = `${folder}/${name}`;
  const archive = `${dir}/${path.split('/').pop()}`;
  mkdirSync(dir, { recursive: true });
  if (!existsSync(archive)) {
    console.log(`Downloading ${name}`);
    // curl is part of Windows 10 and later, and it follows the proxy settings that Node ignores.
    execFileSync('curl', ['-sSfL', '-o', archive, from + path], { stdio: 'inherit' });
  }
  const found = createHash('sha256').update(readFileSync(archive)).digest('hex');
  if (found !== hash) throw new Error(`${archive} is not the file this was tested with (SHA-256 ${found}). Delete it to download it again.`);
  // The tar of Windows reads zip files too.
  if (path.endsWith('.zip') && !windows) execFileSync('unzip', ['-qo', archive, '-d', dir]);
  else execFileSync('tar', ['-xf', archive, '-C', dir]);
  // Tauri wants the target in the name and installs the program without it, beside the app.
  copyFileSync(`${dir}/${inside}`, `${folder}/${name}-${target}.exe`);
}

// Our own benchmark command, so that boards can be timed without building anything.
execFileSync('cargo', ['build', '--release', '--package', 'benchctl', '--target', target], { cwd: root, stdio: 'inherit' });
copyFileSync(`${root}target/${target}/release/benchctl.exe`, `${folder}/benchctl-${target}.exe`);

const config = `${folder}/installer.json`;
writeFileSync(config, JSON.stringify({
  bundle: {
    externalBin: [...TOOLS.map(([name]) => name), 'benchctl'].map((name) => `${folder}/${name}`),
    resources: { [`${root}LICENSE`]: 'LICENSE.txt', [`${root}docs/THIRD-PARTY.md`]: 'THIRD-PARTY.md' },
  },
}));
execFileSync(process.execPath, [`${root}app/node_modules/@tauri-apps/cli/tauri.js`, 'build', '--target', target, '--config', config], { cwd: `${root}app`, stdio: 'inherit' });
