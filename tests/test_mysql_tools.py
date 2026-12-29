"""检查迁移配置和旧文件快照，游戏存档始终使用隔离 MySQL。"""
from contextlib import closing
from datetime import datetime
from pathlib import Path
import json
import os
import sqlite3
import ssl
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import migrate_mysql
import mysql_local


class Migration(unittest.TestCase):
    """迁移角色存档前校验远程连接，独立保存受保护的本地快照。"""

    def test_remote_tls(self):
        """数据库未指定可信 CA 或显式禁用 TLS 时，不能把管理账号交给驱动。"""
        with tempfile.TemporaryDirectory() as root, patch('pymysql.connect') as driver:
            path = Path(root) / 'admin.json'
            base = dict(host='db.example.invalid', user='admin')
            for extra in ({}, {'ssl_disabled': True, 'ssl_ca': 'ca.pem'}):
                path.write_text(json.dumps(base | extra), encoding='utf-8')
                with self.assertRaises(ValueError):
                    mysql_local.connect(path)
            driver.assert_not_called()
            for key in ('ca', 'ssl_ca'):
                path.write_text(json.dumps(base | {key: 'ca.pem'}), encoding='utf-8')
                mysql_local.connect(path)
                settings = driver.call_args.kwargs
                self.assertEqual(settings['ssl_ca'], 'ca.pem')
                self.assertTrue(settings['ssl_verify_cert'])
                self.assertTrue(settings['ssl_verify_identity'])
            path.write_text(json.dumps(dict(host='127.0.0.1')), encoding='utf-8')
            mysql_local.connect(path)
            self.assertEqual(driver.call_args.kwargs['host'], '127.0.0.1')

    def test_driver_tls_context(self):
        """使用驱动本身构造连接，禁止发起网络请求，核对校验选项不能被配置关闭。"""
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / 'admin.json'
            path.write_text(json.dumps(dict(host='db.example.invalid', ca='ca.pem',
                                            ssl_verify_cert=False, ssl_verify_identity=False)), encoding='utf-8')
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            with patch('ssl.create_default_context', return_value=context) as create:
                db = mysql_local.connect(path, defer_connect=True)
            self.assertEqual(create.call_args.kwargs['cafile'], 'ca.pem')
            self.assertTrue(db.ssl and db.ctx.check_hostname)
            self.assertEqual(db.ctx.verify_mode, ssl.CERT_REQUIRED)

    def test_driver_tls_legacy_options(self):
        """原有 ssl 字典中的证书目录和密码套件仍交给驱动，不能关闭身份验证。"""
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / 'admin.json'
            options = dict(ca='ca.pem', capath='certs', cipher='HIGH', check_hostname=False, verify_mode=False)
            path.write_text(json.dumps(dict(host='db.example.invalid', ssl=options)), encoding='utf-8')
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            with patch('ssl.create_default_context', return_value=context) as create, \
                    patch.object(context, 'set_ciphers', wraps=context.set_ciphers) as ciphers:
                db = mysql_local.connect(path, defer_connect=True)
            create.assert_called_once_with(cafile='ca.pem', capath='certs')
            ciphers.assert_called_once_with('HIGH')
            self.assertTrue(db.ssl and db.ctx.check_hostname)
            self.assertEqual(db.ctx.verify_mode, ssl.CERT_REQUIRED)

    def test_reject_invalid_snapshot(self):
        """源库检查失败时不打开目标连接，原文件应能立即重新打开。"""
        with tempfile.TemporaryDirectory() as root, patch.object(migrate_mysql, 'connect') as driver:
            path = Path(root) / 'old.sqlite'
            with closing(sqlite3.connect(path)) as db:
                db.execute('CREATE TABLE schema_version(version INTEGER)')
                db.execute('INSERT INTO schema_version VALUES(2)')
                db.commit()
            with self.assertRaises(ValueError):
                migrate_mysql.migrate(None, 'test_archive', path, verify_only=True)
            driver.assert_not_called()
            path.rename(path.with_suffix('.old'))

    def test_migration_and_verify(self):
        """用 MySQL 角色导出旧格式输入文件，再迁入第二个隔离 MySQL 库逐表核验。"""
        import test_characters as characters
        import mysql_database
        fixture = characters.CharacterTests()
        fixture.setUp()
        self.addCleanup(fixture.tearDown)
        player = fixture.peer()
        player.roster()
        self.assertEqual(player.create('迁移甲')[0], b'\1')
        fixture.stop()
        # SQLite 仅是转换器的输入文件格式，不让频道以它作为后端。
        with closing(mysql_database.Session(fixture.root/'characters.json')) as source, \
                closing(sqlite3.connect(fixture.root/'characters.sqlite')) as old, old:
            for table in migrate_mysql.TABLES:
                if table in {'character_entry_usage', 'gm_repeat_rewards'}:
                    continue
                fields = [v[0] for v in source.execute(f'SELECT * FROM {table} LIMIT 0').description
                          if v[0] != 'gm_enabled']
                names = [f'`{field}`' for field in fields]
                if table in ('accounts', 'characters'):
                    names[0] += ' INTEGER PRIMARY KEY AUTOINCREMENT'
                old.execute(f"CREATE TABLE {table} ({','.join(names)})")
                rows = source.execute(f"SELECT {','.join(f'`{c}`' for c in fields)} FROM {table}").fetchall()
                old.executemany(f"INSERT INTO {table} VALUES({','.join(['?']*len(fields))})", rows)
            old.execute("UPDATE sqlite_sequence SET seq=20 WHERE name='characters'")
        with patch.object(migrate_mysql, 'ROOT', fixture.root), \
                migrate_mysql.isolated_database(fixture.root / 'characters.sqlite') as (config, name):
            backup, = (fixture.root / 'runtime/backups').glob('before-mysql-*.sqlite')
            migrate_mysql.migrate(mysql_local.ADMIN, name, backup, verify_only=True)
            with mysql_local.connect(config) as db, db.cursor() as cur:
                cur.execute('SELECT name,gm_enabled FROM characters JOIN accounts USING(account_id)')
                self.assertEqual(cur.fetchall(), (('迁移甲', 0),))
                cur.execute("INSERT INTO characters(account_id,slot_index,name,job) SELECT account_id,1,'新角色',5 FROM accounts LIMIT 1")
                self.assertEqual(cur.lastrowid, 21)

    def test_snapshot(self):
        """同一时刻发起的两次备份各自保留当时已提交的行，不覆盖第一份。"""
        with tempfile.TemporaryDirectory() as folder, patch.object(migrate_mysql, 'ROOT', Path(folder)), \
                patch.object(migrate_mysql, 'datetime') as clock:
            clock.now.return_value = datetime(2026, 1, 1)
            source = Path(folder) / 'old.sqlite'
            with closing(sqlite3.connect(source)) as db:
                db.execute("CREATE TABLE saved (n INTEGER)")
                db.execute("INSERT INTO saved VALUES(1)")
                db.commit()
                first = migrate_mysql.snapshot(source)
                db.execute("INSERT INTO saved VALUES(2)")
                db.commit()
                second = migrate_mysql.snapshot(source)
            self.assertNotEqual(first, second)
            for count, path in enumerate((first, second), 1):
                if os.name != 'nt':
                    self.assertEqual(path.stat().st_mode & 0o077, 0)
                with closing(sqlite3.connect(path)) as copy:
                    self.assertEqual(copy.execute("SELECT count(*) FROM saved").fetchone(), (count,))
