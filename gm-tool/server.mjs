/** 独立 GM Tool 服务，只托管本项目页面并通过 HTTP 连接管理 API。 */
import { createServer } from 'node:http';
import { access, readFile, realpath } from 'node:fs/promises';
import { randomBytes, timingSafeEqual } from 'node:crypto';
import { dirname, extname, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { homedir } from 'node:os';

const project = dirname(fileURLToPath(import.meta.url));
const web = resolve(project, 'dist');
const token = randomBytes(32).toString('hex');
const options = parseArgs({ options: { listen: { type: 'string', default: process.env.GM_LISTEN ?? '127.0.0.1:0' } } });
const address = new URL(`http://${options.values.listen}`);
if (!['127.0.0.1', '[::1]'].includes(address.hostname) || !address.port || address.pathname !== '/' || address.username || address.password) {
  throw new Error('GM Tool 只允许监听回环地址和显式端口');
}
await access(resolve(web, 'index.html')).catch(() => { throw new Error('请先执行 npm run build'); });
let connection = null;
let origin = '';
const stateDirectory = process.env.LOCALAPPDATA ?? process.env.XDG_STATE_HOME ?? resolve(homedir(), '.local/state');
const apiFile = process.env.GM_API_FILE ?? resolve(stateDirectory, 'gm-tool', 'management-api.json');
const automatic = Boolean(apiFile) && !process.env.GM_API_URL;
let manualConnection = false;
let discoveredUrl = null;
let refreshing = null;
let connectionVersion = 0;

/** 固定长度令牌比较，不把管理 API 令牌写入页面、日志或浏览器存储。 */
function authorized(value) {
  return typeof value === 'string' && Buffer.byteLength(value) === token.length
    && timingSafeEqual(Buffer.from(value), Buffer.from(token));
}

/** 每个连接显式携带管理服务地址和令牌，校验后只保存在当前工具进程内。 */
function parseConnection(input) {
  if (typeof input !== 'string') throw new Error('管理 API 地址无效');
  const url = new URL(input);
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.pathname !== '/' || url.search) {
    throw new Error('管理 API 地址无效');
  }
  const secret = new URLSearchParams(url.hash.slice(1)).get('token');
  if (!secret) throw new Error('缺少管理 API 令牌');
  return { origin: url.origin, token: secret };
}

/** 一次请求只转发一次，拒绝重定向；关闭工具不会向游戏服务发送停服命令。 */
async function forward(target, path, body, timeout = 30000) {
  const result = await fetch(`${target.origin}${path}`, {
    method: 'POST', headers: { 'Content-Type': 'application/json', 'X-GM-Token': target.token, Origin: target.origin },
    body: JSON.stringify(body), redirect: 'error', signal: AbortSignal.timeout(timeout),
  });
  const parts = []; let size = 0;
  for await (const part of result.body) {
    size += part.length;
    if (size > 4 * 1024 * 1024) throw new Error('管理 API 响应过长');
    parts.push(part);
  }
  return { status: result.status, type: result.headers.get('content-type') ?? 'application/json', body: Buffer.concat(parts) };
}

/** 连接建立前先查询能力，失败时保留上一个有效连接。 */
async function connect(url, discovered = false) {
  const next = parseConnection(url);
  const response = await forward(next, '/api/status', {}, discovered ? 3000 : 30000);
  if (response.status !== 200) throw new Error('管理 API 连接失败');
  const state = JSON.parse(response.body.toString('utf8'));
  if (!Number.isInteger(state.level_limit) || state.level_limit < 1) throw new Error('管理 API 响应无效');
  if (discovered && manualConnection) return { ...state, connected: Boolean(connection) };
  connection = next;
  manualConnection = !discovered;
  discoveredUrl = discovered ? url : null;
  connectionVersion += 1;
  return { ...state, connected: true, api_origin: next.origin, connection_version: connectionVersion };
}

/** 从服务发布的地址自动连接；游戏重启产生新令牌后重新握手，不重放发放请求。 */
async function refreshDiscovery() {
  if (!automatic || manualConnection) return;
  if (refreshing) return refreshing;
  refreshing = (async () => {
    try {
      const record = JSON.parse(await readFile(apiFile, 'utf8'));
      if (typeof record.gm_api !== 'string') throw new Error('管理 API 登记无效');
      if (!connection || discoveredUrl !== record.gm_api) await connect(record.gm_api, true);
    } catch {
      if (!manualConnection) { connection = null; discoveredUrl = null; }
    }
  })();
  try { await refreshing; } finally { refreshing = null; }
}

/** 状态查询区分自动等待与手动连接，服务端未启动时无需弹出地址输入窗口。 */
function disconnected() {
  return { connected: false, auto_connect: automatic && !manualConnection, connection_version: connectionVersion };
}

