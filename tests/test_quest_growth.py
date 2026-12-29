"""用真实频道检查任务结算时永久属性越界、事务回滚和重登。"""
from contextlib import closing
import struct
import unittest

import mysql_database
import test_characters
import test_town_presence
from test_career_chains import source


class QuestGrowth(unittest.TestCase):
    """预置已达成的任务，后续交付、用石和重登均经过协议。"""
    fixture = test_characters.CharacterTests
    setUp, tearDown = fixture.setUp, fixture.tearDown
    start, stop, peer = fixture.start, fixture.stop, fixture.peer

    def check_growth(self, quest, level, stones, before, after, level_up):
        """检查封顶前后的力量、成长类型、升级发点和原始消耗记录。"""
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('上限剑士')[0], b'\1')
        exp = source()[-1]
        xp = exp[level - 1] - 1 if level_up else exp[level - 2]
        path = self.root/'characters.json'

        def select():
            """读取选角同步中的有符号力量字段。"""
            test_town_presence.TownPresence.select(self, p, 0)
            return struct.unpack_from('<h', p.details, 13 + 8)[0]

        with closing(mysql_database.Session(path)) as db:
            with db:
                db.execute('UPDATE characters SET level=?,grow_type=?', (level, before))
                db.execute('UPDATE character_progress SET experience=?,sp_awarded_level=?', (xp, level))
                db.execute('INSERT INTO character_quests SELECT character_id,?,0 FROM characters', (quest,))
                db.execute('INSERT INTO character_permanent_items SELECT character_id,1039,4,50,? FROM characters',
                           (stones,))
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,41,1039,1 FROM characters')
            self.assertEqual(select(), 32766 if before else 32759)
            finish = struct.pack('<HHH', quest, 0, 1)
            if quest == 806:
                # 在职业、经验和技能已经写入事务后，故意让完成记录失败。
                tables = ['characters', 'character_progress', 'character_skills', 'character_quests',
                          'character_completed_quests', 'character_permanent_items', 'character_items']

                def snapshot():
                    """按内容比较，避免依赖存储引擎返回顺序。"""
                    return [sorted(db.execute('SELECT * FROM ' + table).fetchall()) for table in tables]

                saved = snapshot()
                mysql_database.ddl(path, "CREATE TRIGGER reject_quest BEFORE INSERT ON character_completed_quests "
                                         "FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test rollback'")
                p.send(36, finish)
                self.assertEqual(p.receive(), (1, 36, b'\0\x16'))
                self.assertEqual(snapshot(), saved)
                mysql_database.ddl(path, 'DROP TRIGGER reject_quest')
            p.send(36, finish)
            kind, op, body = p.receive()
            self.assertEqual((kind, op, body[:3]), (1, 36, b'\1' + finish[:2]))
            strength = None
            while True:
                kind, op, body = p.receive()
                self.assertEqual(kind, 0)
                if op == 2 and body[0] == 1:
                    strength = struct.unpack_from('<h', body, 13 + 8)[0]
                if op == 21:
                    break
            self.assertEqual(strength, 32767)
            p.send(36, finish)
            self.assertEqual(p.receive(), (1, 36, b'\0\x16'))
            p.send(32, struct.pack('<H', 41))
            self.assertEqual(p.receive(), (1, 32, b'\0\x13'))
            p.send(7)
            self.assertEqual(p.receive(), (1, 7, b'\1\0'))
            p.close()
            p = self.peer()
            p.roster()
            self.assertEqual(select(), 32767)
            self.assertEqual(db.execute('SELECT level,grow_type,sp_awarded_level FROM characters '
                                        'JOIN character_progress USING(character_id)').fetchone(),
                             (level + level_up, after, level + level_up))
            self.assertEqual(db.execute('SELECT effect,amount,used_count FROM character_permanent_items WHERE item_id=1039')
                             .fetchall(), [(4, 50, stones)])
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=1039')
                             .fetchall(), [(1,)])
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_completed_quests WHERE quest_id=?',
                                        (quest,)).fetchone(), (1,))
            self.assertFalse(db.execute('SELECT * FROM character_quests').fetchall())

    def test_sword_master(self):
        """34 级鬼剑士转剑魂时，力量由 32759 增至 32791。"""
        self.check_growth(806, 34, 632, 0, 1, False)

    def test_normal_level_up(self):
        """普通任务经验足够从 34 升到 35 级。"""
        self.check_growth(101, 34, 632, 0, 0, True)

    def test_awakening_level_up(self):
        """觉醒与升级同时提交，保留剑魂的成长分支。"""
        self.check_growth(977, 49, 621, 1, 17, True)
