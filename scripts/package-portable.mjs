// Run on Windows or macOS: node scripts/package-portable.mjs
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const platform = process.platform;
if (!['win32', 'darwin'].includes(platform)) throw new Error('Build on Windows or macOS for that platform.');
const run = (cmd, args, options = {}) => execFileSync(cmd, args, { cwd: root, stdio: 'inherit', ...options });
const revision = process.env.HK_SOURCE_REVISION || execFileSync('git', ['rev-parse', '--short=12', 'HEAD'], { cwd: root, encoding: 'utf8' }).trim();
if (!/^[a-f0-9]{7,40}$/.test(revision)) throw new Error('Invalid source revision');
const output = resolve(root, 'output', `HarnessKit-${platform}-${process.arch}-${revision}`);
mkdirSync(output, { recursive: true });
const config = resolve(output, 'portable-build.json');
writeFileSync(config, JSON.stringify({ bundle: { createUpdaterArtifacts: false } }));
const args = ['tauri', 'build', '--config', config];
if (platform === 'darwin') args.push('--bundles', 'app');
else args.push('--no-bundle', '--config', resolve(root, 'crates/hk-desktop/tauri.windows.conf.json'));
run('cargo', ['build', '--release', '-p', 'hk-cli'], { env: { ...process.env, MACOSX_DEPLOYMENT_TARGET: '12.0' } });
run('cargo', args, { env: { ...process.env, VITE_PORTABLE: 'true', MACOSX_DEPLOYMENT_TARGET: '12.0' } });
if (platform === 'darwin') {
  cpSync(resolve(root, 'target/release/bundle/macos/HarnessKit.app'), resolve(output, 'HarnessKit.app'), { recursive: true });
  cpSync(resolve(root, 'target/release/hk'), resolve(output, 'HarnessKit.app/Contents/MacOS/hk'));
  run('codesign', ['--force', '--deep', '--sign', '-', resolve(output, 'HarnessKit.app')]);
} else {
  cpSync(resolve(root, 'target/release/hk.exe'), resolve(output, 'hk.exe'));
  cpSync(resolve(root, 'target/release/hk-desktop.exe'), resolve(output, 'HarnessKit.exe'));
  cpSync(resolve(root, 'crates/hk-desktop/icons'), resolve(output, 'icons'), { recursive: true });
}
writeFileSync(resolve(output, 'BUILD.json'), JSON.stringify({ revision, platform, architecture: process.arch, built: new Date().toISOString() }, null, 2));
writeFileSync(resolve(output, 'README.txt'), `HarnessKit portable snapshot ${revision}\n\nExtract this folder, then double-click ${platform === 'darwin' ? 'HarnessKit.app' : 'HarnessKit.exe'}.\nNo terminal, repository, or separately started server is needed.\nSettings remain in your account's .harnesskit folder; no credentials are shipped.\nAutomatic updates are disabled for this snapshot.\n${platform === 'win32' ? 'Requires Microsoft Edge WebView2 Runtime (normally present on Windows 10/11).\n' : 'This local build is not notarized. macOS may require approval in Privacy & Security.\n'}`);
if (platform === 'darwin') run('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', output, `${output}.zip`]);
else {
  // Paths are passed as environment values, never interpolated into PowerShell code.
  run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', 'Compress-Archive -LiteralPath $env:HK_PACKAGE_SOURCE -DestinationPath $env:HK_PACKAGE_ZIP -Force'], { env: { ...process.env, HK_PACKAGE_SOURCE: output, HK_PACKAGE_ZIP: `${output}.zip` } });
}
console.log(`Portable package: ${output}.zip`);