/** JSON 输入受大小限制，认证头重复时直接拒绝。 */
async function body(request) {
  if (request.method !== 'POST' || request.headers['content-type']?.split(';')[0] !== 'application/json') throw new Error('请求格式无效');
  for (const name of ['host', 'origin', 'x-gm-token', 'x-gm-connection-version']) {
    if (request.rawHeaders.filter((_, index) => index % 2 === 0 && request.rawHeaders[index].toLowerCase() === name).length > 1) {
      throw new Error('重复 HTTP 请求头');
    }
  }
  const parts = []; let size = 0;
  for await (const part of request) {
    size += part.length;
    if (size > 16384) throw new Error('请求正文过长');
    parts.push(part);
  }
  return JSON.parse(Buffer.concat(parts).toString('utf8'));
}

/** 统一设置同源、缓存与页面安全头，只返回实际内容类型。 */
function send(response, status, type, data) {
  response.writeHead(status, {
    'Content-Type': type, 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff', 'Referrer-Policy': 'no-referrer',
    'Content-Security-Policy': "default-src 'self'; img-src 'self' blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
  });
  response.end(data);
}

/** 本地接口负责连接管理和代理，游戏业务与物品详情完全由管理 API 提供。 */
async function handle(request, response) {
  const host = new URL(origin).host;
  if (request.headers.host !== host || request.headers.origin && request.headers.origin !== origin) {
    send(response, 403, 'application/json', JSON.stringify({ error: 'Origin / Host' })); return;
  }
  if (request.url.startsWith('/api/')) {
    if (!authorized(request.headers['x-gm-token'])) {
      send(response, 401, 'application/json', JSON.stringify({ error: 'Unauthorized' })); return;
    }
    const input = await body(request);
    if (request.url === '/api/connect') {
      send(response, 200, 'application/json', JSON.stringify(await connect(input.url))); return;
    }
    if (request.url === '/api/status' && !connection) {
      void refreshDiscovery();
      send(response, 200, 'application/json', JSON.stringify(disconnected())); return;
    }
    if (!['/api/status', '/api/accounts', '/api/characters', '/api/items', '/api/award', '/api/icon', '/api/item-info'].includes(request.url)) {
      send(response, 404, 'application/json', JSON.stringify({ error: 'Not Found' })); return;
    }
    if (!connection) await refreshDiscovery();
    if (!connection) throw new Error('未连接管理 API');
    if (request.url === '/api/award' && request.headers['x-gm-connection-version'] !== String(connectionVersion)) {
      send(response, 409, 'application/json', JSON.stringify({ error: '管理 API 连接已变更，请重新选择角色' })); return;
    }
    const current = connection;
    let result;
    try {
      result = await forward(current, request.url, input, request.url === '/api/status' ? 3000 : 30000);
      if (request.url === '/api/status' && result.status !== 200) throw new Error('管理 API 已断开');
    } catch (error) {
      if (request.url === '/api/status' && automatic && !manualConnection) {
        if (connection === current) { connection = null; discoveredUrl = null; }
        send(response, 200, 'application/json', JSON.stringify(disconnected())); return;
      }
      throw error;
    }
    if (request.url === '/api/status' && result.status === 200) {
      send(response, 200, 'application/json', JSON.stringify({ ...JSON.parse(result.body.toString('utf8')), connected: true, api_origin: current.origin,
        auto_connect: automatic && !manualConnection, connection_version: connectionVersion })); return;
    }
    send(response, result.status, result.type, result.body); return;
  }
  if (request.method !== 'GET') { send(response, 405, 'text/plain', 'Method Not Allowed'); return; }
  const relative = decodeURIComponent(new URL(request.url, origin).pathname);
  const path = resolve(web, relative === '/' ? 'index.html' : relative.slice(1));
  const type = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.svg': 'image/svg+xml' }[extname(path)];
  if (!type || !path.startsWith(web + sep)) { send(response, 404, 'text/plain', 'Not Found'); return; }
  const canonical = await realpath(path).catch(() => null);
  if (!canonical || !canonical.startsWith(web + sep)) { send(response, 404, 'text/plain', 'Not Found'); return; }
  send(response, 200, type, await readFile(canonical));
}

if (process.env.GM_API_URL) await connect(process.env.GM_API_URL);
void refreshDiscovery();
const discoveryTimer = setInterval(() => { void refreshDiscovery(); }, 1000);
discoveryTimer.unref();
const server = createServer((request, response) => {
  void handle(request, response).catch(error => {
    if (!response.headersSent) send(response, 400, 'application/json', JSON.stringify({ error: error.message }));
    else response.destroy();
  });
});

/** 收到停止或调试重启时只关闭当前 HTTP 服务，释放工具自己的监听端口。 */
function stop() {
  clearInterval(discoveryTimer);
  server.closeAllConnections();
  server.close(() => process.exit(0));
}
process.on('SIGINT', stop);
process.on('SIGTERM', stop);
server.listen(Number(address.port), address.hostname.replaceAll(/[\[\]]/g, ''), () => {
  const bound = server.address();
  origin = `http://${bound.family === 'IPv6' ? `[${bound.address}]` : bound.address}:${bound.port}`;
  process.stdout.write(JSON.stringify({ gm_tool: `${origin}/#token=${token}` }) + '\n');
});
