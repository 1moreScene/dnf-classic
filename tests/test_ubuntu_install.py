"""独立测试 Ubuntu 部署输入、TLS、启动探测和专用 MySQL 角色库。"""
from contextlib import contextmanager
from io import StringIO
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest
import mysql_database
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
sys.path.insert(0, str(ROOT/'deploy/ubuntu'))
import install
import mysql_local


@contextmanager
def isolated_mysql(folder):
    """只对测试新建的数据目录执行初始化，首个网络连接之前用 init-file 设置随机口令。"""
    exe = shutil.which('mysqld')
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    secret = secrets.token_hex(30)
    admin = folder/'test-admin.json'
    init = folder/'initialize.sql'
    admin.write_bytes(install.json_data(dict(host='127.0.0.1', port=port, user='test_admin', password=secret)))
    init.write_text(
        f"ALTER USER 'root'@'localhost' IDENTIFIED BY '{secret}';\n"
        f"CREATE USER 'test_admin'@'127.0.0.1' IDENTIFIED BY '{secret}';\n"
        "GRANT ALL PRIVILEGES ON *.* TO 'test_admin'@'127.0.0.1' WITH GRANT OPTION;\n",
        encoding='ascii')
    opts = [exe, '--no-defaults', f'--datadir={folder / "mysql-data"}', f'--port={port}',
            '--bind-address=127.0.0.1', '--mysqlx=OFF', '--skip-name-resolve',
            '--secure-file-priv=NULL', '--local-infile=OFF', f'--log-error={folder / "mysql.log"}']
    if os.name != 'nt':
        opts.append(f'--socket={folder / "mysql.sock"}')
    subprocess.run([*opts, '--initialize-insecure'], cwd=folder, check=True, timeout=80)
    with subprocess.Popen([*opts, f'--init-file={init}'], cwd=folder,
                          creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0)) as proc:
        try:
            for _ in range(150):
                if proc.poll() is not None:
                    raise RuntimeError('独立 MySQL 启动失败')
                try:
                    with mysql_local.connect(admin) as db, db.cursor() as cur:
                        cur.execute('SELECT @@datadir')
                        if Path(cur.fetchone()[0]).resolve() != (folder/'mysql-data').resolve():
                            raise RuntimeError('测试数据库目录不符')
                    break
                except Exception as error:
                    if not isinstance(error, OSError) and not type(error).__module__.startswith('pymysql'):
                        raise
                    time.sleep(.2)
            else:
                raise TimeoutError('等待独立 MySQL 超时')
            try:
                yield admin
            finally:
                # Windows 上 mysqld 可能另有子进程。测试失败时也要让已核验的临时实例自行退出。
                with mysql_local.connect(admin) as db, db.cursor() as cur:
                    cur.execute('SHUTDOWN')
                proc.wait(timeout=20)
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=10)


