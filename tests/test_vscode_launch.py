"""验证调试面板使用的实际内置启动类型，以及两端启动、拒绝和退出清理。"""
from __future__ import annotations
from argparse import Namespace
from contextlib import closing, redirect_stderr
import ctypes
import errno
import io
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
import mysql_database
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
from start_dnf import client_copy, configure_lan, is_workspace_server

SERVER = ROOT / 'target/debug/dnf-server.exe'
CLIENT = SERVER.with_name('dnf-client.exe')
LAUNCH = [sys.executable, '-X', 'utf8', str(ROOT/'tools/start_dnf.py'), '--restart-server']


class VscodeLaunchTests(unittest.TestCase):
    """通过命令和真实进程自动验证，不操作用户的 VS Code 窗口。"""
    def test_bonjour_launcher(self):
        """无网时使用默认入口，有网后桌面连接解析出的地址，显式参数优先。"""
        with tempfile.TemporaryDirectory() as folder, patch('start_dnf.ROOT', Path(folder)), \
                patch('start_dnf.sys.platform', 'darwin'), patch('start_dnf.socket.socket') as sock, \
                patch('start_dnf.subprocess.run') as run, patch.dict(os.environ, clear=True), \
                redirect_stderr(io.StringIO()):
            directory = Path(folder)/'runtime/lan'
            directory.mkdir(parents=True)
            (directory/'ca.der').write_bytes(b'\x01')
            profile = {'address': 'Mac.local:18002', 'ca_der': [1]}
            (directory/'connection.json').write_text(json.dumps(profile), encoding='utf8')
            args = Namespace(listen='127.0.0.1:0', database=None, client_arguments=[], restart_server=False,
                             client_only=False, server_only=False)
            configure_lan(args)
            run.assert_not_called()
            args.listen = None
            args.client_only = True
            run.return_value.stdout = '\n'
            configure_lan(args)
            self.assertIsNone(args.listen)
            self.assertNotIn('DNF_TLS_CA', os.environ)
            run.return_value.stdout = '10.1.2.3:18002\n'
            configure_lan(args)
            sock.return_value.__enter__.return_value.bind.assert_called_once_with(('10.1.2.3', 0))
            self.assertEqual(args.client_arguments, ['--characters', '--server', '10.1.2.3:18002'])
            self.assertEqual(os.environ['DNF_TLS_CA'], str(directory/'ca.der'))

    def test_lan_gm_server(self):
        """同机 GM 只随开发服子进程传入，只授权实际绑定地址，不写入客户端环境。"""
        from start_dnf import run_server
        with tempfile.TemporaryDirectory() as folder, patch('start_dnf.subprocess.Popen') as spawn, \
                patch.dict(os.environ, clear=True):
            root = Path(folder)
            args = Namespace(listen='10.1.2.3:18002', database=None, restart_server=False,
                             server_only=True, console=True, dev_seed_items=False, lan_tls=root)
            spawn.return_value.wait.return_value = 0
            server = root / 'dnf-server'
            self.assertEqual(run_server(args, server, server, root / 'dnf-client'), 0)
            self.assertEqual(spawn.call_args.kwargs['env']['DNF_DEV_LOCAL_GM'], '10.1.2.3')
            self.assertNotIn('DNF_DEV_LOCAL_GM', os.environ)
            del args.lan_tls
            self.assertEqual(run_server(args, server, server, root / 'dnf-client'), 0)
            self.assertNotIn('env', spawn.call_args.kwargs)

    def test_lan_address_change(self):
        """切换网络只跳过失效地址，恢复原地址后仍须校验证书。"""
        with tempfile.TemporaryDirectory() as folder, patch('start_dnf.ROOT', Path(folder)), \
                patch('start_dnf.sys.platform', 'darwin'), patch('start_dnf.socket.socket') as sock, \
                patch.dict(os.environ, clear=True):
            directory = Path(folder)/'runtime/lan'
            directory.mkdir(parents=True)
            profile = {'address': '192.168.2.102:18002', 'ca_der': [1]}
            (directory/'connection.json').write_text(json.dumps(profile), encoding='utf8')
            bind = sock.return_value.__enter__.return_value.bind
            bind.side_effect = OSError(errno.EADDRNOTAVAIL, 'address unavailable')
            for client_only, server_only in [(False, False), (True, False), (False, True)]:
                args = Namespace(listen=None, database=None, client_arguments=[], restart_server=False,
                                 client_only=client_only, server_only=server_only)
                original = vars(args).copy()
                with redirect_stderr(io.StringIO()) as log:
                    configure_lan(args)
                self.assertIn('192.168.2.102', log.getvalue())
                self.assertEqual(vars(args), original)
                self.assertNotIn('DNF_TLS_CA', os.environ)
            bind.side_effect = PermissionError(errno.EACCES, 'permission denied')
            with self.assertRaises(PermissionError):
                configure_lan(args)
            bind.side_effect = None
            ca = directory/'ca.der'
            ca.write_bytes(b'\x02')
            with self.assertRaisesRegex(ValueError, '证书'):
                configure_lan(args)
            ca.write_bytes(b'\x01')
            args.client_only, args.server_only = True, False
            configure_lan(args)
            self.assertEqual(args.client_arguments, ['--characters', '--server', profile['address']])
            self.assertEqual(os.environ['DNF_TLS_CA'], str(ca))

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
        self.assertEqual(len(profiles), 5)
        commands = {item['name']: item for item in profiles}
        tasks = json.loads((ROOT/'.vscode/tasks.json').read_text('utf8'))['tasks']
        for name, task in [('服务端', '构建服务端'), ('客户端 + 服务端', '构建客户端和服务端')]:
            item = commands['DNF：' + name]
            self.assertIn('tools/start_dnf.py', item['command'])
            self.assertTrue(item['command'].startswith('python -X utf8 '))
            self.assertNotIn('powershell', item['command'].lower())
            self.assertIn('--restart-server', item['command'])
            self.assertIn('--console', item['command'].split())
            if name == '服务端':
                self.assertIn('--dev-seed-items', item['command'].split())
            self.assertEqual('--server-only' in item['command'], name == '服务端')
            self.assertEqual(item['preLaunchTask'], 'DNF：' + task)
            server_build = next(row for row in tasks if row['label'] == item['preLaunchTask'])
            self.assertEqual(server_build['command'], 'cargo')
            self.assertIn('dnf-server', server_build['args'])
            self.assertIn('--locked', server_build['args'])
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
            self.assertEqual(profile['type'], 'node-terminal')
            self.assertEqual(profile['request'], 'launch')
            self.assertEqual(profile['cwd'], '${workspaceFolder}')
            self.assertTrue(profile['command'])
            # macOS 使用系统 Python 3，保留业务参数，不调用仅适用于 Windows 的重启逻辑。
            self.assertEqual(profile['osx']['command'],
                             profile['command'].replace('python ', 'python3 ', 1)
                             .replace(' --restart-server', ''))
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
        return subprocess.run([*LAUNCH, '--listen', listen, '--database', str(folder/'角色 data.json'), '--window-smoke'], cwd=ROOT, capture_output=True, timeout=45)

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
        with tempfile.TemporaryDirectory(prefix='dnf terminal ') as temporary, \
                mysql_database.database(Path(temporary) / '角色 data.json'):
            database = str(Path(temporary) / '角色 data.json').replace("'", "''")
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
        with tempfile.TemporaryDirectory(prefix='dnf restart ') as temporary, \
                mysql_database.database(Path(temporary) / '角色 data.json'):
            folder = Path(temporary)
            db = folder / '角色 data.json'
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
        with tempfile.TemporaryDirectory(prefix='dnf other ') as temporary, \
                mysql_database.database(Path(temporary) / 'other.json'):
            folder = Path(temporary)
            other = folder / SERVER.name
            shutil.copyfile(SERVER, other)
            with subprocess.Popen([str(other), '--listen', '127.0.0.1:0', '--database', str(folder/'other.json')],
                                  cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
                try:
                    address = json.loads(process.stdout.readline())['listening']
                    result = self.run_pair(folder, address)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(f'PID {process.pid}'.encode(), result.stderr)
                    self.assertIsNone(process.poll())
                    self.assertFalse((folder/'角色 data.json').exists())
                finally:
                    process.terminate()

    @unittest.skipUnless(os.name=='nt', 'Windows 启动脚本')
    def test_pair_waits_for_own_server_and_cleans_up_on_client_exit(self):
        """真实服务端监听成功后才创建客户端；客户端实际呈现一帧后两端都退出。"""
        with tempfile.TemporaryDirectory(prefix='dnf launch ') as temporary, \
                mysql_database.database(Path(temporary) / '角色 data.json'):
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
            with closing(mysql_database.Session(Path(temporary) / '角色 data.json')) as database:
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
