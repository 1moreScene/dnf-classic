"""临时 TLS 频道核对决斗经验、等级、战绩和持久化。"""
from contextlib import closing
import os
import time
import sqlite3
import struct
import unittest
from test_options import ENTER, point, pointer, save, tap
import test_pvp
from test_pvp import request, until


class PvpExperience(unittest.TestCase):
    """按实际座位测试 48 的个人记录和 47 的逐人结算。"""
    setUp, start, stop, tearDown = test_pvp.Pvp.setUp, test_pvp.Pvp.start, test_pvp.Pvp.stop, test_pvp.Pvp.tearDown
    peer, select, players, ui = test_pvp.Pvp.peer, test_pvp.Pvp.select, test_pvp.Pvp.players, test_pvp.Pvp.ui

    def open_room(self, progress, mode=0):
        """在选角前写入对局初值，开房后按真实命令设置阵营。"""
        self.users = self.players(len(progress), progress=progress)
        a = self.users[0]
        self.assertEqual(request(a, 53, bytes([1,0,0,0,0])), bytes([1]))
        for p in self.users[1:]:
            self.assertEqual(request(p, 101, bytes(1)), bytes([1]))
        self.assertEqual(request(a, 57, bytes([mode])), bytes([1]))
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.before = db.execute('SELECT experience,skill_points,win_points FROM character_progress ORDER BY character_id').fetchall()

    def battle(self, losers, expected):
        """房主击倒所有败方，核对全部成员的等级、经验区间、增减和普通进度。"""
        a = self.users[0]
        for p in self.users[1:]:
            self.assertEqual(request(p, 56, bytes([1])), bytes([1]))
        self.assertEqual(request(a, 209), bytes([1]))
        for index in losers:
            self.assertEqual(request(self.users[index], 58, struct.pack('<H', a.actor)), bytes([1]))
        for i, (p, row) in enumerate(zip(self.users, expected, strict=True)):
            wins, losses, grade, xp, lower, upper, delta = row
            record = struct.unpack('<IIIIIBB', until(p, 0, 48))
            self.assertEqual(record, (wins, losses, xp, lower, upper, grade, 0))
            result = until(p, 0, 47)
            self.assertEqual(struct.unpack_from('<BIBiB', result),
                             (0, self.before[i][2], grade, delta, len(expected)))
            for n, other in enumerate(self.users):
                self.assertEqual(struct.unpack_from('<HIBIII', result, 11+27*n),
                                 (other.actor, 0, *expected[n][2:6]))
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT wins,losses,pvp_grade,pvp_exp FROM characters JOIN pvp_record USING(character_id) ORDER BY slot_index').fetchall(),
                             [r[:4] for r in expected])
            self.assertEqual(db.execute('SELECT experience,skill_points,win_points FROM character_progress ORDER BY character_id').fetchall(), self.before)

    def test_hud(self):
        """按截图位置实点按钮，验证零场、升级后、至尊及末级的经验条、提示与切回。"""
        owner = self.peer()
        owner.roster()
        self.assertEqual(owner.create('切换等级')[0], bytes([1]))
        owner.close()
        for grade, xp, current, maximum, hint in [
            (0,0,0,2000,'决斗经验值 : 0/2000 (0.00%)'),
            (1,3500,1500,6000,'决斗经验值 : 1500/6000 (25.00%)'),
            (29,6444444,444,3555999,'决斗经验值 : 444/MAX\n至尊10往后的决斗经验值\n每天减少7000点'),
            (30,9999999,0,0,'决斗经验值 : 0/MAX\n达人往后的决斗经验值\n每天减少7000点'),
        ]:
            with self.subTest(grade=grade):
                with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
                    db.execute('UPDATE characters SET pvp_grade=?, pvp_exp=?', (grade,xp))
                events = ENTER + [save('start'), *point(59,470), save('outside'),
                                  pointer(62,471), dict(type='mouse',down=True), save('pressed'),
                                  dict(type='mouse',down=False), pointer(320,475), test_pvp.shot('duel-'+str(grade)),
                                  *point(62,471), pointer(320,475), save('back')]
                shots = self.ui(events, 'toggle-'+str(grade))[0]['checkpoints']
                for key in ('start','outside','pressed','back'):
                    self.assertIn('hud:level', shots[key]['control_names'])
                    self.assertFalse(shots[key]['game_ui']['hud']['duel_level'])
                duel = shots['duel-'+str(grade)]
                self.assertTrue(duel['game_ui']['hud']['duel_level'])
                self.assertNotIn('hud:level', duel['control_names'])
                self.assertEqual(duel['game_ui']['hud']['experience'], dict(current=current, maximum=maximum))
                controls = dict(zip(duel['control_names'], duel['ui']['parameters']))
                self.assertEqual(controls['hud:level-toggle']['parameters']['frames'][:3], [33,34,35])
                for key, frame in [('hud:rank',grade), ('hud:rank-glow',grade), ('hud:experience',28)]:
                    self.assertEqual(controls[key]['parameters']['sprite']['frame'], frame)
                self.assertEqual('hud:experience-max' in controls, grade >= 29)
                self.assertEqual(duel['ui']['help']['text'].strip(), hint)
                x,y,w,h = duel['ui']['help']['rect']
                self.assertEqual((x+w//2, y+h), (185,417))
                self.assertEqual(shots['back']['ui']['help']['text'], '经验值 : 0/1000(0.00%)')

    def test_promotion_and_restart(self):
        """连续两场刚好升级，第三场保留级内进度。立即查看他人并重启进普通频道按 M。"""
        self.open_room([(0,0),(0,0)])
        a, b = self.users
        for n in (1,2,3):
            self.battle([1], [(n,0,int(n>=2),1000*n,0 if n==1 else 2000,2000 if n==1 else 8000,1000),
                              (0,n,0,0,0,2000,0)])
            if n==2:
                identity = until(b, 0, 2)
                self.assertEqual(struct.unpack_from('<BHH', identity), (0,1,a.actor))
                self.assertEqual(identity[12 + struct.unpack_from('<I',identity,5)[0]], 1)
                b.send(8, struct.pack('<HB', a.actor, 3))
                info = until(b, 0, 2)
                self.assertEqual(info[0], 3)
                self.assertEqual(struct.unpack_from('<III', info, len(info)-33), (2,0,1))
            self.assertEqual(request(b, 60), bytes([1]))
            self.assertEqual(request(a, 60), bytes([1]))
        self.stop()
        self.start()
        actions = ENTER + [tap('M'), *point(62,470), pointer(300,475), test_pvp.shot('record')]
        snapshot = self.ui(actions)[0]['checkpoints']['record']
        self.assertEqual(snapshot['game_ui']['hud']['experience'], dict(current=1000,maximum=6000))
        self.assertEqual(snapshot['ui']['help']['text'], '决斗经验值 : 1000/6000 (16.67%)')
        self.assertEqual(snapshot['game_ui']['data']['pvp_record'],
                         dict(wins=3, losses=0, grade=1, experience=3000, lower=2000, upper=8000, rank=0))
        self.assertEqual(snapshot['flow']['characters'][0]['pvp_grade'], 1)
        states = dict(zip(snapshot['control_names'], snapshot['ui']['states']))
        self.assertEqual(states['personal:duel-counts']['text'], '3胜 0败')

    def test_individual(self):
        """三人个人战，胜者合计两份经验。初段触发保护，七段正常降段。"""
        self.open_room([(0,0),(10,275500),(16,655500)])
        self.battle([1,2], [(1,0,1,4000,2000,8000,4000),
                           (0,1,10,275001,275000,315000,-499),
                           (0,1,15,653700,566000,655000,-1800)])

    def test_team(self):
        """参考服 16、10、9、17 四席的期望值，初段和八段扣分均经过两次截断。"""
        self.open_room([(16,655000),(10,280000),(9,240000),(17,753000)], 1)
        self.battle([1,3], [(1,0,16,656364,655000,753000,1364),
                            (0,1,10,278773,275000,315000,-1227),
                            (1,0,9,241364,240000,275000,1364),
                            (0,1,16,751773,655000,753000,-1227)])

    def test_team_without_dan(self):
        """对方全是级位时，二段胜者和同队级位胜者的结算不同。"""
        self.open_room([(11,315000),(9,240000),(9,240000),(9,240000)], 1)
        self.battle([1,3], [(1,0,11,315000,315000,365000,0),
                            (0,1,9,240000,240000,275000,0),
                            (1,0,9,240500,240000,275000,500),
                            (0,1,9,240000,240000,275000,0)])

    def test_last_threshold(self):
        """PVF 最后一个经验值也能达到，末级的上下限相等。"""
        self.open_room([(29,9998999),(29,6444000)])
        self.battle([1], [(1,0,30,9999999,9999999,9999999,1000),
                          (0,1,28,6443100,5370000,6444000,-900)])

    @unittest.skipUnless(os.environ.get('DNF_PVP_REAL_TIME'), '等待真实擂台时限')
    def test_draw(self):
        """擂台到时双方持平，不改变记录和段位，不允许重复结算。"""
        self.open_room([(16,655500),(16,655500)], 2)
        a,b = self.users
        self.assertEqual(request(b,56,bytes([1])), bytes([1]))
        self.assertEqual(request(a,209), bytes([1]))
        until(b,0,124)
        for _ in range(12):
            time.sleep(10)
            for p in self.users:
                self.assertEqual(request(p,120), bytes([1]))
        self.assertEqual(request(a,59,bytes(32)), bytes([1]))
        for p in self.users:
            self.assertEqual(struct.unpack('<IIIIIBB',until(p,0,48)), (0,0,655500,655000,753000,16,0))
            result = until(p,0,47)
            self.assertEqual((result[0],result[-1],struct.unpack_from('<i',result,6)[0]),(255,1,0))
        self.assertEqual(request(a,59,bytes(32))[0],0)
        for p in self.users:
            self.assertEqual(request(p,60),bytes([1]))
        self.assertEqual(until(a,0,42)[2:4],bytes([1,0]))

    def test_old_database(self):
        """旧库保留原级位与胜负，第一次升级补下限，以后重启不覆盖累计值。"""
        user = self.peer()
        user.roster()
        self.assertEqual(user.create('旧决斗者')[0], bytes([1]))
        self.stop()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute('ALTER TABLE characters DROP COLUMN pvp_exp')
            db.execute('UPDATE characters SET pvp_grade=10')
            db.execute('INSERT INTO pvp_record SELECT character_id,25,12 FROM characters')
        self.start()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            self.assertEqual(db.execute('SELECT pvp_grade,pvp_exp,wins,losses FROM characters JOIN pvp_record USING(character_id)').fetchone(),
                             (10,275000,25,12))
            db.execute('UPDATE characters SET pvp_exp=275456')
        self.stop()
        self.start()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT pvp_exp FROM characters').fetchone(), (275456,))


if __name__ == '__main__':
    unittest.main()
