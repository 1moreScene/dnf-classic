"""用真实频道与独立工具验证 VS Code 参数对应的自动登记、连接和重启。"""
from contextlib import closing
import hashlib
import http.client
import json
import os
from pathlib import Path
import queue
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from urllib.parse import parse_qs, urlsplit

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
from start_dnf import listener_pids, stop_debug_listener

# 保留与 F5 完全相同的运行副本、登记与启动函数，构建产物使用冻结副本避免并行构建覆盖。
SERVER_SCRIPT = '''
import json, sys
from pathlib import Path
from types import SimpleNamespace
sys.path.insert(0, sys.argv[1])
from start_dnf import launch_copy, run_server
args = SimpleNamespace(**json.loads(sys.argv[3]))
with launch_copy(Path(sys.argv[2]), "server") as executable:
    raise SystemExit(run_server(args, executable, Path(sys.argv[4]), Path(sys.argv[5])))
'''


@unittest.skipUnless(os.name == 'nt', 'Windows VS Code 服务端重启')
class AutomaticGmTask(unittest.TestCase):
    """不读取用户运行库或用户服务登记，全部状态目录和端口属于测试。"""
    def test_service_and_tool_restart_without_manual_connection(self):
        """工具先启动、服务启动、服务重启与工具重启均不用填写地址或令牌。"""
        source = Path(os.environ.get('DNF_TEST_SERVER', ROOT/'target/debug/dnf-server.exe'))
        if '--gm-api-listen' not in subprocess.check_output([str(source), '--help'], text=True, encoding='utf8'):
            self.skipTest('需要构建 gm-api feature')
        with tempfile.TemporaryDirectory(prefix='gm task ') as temporary:
            folder = Path(temporary).resolve()
            frozen = folder/'dnf-server.exe'
            frozen.write_bytes(source.read_bytes())
            self.assertEqual(hashlib.sha256(frozen.read_bytes()).digest(), hashlib.sha256(source.read_bytes()).digest())
            env = dict(os.environ, LOCALAPPDATA=str(folder/'state'), DNF_DEV_TLS_DIR=str(folder/'tls'))
            for name in ('GM_API_URL', 'GM_API_FILE', 'GM_LISTEN', 'DNF_TLS_CA', 'DNF_TLS_CERT', 'DNF_TLS_KEY'):
                env.pop(name, None)
            registry = folder/'state/gm-tool/management-api.json'
            processes = []
            readers = []
            owned = set()
            endpoint = None

            def launch(command):
                """将每个子进程的输出交给带超时的队列，失败不会卡住验证。"""
                process = subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                           stderr=subprocess.PIPE, text=True, encoding='utf8')
                processes.append(process)
                lines = queue.Queue()

                def collect():
                    """读取本次进程输出，不把上一轮服务日志混入新实例。"""
                    for line in process.stdout:
                        lines.put(line)
                    lines.put(None)
                reader = threading.Thread(target=collect, daemon=True)
                readers.append(reader); reader.start()
                return process, lines

            def ready(lines, field):
                """只接受实际运行进程打印的就绪事件，不通过端口猜测成功。"""
                deadline = time.monotonic()+40
                while time.monotonic() < deadline:
                    line = lines.get(timeout=max(.1, deadline-time.monotonic()))
                    self.assertIsNotNone(line, '服务在就绪前退出')
                    try:
                        record = json.loads(line)
                    except ValueError:
                        continue
                    if field in record:
                        return record[field]
                self.fail('服务启动超时')

            def tool():
                """独立工具只通过默认的用户状态目录发现游戏 API。"""
                process, lines = launch(['node', str(ROOT/'gm-tool/server.mjs')])
                url = urlsplit(ready(lines, 'gm_tool'))
                return process, url

            def api(url, path, body=None):
                """不调用手工连接接口，所有业务请求均用工具自己的启动令牌。"""
                token = parse_qs(url.fragment)['token'][0]
                with closing(http.client.HTTPConnection(url.hostname, url.port, timeout=8)) as connection:
                    connection.request('POST', '/api/'+path, json.dumps(body or {}),
                                       {'Content-Type': 'application/json', 'X-GM-Token': token})
                    response = connection.getresponse(); raw = response.read()
                    self.assertEqual(response.status, 200, raw)
                    return json.loads(raw)

            def connected(url, previous=0):
                """等待自动握手或令牌轮换，不能把旧实例连接当成重启成功。"""
                deadline = time.monotonic()+15
                while time.monotonic() < deadline:
                    state = api(url, 'status')
                    if state['connected'] and state['connection_version'] > previous:
                        return state
                    time.sleep(.05)
                self.fail('工具未自动连接到服务')

            def service(listen, restart=False):
                """复用原有服务端任务的参数，自动启用并发布管理 API。"""
                arguments = dict(listen=listen, database=str(folder/'角色 data.sqlite'), gm_api=True,
                    gm_api_file=None, restart_server=restart, console=False, dev_seed_items=False,
                    server_only=True, client_only=False, window_smoke=False, client_arguments=[])
                process, lines = launch([sys.executable, '-X', 'utf8', '-c', SERVER_SCRIPT, str(ROOT/'tools'),
                    str(frozen), json.dumps(arguments), str(ROOT/'target/debug/dnf-server.exe'), str(ROOT/'target/debug/dnf-client.exe')])
                address = ready(lines, 'listening')
                record = json.loads(registry.read_text('utf8'))
                owned.add(record['server_pid'])
                return process, address, record

            try:
                first_tool, url = tool()
                initial = api(url, 'status')
                self.assertFalse(initial['connected']); self.assertTrue(initial['auto_connect'])
                original, address, first_record = service('127.0.0.1:0')
                endpoint = address
                first_state = connected(url)
                with closing(sqlite3.connect(folder/'角色 data.sqlite')) as database, database:
                    database.execute('INSERT INTO accounts(account_name,password) VALUES(?,?)', ('自动连接验证', 'fixture-only'))
                self.assertEqual(api(url, 'accounts')['rows'][0]['name'], '自动连接验证')
                replacement, _, next_record = service(address, True)
                self.assertNotEqual(first_record['gm_api'], next_record['gm_api'])
                self.assertNotEqual(first_record['server_pid'], next_record['server_pid'])
                original.wait(timeout=10)
                connected(url, first_state['connection_version'])
                self.assertEqual(json.loads(registry.read_text('utf8'))['server_pid'], next_record['server_pid'])
                self.assertEqual(api(url, 'accounts')['rows'][0]['name'], '自动连接验证')
                first_tool.terminate(); first_tool.wait(timeout=10)
                _, next_url = tool()
                connected(next_url)
                self.assertIsNone(replacement.poll())
                self.assertEqual(api(next_url, 'accounts')['rows'][0]['name'], '自动连接验证')
            finally:
                if endpoint:
                    port = int(endpoint.rsplit(':', 1)[1])
                    if owned.intersection(listener_pids(port)):
                        stop_debug_listener(endpoint, ROOT/'target/debug/dnf-server.exe')
                for process in reversed(processes):
                    if process.poll() is None:
                        try:
                            process.wait(timeout=3)
                        except subprocess.TimeoutExpired:
                            subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'], capture_output=True)
                    process.wait(timeout=10)
                    process.stdout.close(); process.stderr.close()
                for reader in readers:
                    reader.join(timeout=5)
                self.assertFalse(registry.exists())


if __name__ == '__main__':
    unittest.main()
