"""检查角色库的创建、升级、访问权限和连接配置，全部使用隔离 MySQL。"""
from io import StringIO
from pathlib import Path
import json
import ssl
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import migrate_mysql
import mysql_local


class Migration(unittest.TestCase):
    """核对同库升级、重复执行、约束及远程连接。"""

    def test_guild_services_upgrade(self):
        """在临时库核对部分安装、二次启动、外键和已有角色数据，任何失败都不能影响现库。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                def definitions():
                    """只读取当前临时角色库的公会、仓库及势力战增补表。"""
                    rows = {}
                    for table in migrate_mysql.GUILD_TABLES:
                        cur.execute(f"SHOW CREATE TABLE {table}")
                        rows[table] = cur.fetchone()[1]
                    return rows

                fresh = definitions()
                cur.execute("INSERT INTO guilds(name) VALUES('guild test')")
                for table in reversed(migrate_mysql.GUILD_TABLES):
                    cur.execute(f"DROP TABLE {table}")
                for _ in range(2):
                    migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                    self.assertEqual(definitions(), fresh)
                # 管理员直接执行的 SQL 与自动升级必须生成相同的列、外键和约束。
                for table in reversed(migrate_mysql.GUILD_TABLES):
                    cur.execute(f"DROP TABLE {table}")
                for _ in range(2):
                    for filename in ('guild_presence_upgrade.sql', 'guild_storage_upgrade.sql', 'power_war_upgrade.sql'):
                        script = (migrate_mysql.ROOT / 'crates/server' / filename).read_text('utf8')
                        for statement in script.split(';'):
                            if statement.strip():
                                cur.execute(statement)
                    self.assertEqual(definitions(), fresh)
                cur.execute("DROP TABLE power_war_hp")
                cur.execute("DROP TABLE power_war_members, guild_storage_log")
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                self.assertEqual(definitions(), fresh)
                cur.execute("SELECT name FROM guilds")
                self.assertEqual(cur.fetchall(), (("guild test",),))
                # 已有旧场次、雕像及留言的频道缺少勋章和判罚相关表。升级不追授勋章，也不覆盖旧快照。
                cur.execute("DROP TABLE power_war_guild_ranks, power_war_ghosts, character_power_status")
                cur.execute("INSERT INTO power_war_rounds VALUES(1,100,200,2,2)")
                cur.execute("INSERT INTO power_war_ranking VALUES(1,2,1,0,0,X'00')")
                cur.execute("INSERT INTO power_war_messages VALUES(1,1,'原留言')")
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                self.assertEqual(definitions(), fresh)
                cur.execute("SELECT COUNT(*) FROM power_war_guild_ranks")
                self.assertEqual(cur.fetchone(), (0,))
                cur.execute("INSERT INTO power_war_guild_ranks SELECT 1,guild_id,100 FROM guilds")
                cur.execute("DELETE FROM power_war_rounds WHERE channel=1")
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("SELECT place FROM power_war_guild_ranks")
                self.assertEqual(cur.fetchall(), ((100,),))
                cur.execute("SELECT message FROM power_war_messages")
                self.assertEqual(cur.fetchall(), (('原留言',),))
                cur.execute("DELETE FROM power_war_ranking WHERE channel=1")
                cur.execute("SELECT COUNT(*) FROM power_war_guild_ranks")
                self.assertEqual(cur.fetchone(), (0,))

    def test_assault_hp_upgrade(self):
        """原频道有参战者时单独补表。不能因补表或再次启动改战绩，同角色不同频道分别保存。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                cur.execute("DROP TABLE power_war_hp")
                cur.execute("INSERT INTO accounts(account_id,account_name,password) VALUES(1,'power','fixture')")
                cur.execute("INSERT INTO characters(character_id,account_id,slot_index,name,job) VALUES(1,1,0,'power',2)")
                cur.execute("INSERT INTO power_war_rounds VALUES(1,10,50,1,0),(10,10,50,1,0)")
                cur.execute("INSERT INTO power_war_members VALUES(1,1,1,1,4,3),(10,1,1,1,2,1)")
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("SELECT COUNT(*) FROM power_war_hp")
                self.assertEqual(cur.fetchone(), (0,))
                cur.execute("INSERT INTO power_war_hp VALUES(1,1,63),(10,1,0)")
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("SELECT channel,kills,streak,hp_percent FROM power_war_members "
                            "JOIN power_war_hp USING(channel,character_id) ORDER BY channel")
                self.assertEqual(cur.fetchall(), ((1,4,3,63),(10,2,1,0)))
                cur.execute("DELETE FROM power_war_rounds WHERE channel=1")
                cur.execute("SELECT * FROM power_war_hp")
                self.assertEqual(cur.fetchall(), ((10,1,0),))
                cur.execute("DELETE FROM characters WHERE character_id=1")
                cur.execute("SELECT * FROM power_war_hp")
                self.assertFalse(cur.fetchall())

    def test_power_war_lifetime(self):
        """原场次和上次成绩的删除范围不同，判罚由角色持有。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                cur.execute("INSERT INTO accounts(account_id,account_name,password) VALUES(1,'power','fixture')")
                cur.execute("INSERT INTO characters(character_id,account_id,slot_index,name,job) VALUES(1,1,0,'power',2)")
                cur.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'power')")
                cur.execute("INSERT INTO power_war_rounds VALUES(1,10,50,1,0)")
                cur.execute("INSERT INTO power_war_ghosts VALUES(1,1,35)")
                cur.execute("INSERT INTO character_power_status VALUES(1,80,20)")
                cur.execute("INSERT INTO power_war_ranking VALUES(1,1,1,0,0,X'00')")
                cur.execute("INSERT INTO power_war_guild_ranks VALUES(1,1,2)")
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("DELETE FROM power_war_rounds WHERE channel=1")
                cur.execute("SELECT * FROM power_war_ghosts")
                self.assertFalse(cur.fetchall())
                cur.execute("SELECT * FROM power_war_guild_ranks")
                self.assertEqual(cur.fetchall(), ((1, 1, 2),))
                cur.execute("DELETE FROM guilds WHERE guild_id=1")
                cur.execute("SELECT * FROM power_war_guild_ranks")
                self.assertFalse(cur.fetchall())
                cur.execute("SELECT * FROM character_power_status")
                self.assertEqual(cur.fetchall(), ((1, 80, 20),))
                cur.execute("DELETE FROM characters WHERE character_id=1")
                cur.execute("SELECT * FROM character_power_status")
                self.assertFalse(cur.fetchall())

    def test_auction_and_store_upgrade(self):
        """仅在新建临时库模拟无交易表的旧版本，独立 SQL 与 v3 连续两次升级后均匹配新库。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                tables = ("auction_escrow", "auction_mail", "private_store_items")
                def definitions():
                    """对照列顺序、默认值、约束和索引。"""
                    result = []
                    for table in tables:
                        cur.execute(f"SHOW CREATE TABLE {table}")
                        result.append(cur.fetchone()[1])
                    return result
                fresh = definitions()
                cur.execute("DROP TABLE auction_escrow,auction_mail,private_store_items")
                for _ in range(2):
                    migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                    self.assertEqual(definitions(), fresh)
                cur.execute("DROP TABLE auction_escrow,auction_mail,private_store_items")
                for _ in range(2):
                    for path in ("auction_upgrade.sql", "private_store_upgrade.sql"):
                        script = (migrate_mysql.ROOT / "crates/server" / path).read_text(encoding="utf-8")
                        for sql in script.split(";"):
                            if sql.strip():
                                cur.execute(sql)
                    self.assertEqual(definitions(), fresh)

    def test_guild_and_blacklist_upgrade(self):
        """旧公会只保留编号和名称，复核关联记录、自增上限、重复启动、备注和黑名单表。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                cur.execute("DROP TABLE character_blacklist_reputation,account_blacklist")
                cur.execute("ALTER TABLE guild_members DROP COLUMN joined_at, DROP COLUMN memo")
                cur.execute("ALTER TABLE guilds ADD COLUMN address VARCHAR(255) UNIQUE NOT NULL")
                cur.execute("INSERT INTO accounts(account_name,password) VALUES('guildtest','fixture')")
                cur.execute("INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,0,'会长',2)", (cur.lastrowid,))
                owner = cur.lastrowid
                cur.execute("INSERT INTO guilds(guild_id,name,address) VALUES(12,'同盟','old12'),(30,'已解散','old30')")
                cur.execute("DELETE FROM guilds WHERE guild_id=30")
                cur.execute("INSERT INTO guild_state(guild_id,master,experience) VALUES(12,%s,1200)", (owner,))
                cur.execute("INSERT INTO guild_messages VALUES(12,'施工中')")
                cur.execute("INSERT INTO guild_members VALUES(%s,12,1)", (owner,))
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("SELECT * FROM guilds")
                self.assertEqual(cur.fetchall(), ((12, '同盟'),))
                cur.execute("SELECT master,experience,message FROM guild_state JOIN guild_messages USING(guild_id)")
                self.assertEqual(cur.fetchone(), (owner,1200,'施工中'))
                cur.execute("INSERT INTO guilds(name) VALUES('重聚')")
                self.assertEqual(cur.lastrowid,31)
                cur.execute("SELECT grade,joined_at,memo FROM guild_members WHERE character_id=%s", (owner,))
                self.assertEqual(cur.fetchone(), (1, 0, ''))
                cur.execute("UPDATE guild_members SET joined_at=111,memo='晚点到'")
                cur.execute("INSERT INTO account_blacklist SELECT account_id,%s,1 FROM accounts", (owner,))
                cur.execute("INSERT INTO character_blacklist_reputation(character_id) VALUES(%s)", (owner,))
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("SELECT g.joined_at,g.memo,b.created_at,r.black_point FROM guild_members g "
                            "JOIN account_blacklist b ON b.target_character=g.character_id "
                            "JOIN character_blacklist_reputation r ON r.character_id=g.character_id")
                self.assertEqual(cur.fetchall(), ((111,'晚点到',1,0),))

    def test_character_slot_expansion(self):
        """把旧十六槽库扩到二十槽，复查原主键、子表和重复启动，拒绝越界及重号。"""
        import pymysql
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                cur.execute("ALTER TABLE characters DROP CHECK characters_slot_capacity, "
                            "ADD CONSTRAINT original_character_slots CHECK(slot_index BETWEEN 0 AND 15)")
                cur.execute("INSERT INTO accounts(account_name,password) VALUES('slots','fixture')")
                account = cur.lastrowid
                cur.execute("INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,15,'original',2)", (account,))
                original = cur.lastrowid
                cur.execute("INSERT INTO character_area VALUES(%s,1,2,3,4,0)", (original,))
                with self.assertRaises(pymysql.MySQLError):
                    cur.execute("INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,16,'new',5)", (account,))
                migrate_mysql.expand_character_slots(mysql_local.ADMIN, config)
                migrate_mysql.expand_character_slots(mysql_local.ADMIN, config)
                cur.execute("INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,19,'last',4)", (account,))
                cur.execute("SELECT character_id,slot_index,x,y FROM characters JOIN character_area USING(character_id)")
                self.assertEqual(cur.fetchall(), ((original, 15, 3, 4),))
                for invalid in (-1, 19, 20):
                    with self.assertRaises(pymysql.MySQLError):
                        cur.execute("INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,%s,'extra',4)",
                                    (account, invalid))

    def test_creature_upgrade(self):
        """从没有昵称或饲料效果表的旧库连续升级两次，验证实例与成长数据。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                cur.execute("DROP TABLE creature_feed_effects")
                cur.execute("ALTER TABLE character_creatures DROP COLUMN name")
                cur.execute("INSERT INTO accounts(account_name,password) VALUES('pets','fixture')")
                cur.execute("INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,0,'owner',2)", (cur.lastrowid,))
                cur.execute("INSERT INTO character_creatures(character_id,item_key,experience,level,stomach) "
                            "VALUES(%s,63003,171,15,78.5)", (cur.lastrowid,))
                uid = cur.lastrowid
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("INSERT INTO creature_feed_effects VALUES(%s,24,500,100,-20)", (uid,))
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("SELECT creature_uid,name,level,experience,stomach,charge_rate "
                            "FROM character_creatures JOIN creature_feed_effects USING(creature_uid)")
                self.assertEqual(cur.fetchall(), ((uid, '', 15, 171, 78.5, -20),))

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

    def test_create_only(self):
        """命令行不接受旧的导入和校验参数，也不能隐式建库或覆盖已有库。"""
        import pymysql
        for options in ([], ["--source", "old"], ["--verify", "old"], ["--empty", "--source", "old"]):
            with self.subTest(options=options), patch.object(sys, 'argv', ['migrate_mysql.py', *options]), \
                    patch.object(sys, 'stderr', StringIO()), patch.object(migrate_mysql, 'connect') as driver:
                with self.assertRaises(SystemExit) as error:
                    migrate_mysql.main()
                self.assertEqual(error.exception.code, 2)
                driver.assert_not_called()
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(config, autocommit=True) as db, db.cursor() as cur:
                cur.execute("INSERT INTO accounts(account_name,password) VALUES('kept','fixture')")
                with self.assertRaises(pymysql.MySQLError) as error:
                    migrate_mysql.create_database(mysql_local.ADMIN, name)
                self.assertEqual(error.exception.args[0], 1007)
                cur.execute("SELECT account_name FROM accounts")
                self.assertEqual(cur.fetchall(), (('kept',),))

    def test_server_driver(self):
        """开发、测试及打包特性都应使用同一个 MySQL 驱动，连间接依赖也要检查。"""
        import subprocess
        drivers = []
        for args in ([], ['--features', 'packaged'], ['--all-features']):
            with self.subTest(args=args):
                tree = subprocess.check_output(
                    ['cargo', 'tree', '--offline', '--locked', '-p', 'dnf-server', '--prefix', 'none',
                     '--format', '{p}', *args], cwd=migrate_mysql.ROOT, text=True, encoding='utf8')
                self.assertNotIn('sqlite', tree.lower())
                versions = {line.split()[1] for line in tree.splitlines() if line.startswith('mysql v')}
                self.assertEqual(len(versions), 1)
                drivers.append(versions)
        self.assertTrue(all(driver == drivers[0] for driver in drivers))

    def test_server_requires_mysql(self):
        """两个构建均应在监听前拒绝非配置文件，不能创建文件或改动已有内容。"""
        import subprocess
        from test_characters import ROOT, SERVER
        if not SERVER.is_file():
            self.skipTest('请先构建服务端')
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'characters.db'
            for existing in (False, True):
                if existing:
                    path.write_bytes(b'fixture')
                run = subprocess.run([str(SERVER), '--listen', '127.0.0.1:0', '--database', str(path)],
                                     cwd=ROOT, capture_output=True, timeout=20)
                self.assertNotEqual(run.returncode, 0)
                self.assertNotIn(b'listening', run.stdout)
                self.assertIn(b'MySQL JSON', run.stderr)
                self.assertEqual(list(path.parent.iterdir()), [path] if existing else [])
                if existing:
                    self.assertEqual(path.read_bytes(), b'fixture')