class Installer(unittest.TestCase):
    """安装器测试不修改系统服务、网络配置或项目数据库。"""

    def test_network(self):
        """批量起点与分段起点均应被现有服务端接受。"""
        for ports, local, fixture in [('18002', None, 'network.example.json'),
                                      ('28002,28003,28008', '18002', 'network.nat.example.json')]:
            cfg = install.network('203.0.113.10', ports, local)
            expected = json.loads((ROOT/'deploy/ubuntu'/fixture).read_text())
            self.assertEqual(cfg['listen'], expected['listen'])
            for row, sample in zip(cfg['channels'], expected['channels'], strict=True):
                self.assertEqual(row['id'], sample['id'])
                for key in ('nat', 'relay'):
                    self.assertEqual(row[key], sample[key])
                    self.assertEqual(row['public_'+key], sample.get('public_'+key, sample[key]))
        for address, ports in [('bad', '18002'), ('::1', '18002'), ('0.0.0.0', '18002'),
                               ('203.0.113.10', '65521'), ('203.0.113.10', '2000,1999,3000'),
                               ('203.0.113.10', '80'), ('203.0.113.10', '1,2')]:
            with self.assertRaises(ValueError):
                install.network(address, ports)

    def test_ca_reuse(self):
        """证书重复部署保持原样，换 IP 只更换叶证书，残缺私钥不能静默重置。"""
        from cryptography import x509
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            with self.assertRaises(ValueError):
                install.certificates(folder, '203.0.113.10', preserve=True)
            files = install.certificates(folder, '203.0.113.10')
            for key, data in files.items():
                (folder/key).write_bytes(data)
            self.assertEqual(files, install.certificates(folder, '203.0.113.10'))
            self.assertEqual(files, install.certificates(folder, '203.0.113.10', preserve=True))
            with self.assertRaises(ValueError):
                install.certificates(folder, '203.0.113.21', preserve=True)
            new = install.certificates(folder, '203.0.113.21')
            self.assertEqual([k for k in files if files[k] != new[k]], ['server.der'])
            cert = x509.load_der_x509_certificate(new['server.der'])
            ips = cert.extensions.get_extension_for_class(x509.SubjectAlternativeName).value
            self.assertEqual(ips.get_values_for_type(x509.IPAddress), [ipaddress.ip_address('203.0.113.21')])
            (folder/'server.key.der').unlink()
            with self.assertRaises(ValueError):
                install.certificates(folder, '203.0.113.21')

    def test_interactive(self):
        """交互入口接受直接回车、单个端口、内外不同端口及无效输入后的重试。"""
        args = install.argparse.Namespace(ip=None, ports=None, local_ports=None)
        with patch('builtins.input', side_effect=['203.0.113.10', '', '']):
            self.assertEqual(install.settings(args), install.network('203.0.113.10', '18002'))
        with patch('builtins.input', side_effect=['bad', '1', '', '203.0.113.10', '30000', '25000']):
            self.assertEqual(install.settings(args), install.network('203.0.113.10', '30000', '25000'))

    def test_reset_options(self):
        """仅完整重置参数可进入清库流程，预览和普通更新均不重置。"""
        with tempfile.TemporaryDirectory() as tmp, patch.object(install, 'ETC', Path(tmp)), \
                patch.object(install, 'deploy') as deploy, patch('builtins.input') as prompt, \
                patch.object(sys, 'stderr', StringIO()), patch.object(sys, 'stdout', StringIO()):
            config = install.network('203.0.113.10', '28002', '18002')
            (Path(tmp)/'network.json').write_bytes(install.json_data(config))
            for flags in (['--reset'], ['--reset-mysql', '--export-client'], ['--reset-mysql', '--ufw'],
                          ['--upgrade', '--reset-mysql'], ['--upgrade', '--ports', '18002'],
                          ['--reset-mysql', '--ports', '18002'], ['--reset-mysql', '--ip', '203.0.113.11']):
                with patch.object(sys, 'argv', ['install.py', *flags]), self.assertRaises(SystemExit) as error:
                    install.main()
                self.assertEqual(error.exception.code, 2)
            with patch.object(sys, 'argv', ['install.py', '--reset-mysql', '--plan']):
                install.main()
            deploy.assert_not_called()
            with patch.object(sys, 'argv', ['install.py', '--upgrade', '--plan']):
                install.main()
            deploy.assert_not_called()
            with patch.object(sys, 'argv', ['install.py', '--upgrade']):
                install.main()
            self.assertTrue(deploy.call_args.args[0].upgrade)
            self.assertFalse(deploy.call_args.args[0].reset_mysql)
            self.assertEqual(deploy.call_args.args[1], config)
            with patch.object(sys, 'argv', ['install.py', '--reset-mysql']):
                install.main()
            self.assertTrue(deploy.call_args.args[0].reset_mysql)
            self.assertEqual(deploy.call_args.args[1], config)
            with patch.object(sys, 'argv', ['install.py', '--ip', '203.0.113.10', '--ports', '18002']):
                install.main()
            self.assertFalse(deploy.call_args.args[0].reset_mysql)
            prompt.assert_not_called()

    def test_reset_activation(self):
        """模拟 systemd 操作，核对预检、停服、重建、启动顺序和失败后的停服状态。"""
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            app, etc = folder/'app', folder/'etc'
            config = install.network('203.0.113.10', '28002', '18002')
            tls = install.certificates(folder, config['public_ip'])
            for name in (*install.DATA, 'dnf-server', install.SERVICE):
                target = folder/name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(name.encode())
            events = []

            def reset(directory, admin, *, before_drop):
                """标记真实删库调用所在位置，避免在流程测试中连接数据库。"""
                self.assertEqual((directory, admin), (etc, folder/'admin.json'))
                events.append('check')
                before_drop()
                events.append('drop')

            def command(argv, **kwargs):
                """记录服务管理命令，不运行本机系统服务。"""
                self.assertEqual(argv[0], 'systemctl')
                events.append(argv[1])
                return subprocess.CompletedProcess(argv, 0)

            with patch.multiple(install, ETC=etc, APP=app, UNIT=app/install.SERVICE), \
                    patch.object(subprocess, 'run', side_effect=command), patch.object(install, 'write') as write, \
                    patch.object(install, 'reset_database', side_effect=reset), \
                    patch.object(install, 'healthy') as healthy, patch.object(sys, 'stderr', StringIO()):
                install.activate(folder, folder, config, tls, 42, reset_admin=folder/'admin.json')
                self.assertEqual(events, ['is-active', 'daemon-reload', 'check', 'stop', 'drop', 'restart', 'enable'])
                self.assertFalse(any(call.args[0].is_relative_to(etc) for call in write.call_args_list))
                events.clear()
                healthy.side_effect = RuntimeError('启动检查失败')
                with self.assertRaisesRegex(RuntimeError, '启动检查失败'):
                    install.activate(folder, folder, config, tls, 42, reset_admin=folder/'admin.json')
                self.assertEqual(events[-3:], ['drop', 'restart', 'stop'])

    def test_export_client(self):
        """现有部署仅导出公开入口与专用信任根，不能触发系统命令或导出私钥。"""
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            config = install.network('203.0.113.10', '28002', '18002')
            (folder/'network.json').write_bytes(install.json_data(config))
            tls = install.certificates(folder, config['public_ip'])
            for name, data in tls.items():
                (folder/name).write_bytes(data)
            with patch.object(install, 'ETC', folder), patch.object(install, 'APP', folder), \
                    patch.object(install, 'run') as command:
                install.export_client()
                command.assert_not_called()
            self.assertEqual(list((folder/'client').iterdir()), [folder/'client/connection.json'])
            public = json.loads((folder/'client/connection.json').read_bytes())
            self.assertEqual(public, dict(address='203.0.113.10:28002', ca_der=list(tls['ca.der'])))

    def test_handshake(self):
        """不传服务器地址、不安装证书，用发行资源验证真实客户端拒绝错根、注册和登录。"""
        import test_account as account
        import test_characters as game
        with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
            folder = Path(tmp)
            player = folder/'player'
            assets = player/'dnf-client'
            source = ROOT/'dnf-client'
            for dirname in ('', 'native', 'Fonts', 'Strings', 'ImagePacks2', 'SoundPacks', 'Music'):
                (assets/dirname).mkdir(parents=True, exist_ok=True)
                for path in (source/dirname).iterdir():
                    if path.is_file() and path.suffix.lower() not in {'.cfg', '.lock', '.keyset'} \
                            and path.name != 'connection.json':
                        os.link(path, assets/path.relative_to(source))
            # macOS 的无扩展名程序与 dnf-client 资源目录同名，须另存为独立文件。
            exe = player/('player' + game.CLIENT.suffix)
            shutil.copy2(game.CLIENT, exe)
            tls = install.certificates(folder, '127.0.0.1')
            wrong = install.certificates(folder, '127.0.0.1')
            for name, data in tls.items():
                (folder/name).write_bytes(data)
            env = dict(os.environ, DNF_TLS_CERT=str(folder/'server.der'),
                       DNF_TLS_KEY=str(folder/'server.key.der'),
                       DNF_SERVER_LOG_DIR=tmp, DNF_CONFIG_DIR=tmp)
            client_env = {key: value for key, value in os.environ.items() if not key.startswith('DNF_')}
            client_env.update(LOCALAPPDATA=tmp, HOME=tmp, DNF_CONFIG_DIR=tmp)
            with mysql_database.database(folder/'game.json'), \
                    subprocess.Popen([game.SERVER, '--listen', '127.0.0.1:0', '--database', folder/'game.json'],
                                  env=env, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                try:
                    line = proc.stdout.readline()
                    if not line:
                        self.fail(proc.stderr.read().decode('utf8', 'replace'))
                    address = json.loads(line)['listening']
                    config = dict(listen=address, public_ip='127.0.0.1')
                    install.probe(config, tls['ca.der'], game.pvf_digest())
                    with self.assertRaises(install.ssl.SSLCertVerificationError):
                        install.probe(config | dict(public_ip='203.0.113.99'), tls['ca.der'], game.pvf_digest())
                    with self.assertRaisesRegex(ValueError, 'PVF'):
                        install.probe(config, tls['ca.der'], bytes(32))
                    events = folder/'events.json'
                    events.write_text(json.dumps([account.click('open-register'), account.text('TestCert'),
                        account.TAB, account.text(account.SECRET), account.TAB, account.text(account.SECRET),
                        account.ENTER, account.WAIT]), encoding='utf8')
                    profile = assets/'native/connection.json'
                    for material, accepted in [(wrong, False), (tls, True)]:
                        profile.write_bytes(install.client_profile(config, material['ca.der']))
                        result = subprocess.run([exe, '--characters', '--events', events, '--inspect'],
                            env=client_env, cwd=player, timeout=75, capture_output=True)
                        self.assertEqual(result.returncode, 0, result.stderr)
                        modal = json.loads(result.stdout)['flow']['modal']
                        self.assertEqual(modal is None, accepted, (modal, result.stderr.decode('utf8', 'replace')))
                        self.assertFalse(any(player.rglob('*.der')))
                    self.assertIn('注册请求通过', (folder/'server.log').read_text(encoding='utf8'))
                    events.write_text(json.dumps([account.text('TestCert'), account.TAB,
                        account.text(account.SECRET), account.ENTER, account.WAIT]), encoding='utf8')
                    result = subprocess.run([exe, '--characters', '--events', events, '--inspect'],
                        env=client_env, cwd=player, timeout=75, capture_output=True)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertTrue(json.loads(result.stdout)['flow']['connected'])
                    profile.write_text('{}', encoding='utf8')
                    result = subprocess.run([exe, '--characters', '--inspect'], env=client_env,
                                            cwd=player, timeout=75, capture_output=True)
                    self.assertNotEqual(result.returncode, 0)
                finally:
                    proc.terminate()
                    proc.wait(timeout=10)

    @unittest.skipUnless(shutil.which('mysqld') and os.environ.get('DNF_TEST_UBUNTU_MYSQL') == '1',
                         '独立 MySQL 8 实测需设置 DNF_TEST_UBUNTU_MYSQL=1')
    def test_database(self):
        """验证空库初始化、最小授权、独立重跑和拒绝接管失去配置的原库。"""
        with tempfile.TemporaryDirectory() as tmp, isolated_mysql(Path(tmp)) as admin:
            folder = Path(tmp)
            path = folder/'server.json'
            install.credentials(folder, None, admin)
            original = path.read_bytes()
            with mysql_local.connect(path) as db, db.cursor() as cur:
                cur.execute("INSERT INTO accounts(account_name,password) VALUES ('sample','test')")
                db.commit()
                cur.execute('SHOW GRANTS')
                grants = ' '.join(row[0] for row in cur.fetchall())
                self.assertIn('SELECT, INSERT, UPDATE, DELETE', grants)
                self.assertIn('CREATE TEMPORARY TABLES', grants)
                self.assertNotIn('ALL PRIVILEGES', grants)
            # 旧版只有十六个角色槽，缺少两塔成绩、奖励与每日物品记录。升级须沿用原账号和口令。
            with mysql_local.connect(admin, database=install.DB) as db, db.cursor() as cur:
                cur.execute('SELECT @@partial_revokes')
                schema = install.DB if cur.fetchone()[0] else install.DB.replace('_', r'\_')
                cur.execute(f"REVOKE CREATE TEMPORARY TABLES ON `{schema}`.* FROM 'dnf_game'@'127.0.0.1'")
                cur.execute('ALTER TABLE characters DROP CHECK characters_slot_capacity, '
                            'ADD CONSTRAINT original_character_slots CHECK(slot_index BETWEEN 0 AND 15)')
                cur.execute('DROP TABLE tower_records, tower_reward_runs, character_daily_items')
                # 在测试实例模拟师徒功能上线前的库，先移除外键子表。
                cur.execute('DROP TABLE mentor_contributions')
                cur.execute('DROP TABLE mentor_relations,mentor_activity,mentor_daily_fatigue,mentor_account_fatigue')
            install.credentials(folder, None, admin)
            self.assertEqual(path.read_bytes(), original)
            with mysql_local.connect(path) as db, db.cursor() as cur:
                cur.execute('CREATE TEMPORARY TABLE gm_upgrade_test(id BIGINT)')
                cur.execute('SELECT account_name FROM accounts')
                self.assertEqual(cur.fetchone()[0], 'sample')
                cur.execute("INSERT INTO characters(account_id,slot_index,name,job) "
                            "SELECT account_id,19,'last',4 FROM accounts WHERE account_name='sample'")
                self.assertEqual(cur.rowcount, 1)
                cur.execute('SELECT (SELECT COUNT(*) FROM tower_records), (SELECT COUNT(*) FROM tower_reward_runs), '
                            '(SELECT COUNT(*) FROM character_daily_items)')
                self.assertEqual(cur.fetchone(), (0, 0, 0))
                cur.execute('SELECT (SELECT COUNT(*) FROM mentor_activity), (SELECT COUNT(*) FROM mentor_relations), '
                            '(SELECT COUNT(*) FROM mentor_contributions), (SELECT COUNT(*) FROM mentor_daily_fatigue), '
                            '(SELECT COUNT(*) FROM mentor_account_fatigue)')
                self.assertEqual(cur.fetchone(), (0, 0, 0, 0, 0))
            path.unlink()
            with self.assertRaisesRegex(ValueError, '已有'):
                install.credentials(folder, None, admin)

    @unittest.skipUnless(shutil.which('mysqld') and os.environ.get('DNF_TEST_UBUNTU_MYSQL') == '1',
                         '独立 MySQL 8 实测需设置 DNF_TEST_UBUNTU_MYSQL=1')
    def test_reset_database(self):
        """只重建已登记实例的游戏库，不保留旧存档或改变其他库、连接配置和授权。"""
        def populate(folder, admin):
            """为两个独立实例建立同名角色库，避免错连时仅因目标库缺失而报错。"""
            install.credentials(folder, None, admin)
            with mysql_local.connect(folder/'server.json') as db, db.cursor() as cur:
                cur.execute("INSERT INTO accounts(account_name,password) VALUES ('sample','test')")
                cur.execute("INSERT INTO characters(account_id,slot_index,name,job) "
                            "VALUES (LAST_INSERT_ID(),0,'first',1)")
                db.commit()

        def state(folder):
            """从游戏账号核对连接身份、权限和存档数量。"""
            with mysql_local.connect(folder/'server.json') as db, db.cursor() as cur:
                cur.execute('SELECT @@server_uuid, CURRENT_USER(), DATABASE()')
                identity = cur.fetchone()
                cur.execute('SHOW GRANTS')
                grants = set(cur.fetchall())
                cur.execute('SELECT (SELECT COUNT(*) FROM accounts), (SELECT COUNT(*) FROM characters)')
                return identity, grants, cur.fetchone()

        with tempfile.TemporaryDirectory() as tmp, isolated_mysql(Path(tmp)) as admin:
            folder = Path(tmp)/'etc'
            folder.mkdir()
            path = folder/'server.json'
            populate(folder, admin)
            original = path.read_bytes()
            before = state(folder)
            self.assertEqual(before[2], (1, 1))
            with mysql_local.connect(admin) as db, db.cursor() as cur:
                cur.execute('CREATE DATABASE unrelated')
                cur.execute('CREATE TABLE unrelated.marker (id INT PRIMARY KEY)')
                cur.execute('INSERT INTO unrelated.marker VALUES (42)')
                db.commit()
                cur.execute('SHOW DATABASES')
                databases = set(cur.fetchall())
            files = set(folder.iterdir())
            path.write_bytes(install.json_data(json.loads(original) | dict(database='unrelated')))
            with self.assertRaises(ValueError):
                install.reset_database(folder, admin)
            path.write_bytes(original)
            with tempfile.TemporaryDirectory() as second, isolated_mysql(Path(second)) as other:
                populate(Path(second), other)
                untouched = state(Path(second))
                with self.assertRaises(ValueError):
                    install.reset_database(folder, other)
                self.assertEqual(state(Path(second)), untouched)
            self.assertEqual(state(folder), before)

            def stop_failed():
                """模拟服务无法停止，旧库必须仍可读取。"""
                raise RuntimeError('停服失败')

            with self.assertRaisesRegex(RuntimeError, '停服失败'):
                install.reset_database(folder, admin, before_drop=stop_failed)
            self.assertEqual(state(folder), before)
            # 旧版账号缺少新版启动权限时不能先停服清库。普通升级补权后才能继续。
            with mysql_local.connect(admin) as db, db.cursor() as cur:
                cur.execute('SELECT @@partial_revokes')
                schema = install.DB if cur.fetchone()[0] else install.DB.replace('_', r'\_')
                cur.execute(f"REVOKE CREATE TEMPORARY TABLES ON `{schema}`.* FROM 'dnf_game'@'127.0.0.1'")
            with self.assertRaisesRegex(ValueError, '无法创建临时表'):
                install.reset_database(folder, admin, before_drop=stop_failed)
            self.assertEqual(state(folder)[2], (1, 1))
            install.credentials(folder, None, admin)
            self.assertEqual(state(folder), before)
            install.reset_database(folder, admin)
            self.assertEqual(path.read_bytes(), original)
            self.assertEqual(set(folder.iterdir()), files)
            self.assertEqual(state(folder), (*before[:2], (0, 0)))
            ddl = (ROOT/'crates/server/mysql.sql').read_text(encoding='utf8')
            with mysql_local.connect(admin, database=install.DB) as db, db.cursor() as cur:
                cur.execute('SHOW DATABASES')
                self.assertEqual(set(cur.fetchall()), databases)
                cur.execute('SELECT id FROM unrelated.marker')
                self.assertEqual(cur.fetchall(), ((42,),))
                cur.execute('SELECT version FROM schema_version')
                self.assertEqual(cur.fetchall(), ((3,),))
                cur.execute('SHOW TABLES')
                self.assertEqual({row[0] for row in cur}, set(re.findall(r'^CREATE TABLE (\w+)', ddl, re.M)))
                cur.execute('SHOW TRIGGERS')
                self.assertEqual({row[0] for row in cur}, set(re.findall(r'^CREATE TRIGGER (\w+)', ddl, re.M)))
            # 旧账号和角色名应能再次使用，普通升级须保留新写入的数据。
            populate(folder, admin)
            install.credentials(folder, None, admin)
            self.assertEqual(state(folder), before)


if __name__ == '__main__':
    unittest.main()
