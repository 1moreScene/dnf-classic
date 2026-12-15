/** 独立项目的 VS Code 构建入口，只安装和构建当前目录中的前端依赖。 */
import { existsSync, realpathSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { delimiter, dirname, resolve } from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));

/** 定位 npm 的 JavaScript 入口，Windows 和带空格的安装路径都由 Node 直接执行。 */
function npmEntry() {
  const candidates = [process.env.npm_execpath,
    resolve(dirname(process.execPath), 'node_modules/npm/bin/npm-cli.js'),
    resolve(dirname(process.execPath), '../lib/node_modules/npm/bin/npm-cli.js')];
  for (const entry of (process.env.PATH ?? '').split(delimiter)) {
    const command = resolve(entry, 'npm');
    if (existsSync(command)) candidates.push(realpathSync(command));
  }
  const found = candidates.find(candidate => candidate?.endsWith('npm-cli.js') && existsSync(candidate));
  if (!found) throw new Error('需要安装 npm');
  return found;
}

/** npm 参数固定，工作目录通过 cwd 传递，不启动额外的 shell。 */
function npm(args) {
  const result = spawnSync(process.execPath, [npmEntry(), ...args], { cwd: root, stdio: 'inherit' });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

if (!existsSync(new URL('../node_modules/typescript/bin/tsc', import.meta.url))) npm(['ci', '--no-audit', '--no-fund']);
npm(['run', 'build']);
