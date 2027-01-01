"""隔离频道两塔回放，检查光炎剑、死神和受控角色的连续两次换层。"""
from contextlib import closing
import json
import os
from pathlib import Path
import subprocess
import unittest

import mysql_database
import test_active_status_party as status
import test_apc_tower as tower
import test_characters as characters
from test_chat_input import key, text
from test_skill_quickslot import key as physical
import test_tower_result as result
from viewport import check_frame


class TowerTransitionReplay(unittest.TestCase):
    """只在回环测试进程中请求冰冻。攻击、状态接收和换层走游戏原有逻辑。"""
    base = tower.TowerSelection
    setUp, start, stop, tearDown, peer = base.setUp, base.start, base.stop, base.tearDown, base.peer
    daily_items_claimed = False

    @classmethod
    def setUpClass(cls):
        """可复用当前 Cargo 构建输出，默认编译带状态测试入口的客户端。"""
        cls.program = os.environ.get('DNF_TEST_CLIENT_LIB') or status.build_test_program()

    def run_actor(self, events):
        """两次按实际清场回执推进，与整塔结算回放共用频道同步条件。"""
        path = self.root / 'transition.json'
        path.write_text(json.dumps(events), encoding='utf8')
        args = ['--characters', '--account', 'test', '--server', '%s:%d' % self.address,
                '--events', str(path), '--inspect']
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(self.root),
                   DNF_STATUS_TEST_ARGS=json.dumps(args))
        cmd = [self.program, '--nocapture', '--exact', 'characters::status_test::replay']
        with subprocess.Popen(cmd, cwd=characters.ROOT, env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True, encoding='utf8') as client:
            try:
                for floor in [1, 2]:
                    result.TowerResultFrames.wait_clear(self, client, floor)
                output, _ = client.communicate(timeout=180)
                self.assertEqual(client.returncode, 0)
            finally:
                if client.poll() is None:
                    client.kill()
        return json.JSONDecoder().raw_decode(output[output.index('{'):])[0]['checkpoints']

    def replay(self, dungeon):
        """在清场倒计时结束时分别普攻和冻结。换层后验证动作、对象列表及重新出手。"""
        with closing(self.peer()) as p:
            p.roster()
            self.assertEqual(p.create('试炼')[0], b'\1')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters')
            # 穿戴光炎剑、已损坏的上衣和低耐久护肩，在同一张图上确认本人的部位提示。
            db.executemany('REPLACE INTO character_items(character_id,space,slot,item_id,additional,durability) '
                           'SELECT character_id,3,?,?,0,? FROM characters',
                           [(9, 28284, 27), (11, 10000, 0), (12, 14000, 1)])
        out = Path(os.environ.get('DNF_TOWER_FRAMES', self.root)).resolve()
        out.mkdir(exist_ok=True, parents=True)

        def capture(name):
            """每个阶段独立保存宽屏实帧与当帧的角色快照。"""
            return dict(type='checkpoint', name=name, screenshot=str(out / f'{dungeon}-{name}.png'))

        tick = result.tick
        events = result.enter(dungeon)
        for n, stage in [(1, 'attack'), (2, 'freeze')]:
            events += [tick(10200), tick(32), dict(type='wait_status', tower_floor=n, tower_stage=1),
                       key(), text('//killall'), key(), dict(type='stream_inputs'),
                       tick(16), tick(16), dict(type='wait_status', tower_floor=n, tower_stage=2),
                       # 清场回包最多提前两帧。最后 200 毫秒才出手，保证换层时尚在普攻动作内。
                       tick(4800), dict(type='key', key='Space'), tick(32)]
            if n == 1:
                events += [physical('KeyX', True), tick(30), physical('KeyX', False)]
            else:
                events += [dict(type='fixture_status', id=1, level=60), tick(30), tick(16)]
            events += [capture(stage), tick(160), dict(type='wait_status', room_ready=False),
                       tick(1000), dict(type='wait_server'), dict(type='wait_status', tower_floor=n+1),
                       # 在第一帧查一次，避免新生成的短时物件在淡入结束前已经消失。
                       tick(16), dict(type='checkpoint', name=stage + '-first'),
                       tick(1000), capture(stage + '-next')]
        events += [tick(10200), tick(32), dict(type='wait_status', tower_floor=3, tower_stage=1),
                   physical('KeyX', True), tick(30), physical('KeyX', False), capture('again')]
        frames = self.run_actor(events)
        for name in ('attack', 'attack-next', 'freeze', 'freeze-next', 'again'):
            check_frame(out / f'{dungeon}-{name}.png')
            controls = frames[name]['control_names']
            self.assertIn('map-npc-0', controls)
            self.assertEqual(len(frames[name]['dungeon']['field_npcs']), 1)
            self.assertIn('hud:durability:11', controls)
            self.assertIn('hud:durability:12', controls)
            self.assertNotIn('hud:durability:9', controls)
        for name in ('attack', 'again'):
            attack = frames[name]['dungeon']
            self.assertEqual(attack['state'], 'NormalAttack')
            self.assertEqual(attack['passive_objects'].count(8085), 1)
        frozen = frames['freeze']['dungeon']
        self.assertEqual(frozen['state'], 'Down')
        self.assertIn('[freeze]', frozen['statuses'])
        for name in ('attack-first', 'attack-next', 'freeze-first', 'freeze-next'):
            next_room = frames[name]['dungeon']
            self.assertEqual(next_room['state'], 'Standing')
            self.assertNotIn(8085, next_room['passive_objects'])
            self.assertFalse(next_room['statuses'])

    def test_death(self):
        """死亡之塔走实际三层。"""
        self.replay(11000)

    def test_illusion(self):
        """迷妄之塔走实际三层。"""
        self.replay(11001)


if __name__ == '__main__':
    unittest.main()
