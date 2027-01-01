"""只在隔离 MySQL 临时库检查师徒增量建表、关系级联和断线写回。"""
import os
from pathlib import Path
from struct import pack, unpack_from
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import migrate_mysql
import mysql_local


class MentorSchema(unittest.TestCase):
    """保持 MySQL 全新建库、自动补表和管理员升级脚本含义一致。"""

    def test_mysql_upgrade(self):
        """重复升级和部分缺表不清空进度，关系解除只删除尚未结算的贡献。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(mysql_local.ADMIN, database=name, autocommit=True) as db, db.cursor() as cur:
                def definitions():
                    """读取当前临时库内各表列、主键、索引和外键定义。"""
                    result = {}
                    for table in migrate_mysql.MENTOR_TABLES:
                        cur.execute(f'SHOW CREATE TABLE {table}')
                        result[table] = cur.fetchone()[1]
                    return result

                fresh = definitions()
                for scripted in (False, True):
                    for table in reversed(migrate_mysql.MENTOR_TABLES):
                        cur.execute(f'DROP TABLE {table}')
                    for _ in range(2):
                        if scripted:
                            for statement in (migrate_mysql.ROOT / 'crates/server/mentor_upgrade.sql').read_text().split(';'):
                                if statement.strip():
                                    cur.execute(statement)
                        else:
                            migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                        self.assertEqual(definitions(), fresh)
                cur.execute("INSERT INTO accounts(account_id,account_name,password) VALUES(1,'mentor','fixture')")
                cur.execute("INSERT INTO characters(character_id,account_id,slot_index,name,job) "
                            "VALUES(1,1,0,'师父',0),(2,1,1,'徒弟',0)")
                cur.execute('ALTER TABLE characters ADD COLUMN cof BIGINT NOT NULL DEFAULT 987654')
                cur.execute('INSERT INTO mentor_relations VALUES(2,1,37,100)')
                cur.execute('INSERT INTO mentor_activity VALUES(2,100,0)')
                cur.execute('INSERT INTO mentor_contributions VALUES(2,1,1800,12)')
                cur.execute('INSERT INTO mentor_daily_fatigue VALUES(1,20,4)')
                cur.execute('DROP TABLE mentor_account_fatigue')
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                self.assertEqual(definitions(), fresh)
                cur.execute('SELECT r.experience,r.joined_at,t.gold,t.fatigue,a.registered_at,f.amount,c.cof '
                            'FROM mentor_relations r JOIN mentor_contributions t USING(student_id) '
                            'JOIN mentor_activity a ON a.character_id=r.student_id '
                            'JOIN mentor_daily_fatigue f ON f.character_id=r.mentor_id '
                            'JOIN characters c ON c.character_id=r.mentor_id')
                self.assertEqual(cur.fetchall(), ((37, 100, 1800, 12, 100, 4, 987654),))
                cur.execute('DELETE FROM mentor_relations WHERE student_id=2')
                cur.execute('SELECT (SELECT COUNT(*) FROM mentor_activity),'
                            '(SELECT COUNT(*) FROM mentor_contributions), (SELECT amount FROM mentor_daily_fatigue)')
                self.assertEqual(cur.fetchone(), (1, 0, 4))


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '需显式选择专用 MySQL 频道测试')
class MentorDeparture(unittest.TestCase):
    """真实断线时独立检查体力、师徒返还、在线地址和公会名册的清理。"""

    def pair(self, t, cur):
        """在两个频道通过实际命令登记师徒，提供一笔可结算的贡献和疲劳余额。"""
        from test_mentor import change_level, enter, request, until, text, guild_players

        master, student = guild_players(t, 1, 10)
        for peer in (master, student):
            peer.sock.settimeout(float(os.getenv('DNF_TEST_PEER_TIMEOUT', '30')))
        change_level(t, cur, master, 18)
        enter(student, master, 1)
        self.assertEqual(request(master, 80, b'\1'), bytes([1, 2, 1]) + text(student.name))
        until(student, 0, 74)
        until(master, 1, 82)
        until(student, 1, 82)
        cur.execute('SELECT student_id,mentor_id FROM mentor_relations')
        sid, mid = cur.fetchone()
        cur.execute('SELECT gold FROM character_progress WHERE character_id=%s', (mid,))
        before = cur.fetchone()[0]
        cur.execute('INSERT INTO mentor_contributions VALUES(%s,%s,1000,100)', (sid, mid))
        cur.execute('UPDATE characters SET used_fatigue=80 WHERE character_id=%s', (mid,))
        return master, student, sid, mid, before

    def test_stamina_rollback(self):
        """触发器只拒绝徒弟体力写回，师父收到已提交奖励、下线和最终余额，仍能离线断绝。"""
        from mysql_fixture import isolated, connect
        from test_mentor import request, until, text, roster, member

        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            master, student, sid, _, before = self.pair(t, cur)
            cur.execute('UPDATE character_progress SET stamina_updated_at=0 WHERE character_id=%s', (sid,))
            cur.execute("CREATE TRIGGER fixture_stamina BEFORE UPDATE ON character_progress FOR EACH ROW "
                        "BEGIN IF OLD.character_id=%s THEN SIGNAL SQLSTATE '45000' "
                        "SET MESSAGE_TEXT='fixture reject stamina'; END IF; END", (sid,))
            student.close()
            frames = [master.receive() for _ in range(4)]
            self.assertCountEqual([row[:2] for row in frames], [(0, 76), (0, 72), (0, 14), (0, 36)])
            bodies = {op: data for _, op, data in frames}
            self.assertEqual(bodies[72], bytes([0, 10, 2]) + text(student.name))
            # 亲密度 1 级，在线 1/5。原单精度比例乘 1000 和 100，截断后为 19 和 1。
            self.assertEqual(bodies[76], pack('<IH', 19, 1) + text(student.name))
            self.assertEqual(unpack_from('<BHHII', bodies[14]), (0, 1, 0, 0, before + 19))
            self.assertEqual(unpack_from('<H', bodies[36])[0], 79)
            self.assertEqual(request(master, 82), roster(None, member(255, 1, student.name)))
            cur.execute('SELECT stamina_updated_at,(SELECT count(*) FROM mentor_contributions) '
                        'FROM character_progress WHERE character_id=%s', (sid,))
            self.assertEqual(cur.fetchone(), (0, 0))
            cur.execute('DROP TRIGGER fixture_stamina')
            self.assertEqual(request(master, 81, text(student.name)), b'\1' + text(student.name))
            self.assertEqual(until(master, 1, 82), roster())

    def test_settlement_rollback(self):
        """最后一步消费贡献失败时回滚奖励，独立投递师徒及公会下线，仍须上报错误。"""
        from mysql_fixture import isolated, connect
        from test_mentor import request, text, roster, member

        with (tempfile.TemporaryDirectory() as logs, patch.dict(os.environ, DNF_SERVER_LOG_DIR=logs),
              isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur):
            master, student, sid, mid, before = self.pair(t, cur)
            cur.execute("INSERT INTO guilds(guild_id,name) VALUES(9,'同盟')")
            cur.execute('INSERT INTO guild_state(guild_id,master) VALUES(9,%s)', (mid,))
            cur.execute('INSERT INTO guild_members(character_id,guild_id,grade) VALUES(%s,9,1),(%s,9,4)',
                        (mid, sid))
            header = b'\1' + pack('<I', 9) + text('同盟') + pack('<IH', 0, 2)
            self.assertTrue(request(master, 70).startswith(header + b'\2'))
            cur.execute("CREATE TRIGGER fixture_settle BEFORE DELETE ON mentor_contributions FOR EACH ROW "
                        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='fixture reject settlement'")
            student.close()
            # 本次清理以服务端写入原始数据库错误为界，避免在收取 72 后抢先读取公会下线时间。
            path = Path(logs) / 'server.log'
            deadline = time.monotonic() + master.sock.gettimeout()
            while 'fixture reject settlement' not in path.read_text(encoding='utf-8'):
                self.assertLess(time.monotonic(), deadline, '离线时未报告师徒结算错误')
                time.sleep(.05)
            cur.execute('SELECT login_at>0,logout_at>=login_at FROM character_presence WHERE character_id=%s',
                        (sid,))
            self.assertEqual(cur.fetchone(), (1, 1))
            self.assertEqual(master.receive(), (0, 72, bytes([0, 10, 2]) + text(student.name)))
            self.assertEqual(master.receive(), (0, 64, bytes([0, 10]) + text(student.name)))
            kind, op, page = master.receive()
            self.assertEqual((kind, op), (1, 70))
            self.assertTrue(page.startswith(header + b'\1' + text(master.name)))
            self.assertNotIn(text(student.name), page)
            self.assertEqual(request(master, 82), roster(None, member(255, 1, student.name)))
            cur.execute('SELECT p.gold,c.used_fatigue FROM character_progress p JOIN characters c '
                        'USING(character_id) WHERE character_id=%s', (mid,))
            self.assertEqual(cur.fetchone(), (before, 80))
            cur.execute('SELECT student_id,mentor_id,gold,fatigue FROM mentor_contributions')
            self.assertEqual(cur.fetchall(), ((sid, mid, 1000, 100),))
            cur.execute('SELECT (SELECT count(*) FROM mentor_daily_fatigue),'
                        '(SELECT count(*) FROM mentor_account_fatigue)')
            self.assertEqual(cur.fetchone(), (0, 0))
            cur.execute('DROP TRIGGER fixture_settle')


if __name__ == '__main__':
    unittest.main()
