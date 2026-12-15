"""独立复制、构建并重启 GM Tool，只连接隔离的管理 API 夹具。"""
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import http.client
import json
import os
from pathlib import Path
import queue
import re
import secrets
import shutil
import subprocess
import tempfile
import threading
import unittest
from urllib.parse import parse_qs, urlsplit

PROJECT = Path(__file__).resolve().parents[1]


class ManagementApi(BaseHTTPRequestHandler):
    """夹具只实现公开 HTTP 契约，不导入游戏代码、协议库、素材或数据库。"""
    def log_message(self, *_):
        """保持测试输出简洁，令牌不写入日志。"""

    def do_POST(self):
        """记录单次转发及认证头，给查询和写入返回独立夹具结果。"""
        expected_origin = f'http://127.0.0.1:{self.server.server_port}'
        if self.headers.get('X-GM-Token') != self.server.token or self.headers.get('Origin') != expected_origin:
            status, result = 401, {'error': 'Unauthorized'}
        else:
            payload = json.loads(self.rfile.read(int(self.headers.get('Content-Length', 0))))
            self.server.requests.append((self.path, payload))
            status = 200
            if self.path == '/api/status':
                result = {'level_limit': 60}
            elif self.path == '/api/accounts':
                result = {'rows': [{'id': 1, 'name': '接口账号', 'characters': 1}], 'total': 1, 'page': 0, 'page_size': 50}
            elif self.path == '/api/award':
                self.server.awards.append(payload)
                result = {'result': '已完成'}
            else:
                status, result = 404, {'error': 'Not Found'}
        data = json.dumps(result, ensure_ascii=False).encode('utf8')
        self.send_response(status)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class StandaloneTool(unittest.TestCase):
    """测试用副本没有父项目文件，构建只依赖 Node.js、npm 和当前项目依赖。"""
    @classmethod
    def setUpClass(cls):
        """在独立临时目录从源码离线安装依赖并构建，不复用原目录 node_modules。"""
        cls.temporary = tempfile.TemporaryDirectory(prefix='gm-tool-independent-')
        cls.parent = Path(cls.temporary.name).resolve()
        cls.project = cls.parent/'GM Tool'
        assert cls.project.parent == cls.parent
        shutil.copytree(PROJECT, cls.project, ignore=shutil.ignore_patterns('node_modules', 'dist', 'artifacts', '__pycache__', '*.tsbuildinfo'))
        cls.node = shutil.which('node')
        if not cls.node:
            cls.temporary.cleanup()
            raise unittest.SkipTest('需要安装 Node.js')
        env = dict(os.environ, npm_config_offline='true')
        result = subprocess.run([cls.node, str(cls.project/'scripts/build.mjs')], cwd=cls.parent,
                                env=env, capture_output=True, timeout=120)
        if result.returncode:
            cls.temporary.cleanup()
            raise AssertionError(result.stdout.decode('utf8', 'replace')+result.stderr.decode('utf8', 'replace'))

    @classmethod
    def tearDownClass(cls):
        """仅清理本测试明确创建且已经核对父目录的副本。"""
        assert cls.project.parent.resolve() == cls.parent
        cls.temporary.cleanup()

    def setUp(self):
        """每项使用随机端口与独立令牌，远端服务生命周期独立于工具进程。"""
        self.remote = ThreadingHTTPServer(('127.0.0.1', 0), ManagementApi)
        self.remote.token = secrets.token_hex(32)
        self.remote.requests = []
        self.remote.awards = []
        self.thread = threading.Thread(target=self.remote.serve_forever, daemon=True)
        self.thread.start()
        self.remote_url = f'http://127.0.0.1:{self.remote.server_port}/#token={self.remote.token}'
        self.process = None
        self.start()

    def start(self, port=0):
        """从独立副本启动 Node 入口，并以有超时的队列读取本次 URL。"""
        env = dict(os.environ)
        env.pop('GM_API_URL', None)
        env['GM_API_FILE'] = str(self.parent/'management-api.json')
        self.process = subprocess.Popen([self.node, str(self.project/'server.mjs'), '--listen', f'127.0.0.1:{port}'],
            cwd=self.parent, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding='utf8')
        self.lines = queue.Queue()
        process = self.process

        def collect():
            """日志读取绑定本次进程，重启后不借用旧管道。"""
            for line in process.stdout:
                self.lines.put(line)
            self.lines.put(None)
        self.reader = threading.Thread(target=collect, daemon=True)
        self.reader.start()
        line = self.lines.get(timeout=10)
        if line is None:
            raise AssertionError(process.stderr.read())
        value = json.loads(line)
        self.ready_line = line
        self.url = value['gm_tool']
        parsed = urlsplit(self.url)
        self.endpoint = parsed.hostname, parsed.port
        self.token = parse_qs(parsed.fragment)['token'][0]

    def stop(self):
        """只停止当前工具进程并回收其管道，不向管理服务发送停服请求。"""
        if self.process:
            if self.process.poll() is None:
                self.process.terminate()
            self.process.wait(timeout=10)
            self.reader.join(timeout=5)
            self.process.stdout.close()
            self.process.stderr.close()
            self.process = None

    def tearDown(self):
        """分别关闭工具与夹具，失败路径同样释放两个监听端口。"""
        self.stop()
        self.remote.shutdown(); self.remote.server_close()
        self.thread.join(timeout=5)

    def request(self, path, data=None, token=None, method='POST', headers=None):
        """使用 Python 标准库发出独立请求，写操作不设置重试。"""
        connection = http.client.HTTPConnection(*self.endpoint, timeout=10)
        fields = {'Content-Type': 'application/json', 'X-GM-Token': self.token if token is None else token}
        fields.update(headers or {})
        try:
            connection.request(method, path, json.dumps(data if data is not None else {}).encode('utf8') if method == 'POST' else None, fields)
            response = connection.getresponse()
            return response.status, dict(response.getheaders()), response.read()
        finally:
            connection.close()

    def connect(self):
        """真实执行连接握手，服务端能力验证通过后才可提交奖励。"""
        code, _, body = self.request('/api/connect', {'url': self.remote_url})
        self.assertEqual(code, 200, body)
        self.assertTrue(json.loads(body)['connected'])
        return json.loads(body)['connection_version']

    def test_independent_build_and_static_files(self):
        """独立目录没有 Cargo 或素材，页面仍能构建和提供服务。"""
        self.assertFalse((self.project/'Cargo.toml').exists())
        launch = json.loads((self.project/'.vscode/launch.json').read_text('utf8'))['configurations'][0]
        ready = launch['serverReadyAction']
        self.assertEqual(ready['action'], 'openExternally')
        captured = re.search(ready['pattern'], self.ready_line).group(1)
        self.assertEqual(ready['uriFormat'] % captured, self.url)
        self.assertEqual(parse_qs(urlsplit(captured).fragment)['token'][0], self.token)
        self.assertTrue((self.project/'node_modules/typescript/bin/tsc').is_file())
        code, headers, body = self.request('/', method='GET')
        self.assertEqual(code, 200)
        self.assertIn(b'<html lang="zh-CN">', body)
        self.assertNotIn(self.remote.token.encode(), body)
        self.assertIn("frame-ancestors 'none'", headers['Content-Security-Policy'])
        state = json.loads(self.request('/api/status')[2])
        self.assertFalse(state['connected'])
        self.assertTrue(state['auto_connect'])

    def test_connect_and_single_forward(self):
        """查询与奖励经独立管理接口转发，奖励必须只到达一次。"""
        version = self.connect()
        code, _, body = self.request('/api/accounts', {'q': '接口'})
        self.assertEqual(code, 200, body)
        self.assertEqual(json.loads(body)['rows'][0]['name'], '接口账号')
        action = {'character_id': 17, 'action': {'kind': 'experience', 'amount': 1000}}
        self.assertEqual(self.request('/api/award', action, headers={'X-GM-Connection-Version': str(version)})[0], 200)
        self.assertEqual(self.remote.awards, [action])

    def test_award_rejects_previous_connection(self):
        """旧页面的角色主键不能在重连后发放给另一服务复用的同一主键。"""
        previous = self.connect()
        self.assertEqual(self.request('/api/accounts', {})[0], 200)
        self.remote.token = secrets.token_hex(32)
        self.remote_url = f'http://127.0.0.1:{self.remote.server_port}/#token={self.remote.token}'
        current = self.connect()
        self.assertGreater(current, previous)
        action = {'character_id': 17, 'action': {'kind': 'experience', 'amount': 1000}}
        for headers in ({}, {'X-GM-Connection-Version': str(previous)}):
            self.assertEqual(self.request('/api/award', action, headers=headers)[0], 409)
        self.assertEqual(self.remote.awards, [])
        self.assertEqual(self.request('/api/award', action, headers={'X-GM-Connection-Version': str(current)})[0], 200)
        self.assertEqual(self.remote.awards, [action])

    def test_authentication_and_paths(self):
        """认证、跨源和目录越界请求不能访问或代理到管理服务。"""
        self.assertEqual(self.request('/api/status', token='invalid')[0], 401)
        self.assertEqual(self.request('/api/status', headers={'Origin': 'http://untrusted.local'})[0], 403)
        self.assertEqual(self.request('/api/status', headers={'Host': 'untrusted.local'})[0], 403)
        self.assertEqual(self.request('/api/award', {'amount': 1})[0], 400)
        self.assertEqual(self.request('/api/connect', {'url': 'file:///etc/passwd#token=x'})[0], 400)
        for path in ['/../package.json', '/%2e%2e/package.json', '/server.mjs']:
            self.assertNotEqual(self.request(path, method='GET')[0], 200)
        self.assertEqual(self.remote.requests, [])

    def test_failed_connection_preserves_previous_service(self):
        """错误令牌不会替换已验证的连接，也不会重放先前操作。"""
        self.connect()
        failed = self.remote_url.replace(self.remote.token, 'invalid')
        self.assertEqual(self.request('/api/connect', {'url': failed})[0], 400)
        self.assertEqual(self.request('/api/accounts', {})[0], 200)
        self.assertEqual(self.remote.awards, [])

    def test_automatic_discovery_and_rotated_token(self):
        """无需调用连接接口，服务登记出现和令牌更换都能自动完成握手。"""
        import time
        file = self.parent/'management-api.json'
        try:
            file.write_text(json.dumps({'gm_api': self.remote_url, 'server_pid': os.getpid()}), encoding='utf8')
            deadline = time.monotonic()+8
            while time.monotonic() < deadline:
                state = json.loads(self.request('/api/status')[2])
                if state['connected']:
                    break
                time.sleep(.05)
            self.assertTrue(state['connected'])
            original_version = state['connection_version']
            self.remote.token = secrets.token_hex(32)
            rotated = f'http://127.0.0.1:{self.remote.server_port}/#token={self.remote.token}'
            file.write_text(json.dumps({'gm_api': rotated, 'server_pid': os.getpid()}), encoding='utf8')
            deadline = time.monotonic()+8
            while time.monotonic() < deadline:
                state = json.loads(self.request('/api/status')[2])
                if state['connected'] and state['connection_version'] > original_version:
                    break
                time.sleep(.05)
            self.assertTrue(state['connected'])
            self.assertGreater(state['connection_version'], original_version)
            action = {'character_id': 17, 'action': {'kind': 'experience', 'amount': 1000}}
            self.assertEqual(self.request('/api/award', action,
                             headers={'X-GM-Connection-Version': str(original_version)})[0], 409)
            self.assertEqual(self.request('/api/accounts', {})[0], 200)
            self.assertEqual(self.remote.awards, [])
            # 重启本地工具后，同一个服务登记无需用户重新输入。
            self.stop(); self.start()
            deadline = time.monotonic()+8
            while time.monotonic() < deadline:
                state = json.loads(self.request('/api/status')[2])
                if state['connected']:
                    break
                time.sleep(.05)
            self.assertTrue(state['connected'])
        finally:
            file.unlink(missing_ok=True)

    def test_restart_releases_port_without_stopping_service(self):
        """在同一端口重新启动工具，远端继续存活，旧本地令牌随进程结束失效。"""
        self.connect()
        old_port, old_token = self.endpoint[1], self.token
        self.stop()
        with closing(http.client.HTTPConnection('127.0.0.1', self.remote.server_port, timeout=2)) as remote:
            remote.request('POST', '/api/status', '{}', {'Content-Type': 'application/json', 'X-GM-Token': self.remote.token,
                           'Origin': f'http://127.0.0.1:{self.remote.server_port}'})
            response = remote.getresponse()
            self.assertEqual(response.status, 200); response.read()
        self.start(old_port)
        self.assertEqual(self.endpoint[1], old_port)
        self.assertNotEqual(self.token, old_token)
        self.assertEqual(self.request('/api/status', token=old_token)[0], 401)
        self.assertFalse(json.loads(self.request('/api/status')[2])['connected'])
        self.connect()


if __name__ == '__main__':
    unittest.main()
