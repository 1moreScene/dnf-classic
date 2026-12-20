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
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
from start_dnf import client_copy, is_workspace_server

SERVER = ROOT / 'target/debug/dnf-server.exe'
CLIENT = SERVER.with_name('dnf-client.exe')
LAUNCH = [sys.executable, '-X', 'utf8', str(ROOT/'tools/start_dnf.py'), '--restart-server']


class VscodeLaunchTests(unittest.TestCase):
    """通过命令和真实进程自动验证，不操作用户的 VS Code 窗口。"""
    def test_pvp_delay_terminal(self):
        """经 F5 的客户端启动器读写同一份标准输入，离屏检查连续调节和错误恢复。"""
        command = [sys.executable, '-X', 'utf8', str(ROOT/'tools/start_dnf.py'), '--client-only',
                   '--', '--characters', '--pvp-delay-ms', '180', '--inspect']
        with tempfile.TemporaryDirectory() as config:
            result = subprocess.run(command, cwd=ROOT, input='0\n-1\n601\n600\n180\n',
                                    capture_output=True, text=True, encoding='utf8', timeout=60,
                                    env=dict(os.environ, DNF_CONFIG_DIR=config))
        self.assertEqual(result.returncode, 0, result.stderr[-1000:])
        changes = [s for s in result.stderr.splitlines() if '本机入站延迟' in s]
        self.assertEqual(changes, [f'[决斗测试] 本机入站延迟 {ms} ms' for ms in (180, 0, 600, 180)])
        self.assertEqual(result.stderr.count('请输入 0 到 600 的整数毫秒数'), 2)

    def test_profiles_use_registered_builtin_terminal_launcher(self):
        """不能再次把已安装但未启用的第三方调试器当作启动前提。"""
        profiles = json.loads((ROOT/'.vscode/launch.json').read_text('utf-8'))['configurations']
        self.assertEqual(len(profiles), 6)
        commands = {item['name']: item for item in profiles}
        gm = commands['GM Tool']
        self.assertEqual(gm['type'], 'node')
        self.assertEqual(gm['program'], '${workspaceFolder}/gm-tool/server.mjs')
        self.assertEqual(gm['cwd'], '${workspaceFolder}/gm-tool')
        self.assertEqual(gm['console'], 'integratedTerminal')
        self.assertEqual(gm['serverReadyAction']['action'], 'openExternally')
        self.assertEqual(gm['serverReadyAction']['uriFormat'], '%s')
        self.assertNotIn('command', gm)
        self.assertEqual(gm['preLaunchTask'], 'GM Tool：构建')
        tasks = json.loads((ROOT/'.vscode/tasks.json').read_text('utf8'))['tasks']
        build = next(item for item in tasks if item['label'] == gm['preLaunchTask'])
        self.assertEqual(build['type'], 'process')
        self.assertEqual(build['command'], 'node')
        self.assertEqual(build['args'], ['${workspaceFolder}/gm-tool/scripts/build.mjs'])
        independent = json.loads((ROOT/'gm-tool/.vscode/launch.json').read_text('utf8'))['configurations'][0]
        self.assertEqual(independent['type'], 'node')
        self.assertEqual(independent['program'], '${workspaceFolder}/server.mjs')
        self.assertEqual(independent['cwd'], '${workspaceFolder}')
        self.assertEqual(independent['serverReadyAction'], gm['serverReadyAction'])
        compound = next(item for item in json.loads((ROOT/'.vscode/launch.json').read_text('utf8'))['compounds']
                        if item['name'] == 'DNF：服务端 + GM Tool')
        self.assertEqual(compound['configurations'], ['DNF：服务端', 'GM Tool'])
        for name, task in [('服务端', '构建服务端'), ('客户端 + 服务端', '构建客户端和服务端')]:
            item = commands['DNF：' + name]
            self.assertIn('tools/start_dnf.py', item['command'])
            self.assertTrue(item['command'].startswith('python -X utf8 '))
            self.assertNotIn('powershell', item['command'].lower())
            self.assertIn('--restart-server', item['command'])
            self.assertIn('--console', item['command'].split())
            self.assertIn('--gm-api', item['command'].split())
            if name == '服务端':
                self.assertIn('--dev-seed-items', item['command'].split())
            self.assertEqual('--server-only' in item['command'], name == '服务端')
            self.assertEqual(item['preLaunchTask'], 'DNF：' + task)
            server_build = next(row for row in tasks if row['label'] == item['preLaunchTask'])
            self.assertTrue(any('gm-api' in argument for argument in server_build['args']))
        self.assertNotIn('DNF：客户端（扯技验证）', commands)
        self.assertFalse(any('--pvp-delay-ms' in item.get('command', '') for item in profiles))
        for name in ('客户端', '基础动作测试（本地）', '打击反馈测试（本地）'):
            item = commands['DNF：' + name]
            self.assertIn('tools/start_dnf.py', item['command'])
            self.assertIn('--client-only', item['command'])
            self.assertNotIn('cargo run', item['command'])
            self.assertNotIn('--restart-server', item['command'])
            self.assertNotIn('--console', item['command'].split())
            self.assertEqual(item['preLaunchTask'], 'DNF：构建客户端')
        self.assertTrue(any('--hit-test' in profile['command'] for profile in profiles))
        for profile in profiles:
            if profile is gm:
                continue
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
        return subprocess.run([*LAUNCH, '--listen', listen, '--database', str(folder/'角色 data.sqlite'), '--window-smoke'], cwd=ROOT, capture_output=True, timeout=45)

    @unittest.skipUnless(os.name=='nt', 'Windows 可执行文件占用')
    def test_running_clients_do_not_lock_build_output(self):
        """两个真实客户端同时加载独立副本时，Cargo 原构建文件仍可取得写入权限。"""
        with client_copy(CLIENT) as first, client_copy(CLIENT) as second:
            self.assertNotEqual(first.parent, second.parent)
            processes = []
            try:
                for executable in (first, second):
                    processes.append(subprocess.Popen([str(executable), '--characters', '--offline'],
                                                       cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
                for process in processes:
                    self.assertIsNone(process.poll())
                # 只取得读写句柄而不修改字节；直接运行中的原 EXE 在 Windows 下会拒绝此访问。
                with CLIENT.open('r+b') as output:
                    self.assertEqual(output.read(2), b'MZ')
            finally:
                for process in processes:
                    if process.poll() is None:
                        process.terminate()
                    process.wait(timeout=10)
        self.assertFalse(first.parent.exists())
        self.assertFalse(second.parent.exists())

    @unittest.skipUnless(os.name=='nt', 'Windows 客户端入口')
    def test_client_only_uses_copy_forwards_arguments_and_cleans_up(self):
        """独立客户端透传离线首帧参数，退出后清理独占副本且不启动服务端。"""
        result = subprocess.run([*LAUNCH[:-1], '--client-only', '--', '--characters', '--offline', '--window-smoke'],
                                cwd=ROOT, capture_output=True, timeout=45)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        records = [json.loads(line) for line in result.stdout.decode('utf-8').splitlines() if line.startswith('{')]
        record = next(row for row in records if 'client_pid' in row)
        self.assertNotIn('server_pid', record)
        copied = Path(record['client_executable'])
        self.assertTrue(copied.is_relative_to(ROOT/'artifacts/client-launch'))
        self.assertNotEqual(copied, CLIENT)
        self.assertFalse(copied.parent.exists())
        self.assertIn(b'controls drawn', result.stderr)

    @unittest.skipUnless(os.name=='nt', 'Windows 终端入口')
    def test_configured_command_runs_in_windows_powershell(self):
        """通过 Windows PowerShell 执行 F5 的同一命令，不更改任何执行策略。"""
        profiles = json.loads((ROOT/'.vscode/launch.json').read_text('utf-8'))['configurations']
        profile = next(item for item in profiles if item['name'] == 'DNF：客户端 + 服务端')
        with tempfile.TemporaryDirectory(prefix='dnf terminal ') as temporary:
            database = str(Path(temporary) / '角色 data.sqlite').replace("'", "''")
            command = profile['command'].replace('${workspaceFolder}', ROOT.as_posix())
            command += f" --listen 127.0.0.1:0 --database '{database}' --window-smoke"
            result = subprocess.run(['powershell.exe', '-NoLogo', '-NoProfile', '-Command', command],
                                    cwd=ROOT, capture_output=True, timeout=45)
            self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
            self.assertIn(b'client_pid', result.stdout)
            self.assertIn(b'controls drawn', result.stderr)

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
                        [*LAUNCH, '--listen', address, '--database', str(db), '--server-only', '--console'],
                        cwd=ROOT, stdin=subprocess.PIPE, stdout=log, stderr=subprocess.STDOUT) as standalone:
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
                            # 空库中命令必须到达服务端并返回角色离线，不能被启动器吞掉。
                            standalone.stdin.write(b'exp 123 10000\n')
                            standalone.stdin.flush()
                            reply = 'error=角色不在线'.encode('utf-8')
                            deadline = time.monotonic() + 5
                            while time.monotonic() < deadline and reply not in (folder/'standalone.log').read_bytes():
                                time.sleep(0.05)
                            self.assertIn(reply, (folder/'standalone.log').read_bytes())
                            # F5 先执行构建，旧服务还在监听时原构建产物就必须可以替换。
                            with SERVER.open('r+b') as binary:
                                self.assertEqual(binary.read(2), b'MZ')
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

    def test_server_copy_registration(self):
        """运行目录中的同名文件必须匹配登记的进程号才能作为旧服务。"""
        parent = ROOT/'artifacts/server-launch'
        parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='dnf-server-', dir=parent) as temporary:
            image = Path(temporary)/SERVER.name
            image.touch()
            pid = os.getpid()
            self.assertFalse(is_workspace_server(image, SERVER, pid))
            image.with_name('server.pid').write_text(str(pid), encoding='ascii')
            self.assertFalse(is_workspace_server(image, SERVER, pid+1))
            self.assertTrue(is_workspace_server(image, SERVER, pid))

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
            copied = Path(records[1]['client_executable'])
            self.assertTrue(copied.is_relative_to(ROOT/'artifacts/client-launch'))
            self.assertFalse(copied.parent.exists())
            server_copy = Path(records[1]['server_executable'])
            self.assertTrue(server_copy.is_relative_to(ROOT/'artifacts/server-launch'))
            self.assertFalse(server_copy.parent.exists())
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
