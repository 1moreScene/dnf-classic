"""验证调试面板使用的实际内置启动类型，以及两端启动、拒绝和退出清理。"""
from __future__ import annotations
from contextlib import closing
import ctypes
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import subprocess
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]
SERVER = ROOT / 'target/debug/dnf-server.exe'
LAUNCH = ['powershell.exe', '-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass',
          '-File', str(ROOT/'tools/start_dnf.ps1'), '-RestartServer']


class VscodeLaunchTests(unittest.TestCase):
    """通过命令和真实进程自动验证，不操作用户的 VS Code 窗口。"""
    def test_profiles_use_registered_builtin_terminal_launcher(self):
        """不能再次把已安装但未启用的第三方调试器当作启动前提。"""
        profiles = json.loads((ROOT/'.vscode/launch.json').read_text('utf-8'))['configurations']
        self.assertEqual(len(profiles), 5)
        commands = {item['name']: item for item in profiles}
        for name, task in [('服务端', '构建服务端'), ('客户端 + 服务端', '构建客户端和服务端')]:
            item = commands['DNF：' + name]
            self.assertIn('tools/start_dnf.ps1', item['command'])
            self.assertIn('-RestartServer', item['command'])
            self.assertEqual('-ServerOnly' in item['command'], name == '服务端')
            self.assertEqual(item['preLaunchTask'], 'DNF：' + task)
        self.assertNotIn('-RestartServer', commands['DNF：客户端']['command'])
        self.assertTrue(any('--hit-test' in profile['command'] for profile in profiles))
        for profile in profiles:
            self.assertEqual(profile['type'], 'node-terminal')
            self.assertEqual(profile['request'], 'launch')
            self.assertEqual(profile['cwd'], '${workspaceFolder}')
            self.assertTrue(profile['command'])
        code = shutil.which('code')
        if os.name != 'nt' or not code:
            return
        result = subprocess.run([code, '--locate-extension', 'ms-vscode.js-debug'], capture_output=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        manifest = Path(result.stdout.decode('utf-8').strip())/'package.json'
        contribution = json.loads(manifest.read_text('utf-8'))
        terminal = next(x for x in contribution['contributes']['debuggers'] if x['type']=='node-terminal')
        self.assertIn('command', terminal['configurationAttributes']['launch']['properties'])
        state = Path(os.environ['APPDATA'])/'Code/User/globalStorage/state.vscdb'
        if state.exists():
            with closing(sqlite3.connect(state.as_uri()+'?mode=ro', uri=True)) as database:
                row = database.execute('select value from ItemTable where key=?', ('extensionsIdentifiers/disabled',)).fetchone()
                self.assertNotIn('ms-vscode.js-debug', [x['id'] for x in json.loads(row[0])] if row else [])

    def run_pair(self, folder, listen):
        """直接执行调试面板调用的同一脚本，使用隔离监听地址与带空格的数据库路径。"""
        return subprocess.run([*LAUNCH, '-Listen', listen, '-Database', str(folder/'角色 data.sqlite'), '-WindowSmoke'], cwd=ROOT, capture_output=True, timeout=45)

    @unittest.skipUnless(os.name=='nt', 'Windows 启动脚本')
    def test_restart_server_then_pair(self):
        """用独占随机端口依次执行独立启动和联合启动，验证两次都能替换旧实例。"""
        with tempfile.TemporaryDirectory(prefix='dnf restart ') as temporary:
            folder = Path(temporary)
            db = folder / '角色 data.sqlite'
            with subprocess.Popen([str(SERVER), '--listen', '127.0.0.1:0', '--database', str(db)],
                                  cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as original:
                try:
                    address = json.loads(original.stdout.readline())['listening']
                    with (folder/'standalone.log').open('wb') as log, subprocess.Popen(
                        [*LAUNCH, '-Listen', address, '-Database', str(db), '-ServerOnly'],
                        cwd=ROOT, stdout=log, stderr=subprocess.STDOUT) as standalone:
                        try:
                            deadline = time.monotonic() + 20
                            while time.monotonic() < deadline and standalone.poll() is None:
                                if b'"listening"' in (folder/'standalone.log').read_bytes():
                                    break
                                time.sleep(0.1)
                            output = (folder/'standalone.log').read_bytes()
                            self.assertIn(f'old PID {original.pid}'.encode(), output)
                            self.assertIn(f'"listening":"{address}"'.encode(), output)
                            self.assertIsNotNone(original.poll())
                            result = self.run_pair(folder, address)
                            self.assertEqual(result.returncode, 0, result.stderr)
                            self.assertIn(b'Restarting dnf-server', result.stderr)
                            self.assertEqual(json.loads(result.stdout.splitlines()[0])['listening'], address)
                            standalone.wait(timeout=10)
                        finally:
                            if standalone.poll() is None:
                                subprocess.run(['taskkill', '/PID', str(standalone.pid), '/T', '/F'], capture_output=True)
                finally:
                    if original.poll() is None:
                        original.terminate()

    @unittest.skipUnless(os.name=='nt', 'Windows 启动脚本')
    def test_same_name_outside_workspace_is_not_stopped(self):
        """其他目录的同名服务即使协议相同，也不能被当前工作区结束。"""
        with tempfile.TemporaryDirectory(prefix='dnf other ') as temporary:
            folder = Path(temporary)
            other = folder / SERVER.name
            shutil.copyfile(SERVER, other)
            with subprocess.Popen([str(other), '--listen', '127.0.0.1:0', '--database', str(folder/'other.sqlite')],
                                  cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
                try:
                    address = json.loads(process.stdout.readline())['listening']
                    result = self.run_pair(folder, address)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(f'PID {process.pid}'.encode(), result.stderr)
                    self.assertIsNone(process.poll())
                    self.assertFalse((folder/'角色 data.sqlite').exists())
                finally:
                    process.terminate()

    @unittest.skipUnless(os.name=='nt', 'Windows 启动脚本')
    def test_pair_waits_for_own_server_and_cleans_up_on_client_exit(self):
        """真实服务端监听成功后才创建客户端；客户端实际呈现一帧后两端都退出。"""
        with tempfile.TemporaryDirectory(prefix='dnf launch ') as temporary:
            result = self.run_pair(Path(temporary), '127.0.0.1:0')
            self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
            records = [json.loads(line) for line in result.stdout.decode('utf-8').splitlines() if line.startswith('{')]
            self.assertIn('listening', records[0]); self.assertIn('client_pid', records[1])
            for name in ['client_pid', 'server_pid']:
                process = ctypes.windll.kernel32.OpenProcess(0x1000, False, records[1][name])
                if process:
                    try:
                        code = ctypes.c_ulong()
                        self.assertTrue(ctypes.windll.kernel32.GetExitCodeProcess(process, ctypes.byref(code)))
                        self.assertNotEqual(code.value, 259, f'{name}仍在运行')
                    finally:
                        ctypes.windll.kernel32.CloseHandle(process)
            self.assertIn(b'controls drawn', result.stderr)
            # 通过与 F5 相同的入口启动新库，首帧不应创建任何开发账号。
            with closing(sqlite3.connect(Path(temporary) / '角色 data.sqlite')) as database:
                self.assertEqual(database.execute('SELECT COUNT(*) FROM accounts').fetchone(), (0,))

    @unittest.skipUnless(os.name=='nt', 'Windows 启动脚本')
    def test_occupied_port_does_not_launch_client_or_stop_existing_listener(self):
        """端口占用必须失败，不能连接旧服务后谎报本次两端启动成功。"""
        with tempfile.TemporaryDirectory(prefix='dnf launch ') as temporary, socket.socket() as listener:
            listener.bind(('127.0.0.1', 0)); listener.listen()
            address = listener.getsockname()
            result = self.run_pair(Path(temporary), f'{address[0]}:{address[1]}')
            self.assertNotEqual(result.returncode, 0)
            self.assertNotIn(b'client_pid', result.stdout)
            self.assertEqual(listener.getsockname(), address)
            with socket.create_connection(address, timeout=1):
                pass
