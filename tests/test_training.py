"""风振的修炼道场，使用独立频道、临时存档、真实按键和宽屏离屏回放。"""
from contextlib import closing
import json
import os
from pathlib import Path
import mysql_database
import subprocess
import unittest
from unittest.mock import patch

import test_characters
import test_npc
from test_consumable_recovery import RecoveryPeer
from test_equipment import right_click
from test_skill_quickslot import bar, drag, right, sealed
from test_town_presence import enter_street, walk
from viewport import check_frame

ROOT = Path(__file__).resolve().parents[1]


def button(name):
    """按键名模拟点击，窗口焦点和命中检查仍由客户端执行。"""
    return [dict(type='click', control='training:' + name)]


def mark(name):
    """保存实际角色、怪物及窗口状态。"""
    return [dict(type='checkpoint', name=name)]


def press(name):
    """与桌面键盘相同的物理按下和抬起。"""
    return [dict(type='physical_key_state', key=name, down=d) for d in (True, False)]


def select(x, top, index):
    """按原组合框箭头、列表偏移及行高选择。坐标相对居中窗口。"""
    return test_npc.click(x, top + 8) + test_npc.click(x - 30, top + 27 + 16 * index)


class TrainingDesign(unittest.TestCase):
    """从实际 Script.pvf 和重包图集绘制场景。"""

    def test_training_design(self):
        """调用客户端自身的 854×480 绘制路径，可选保存设计图。"""
        if out := os.environ.get('DNF_TRAINING_PREVIEW'):
            Path(out).mkdir(parents=True, exist_ok=True)
        for package, case in [('dnf-client', 'dungeon::training::'), ('dnf-game', 'training_status_periods')]:
            subprocess.run(['cargo', 'test', '-p', package, '--lib', case], cwd=ROOT, check=True)


class TrainingSession(unittest.TestCase):
    """换装和快捷栏走正式频道，单人练习不结算战斗消耗和奖励。"""
    tearDown = test_npc.NpcSession.tearDown
    start, stop = test_npc.NpcSession.start, test_npc.NpcSession.stop
    peer, seed, prepare = test_npc.NpcSession.peer, test_npc.NpcSession.seed, test_npc.NpcSession.prepare

    def setUp(self):
        """调试构建下为临时账号注册和频道登录预留与药剂回放相同的等待时间。"""
        self.enterContext(patch.object(test_characters, 'Peer', RecoveryPeer))
        test_npc.NpcSession.setUp(self)

    def replay(self, commands):
        """沿用隔离账号，给调试构建留出跨城并载入两张副本的时间。"""
        if out := os.environ.get('DNF_TRAINING_PREVIEW'):
            folder = Path(out) / self._testMethodName
            folder.mkdir(parents=True, exist_ok=True)
            for command in commands:
                if command.get('type') == 'checkpoint':
                    command.setdefault('screenshot', str(folder / (command['name'] + '.png')))
        events = self.root / 'training.json'
        events.write_text(json.dumps(commands), encoding='utf-8')
        frame = self.root / 'town.png'
        result = subprocess.run([
            str(test_characters.CLIENT), '--characters', '--account', 'test',
            '--server', f'{self.address[0]}:{self.address[1]}',
            '--events', str(events), '--screenshot', str(frame),
        ], cwd=ROOT, capture_output=True, timeout=180,
            env=dict(os.environ, DNF_PASSWORD=test_characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(self.root)))
        self.assertEqual(result.returncode, 0, result.stderr.decode(errors='replace'))
        check_frame(frame)
        return json.loads(result.stdout)

    def prepare_dojo(self, capture_loading=False):
        """预置角色位置和副本权限，走到风振前通过二级菜单入场。"""
        self.prepare(10000).close()
        return self.enter_dojo(capture_loading)

    def enter_dojo(self, capture_loading=False):
        """为本用例已创建的角色开放修炼道场，沿正式城镇入口入场。"""
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,2,0,776,260,5 FROM characters')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters')
        click = test_npc.click
        events = test_npc.ENTER + enter_street() + walk('Down', 550) + walk('Left', 1300)
        events += walk('Down', 640) + [dict(type='tick', milliseconds=6000)] + walk('Down', 650)
        events += walk('Right', 2500) + click(250, 235) + mark('menu')
        events += [dict(type='click', control='npc:training')]
        if capture_loading:
            events += mark('loading')
        events += [dict(type='wait_server')] + mark('base')
        return events

    def test_revolver_contacts(self):
        """男漫游的左轮多重爆头和踏射。"""
        self.check_revolver_contacts(2, 31115)

    def test_spriggan_contacts(self):
        """女漫游的左轮多重爆头和钉刺射。"""
        self.check_revolver_contacts(5, 31116)

    def check_revolver_contacts(self, job, weapon):
        """队员碰撞收尾后，多目标射击和抓取追射都应对各自的练习怪逐发结算。"""
        from reference_pvf import Archive
        from reference_gunner_melee_exe import skill_data
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        root = 'skill/gunner' if job == 2 else 'skill/atgunner'
        _, _, multi = skill_data(archive, f'{root}/multiheadshot.skl')
        _, _, grab = skill_data(archive, f'{root}/punisher.skl')
        # 多重爆头按枪种取列，左轮是第一种。抓取追射取各自 SKL 的第零列。
        counts = {'KeyQ': multi[4], 'KeyW': grab[0]}
        self.db = self.root / 'characters.json'
        with closing(self.peer()) as peer:
            peer.roster()
            peer.create('左轮练习', job)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE characters SET grow_type=17')
            db.execute('DELETE FROM character_skills')
            for skill, slot in [(72, 216), (6, 217)]:
                db.execute('INSERT INTO character_skills SELECT character_id,?,20 FROM characters', (skill,))
                db.execute('INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters',
                           (skill, slot))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'SELECT character_id,3,9,?,0,35 FROM characters', (weapon,))
        events = self.enter_dojo()
        # 无限生命、命中率 100%，避免目标被首发击杀或随机 STUCK 干扰计数。
        events += select(360, 133, 4) + test_npc.click(515, 190)
        for key, count in counts.items():
            if key == 'KeyW':
                # 无攻速装时先等多重爆头完成收招，确保走近目标的输入生效。
                events += [dict(type='tick', milliseconds=800)]
                events += button('open') + press('Delete')
            events += button('summon') + button('close') + mark(key)
            if key == 'KeyW' and job == 2:
                # 默认召唤点在踏射起手范围外，向右走近后再抓取。
                events += walk('Right', 300) + [dict(type='tick', milliseconds=60)]
            # 每 100 毫秒取样。只发动一次技能，多重爆头从准备段结束前开始连续点按方向。
            for ms in range(0, 3500, 100):
                tap = key if ms == 0 else None
                if key == 'KeyQ' and 300 <= ms < 100 + 300 * count:
                    tap = 'ArrowRight'
                for frame in range(5):
                    if tap and frame in (0, 2):
                        events.append(dict(type='physical_key_state', key=tap, down=frame == 0))
                    events.append(dict(type='tick', milliseconds=20))
                events += mark(key + str(ms + 100))
        frames = self.replay(events)['checkpoints']
        for key, count in counts.items():
            with self.subTest(key=key):
                steps = [frames[key + str(ms)]['dungeon'] for ms in range(100, 3501, 100)]
                if key == 'KeyW':
                    self.assertTrue(any(s['battle']['monsters'][0]['state'] == 'Held' for s in steps))
                damage = [frames[key]['dungeon']['training']['damage']]
                damage.extend(step['training']['damage'] for step in steps)
                self.assertEqual(sum(b > a for a, b in zip(damage, damage[1:])), count, damage)

    def test_training_reentry(self):
        """首次校验资源时仍能画出城镇。回城后再次使用同一个菜单，复用已挂载的场景。"""
        events = self.prepare_dojo(capture_loading=True)
        events += button('return') + [dict(type='wait_server'), dict(type='tick', milliseconds=100)]
        events += test_npc.click(250, 235) + mark('again')
        events += [dict(type='click', control='npc:training')] + mark('warm')
        frames = self.replay(events)['checkpoints']
        self.assertEqual(frames['loading']['flow']['page'], 'town')
        self.assertIsNone(frames['loading']['dungeon'])
        self.assertIn('npc:training', frames['again']['control_names'])
        for name in ['base', 'warm']:
            self.assertEqual(frames[name]['dungeon']['map_index'], 16000)
            self.assertIn('training:close', frames[name]['control_names'])

    def test_training_windows(self):
        """从展开的设置窗打开背包和技能栏，实际更换武器、封印、解封、拖动并切图回城。"""
        events = self.prepare_dojo()
        # 长列表每次重建窗口仍须保留滚动位置。选第 39 项领主和末项绿名怪。
        for lines, row, name in [(-30, 8, 'boss'), (-1000, 15, 'named')]:
            events += test_npc.click(363, 89)
            events += [test_npc.pointer(338, 130), dict(type='wheel', lines=lines)]
            events += test_npc.click(338, 108 + 16 * row) + button('summon') + mark(name)
            events += button('clear')
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_items SET durability=12 WHERE space=0 AND slot=9')
        events += select(605, 105, 4) + select(605, 130, 4) + select(605, 155, 5)
        events += press('KeyI') + mark('bag') + right_click(348, 220) + mark('worn')
        events += right_click(348, 220) + mark('cooling') + press('Escape') + mark('closed')
        events += press('KeyK') + mark('skills')
        for x, name in [(410, 'lock'), (490, 'unlock')]:
            events += test_npc.click(x, 379) + test_npc.click(420, 451) + mark(name)
        events += press('Escape') + press('KeyK') + right(420, 451) + mark('right')
        events += drag((420, 451), (390, 415)) + mark('moved')
        events += select(182, 156, 1) + button('apply') + mark('switch')
        events += press('Escape') + mark('collapsed') + press('Escape') + mark('system')
        events += [dict(type='click', control='system:town'), dict(type='wait_server')]
        result = self.replay(events)
        frames = result['checkpoints']
        self.assertIn('dungeon-title', frames['base']['control_names'])
        self.assertNotIn('dungeon-map-toggle', frames['base']['control_names'])
        for name, index, kind in [('boss', 3000, 3), ('named', 56803, 0)]:
            targets = frames[name]['dungeon']['battle']['monsters']
            self.assertEqual([(m['index'], m['kind']) for m in targets], [(index, kind)])
        self.assertIn('inventory:kind:0', frames['bag']['control_names'])
        self.assertNotIn('inventory:kind:0', frames['closed']['control_names'])
        self.assertIn('training:close', frames['closed']['control_names'])
        self.assertIn('skills:seal', frames['skills']['control_names'])
        self.assertEqual(sealed(frames['lock']), {46})
        self.assertEqual(sealed(frames['unlock']), set())
        self.assertEqual(sealed(frames['right']), {46})
        cooldown = frames['worn']['dungeon']['equipment_cool_times']['9']
        self.assertGreater(cooldown[0], 0)
        self.assertEqual(frames['switch']['dungeon']['equipment_cool_times']['9'], cooldown)
        self.assertEqual(frames['switch']['dungeon']['map_index'], 3)
        self.assertIn('training:open', frames['collapsed']['control_names'])
        self.assertIn('system:town', frames['system']['control_names'])
        self.assertIsNone(result['dungeon'])
        for row in [frames['moved'], frames['switch'], result]:
            self.assertEqual(sealed(row), {46})
            self.assertEqual(bar(row)[216], 46)
        normal = result['active_character']['status']['attributes']
        for name in ['worn', 'cooling', 'switch']:
            row = frames[name]
            weapon = next(v for v in row['dungeon']['worn']['appearance'] if v['slot'] == 9)
            self.assertEqual(weapon['item'], 27004)
            self.assertNotEqual(row['dungeon']['worn']['attack'], frames['base']['dungeon']['worn']['attack'])
            self.assertEqual(row['game_ui']['data']['inventory']['spaces']['0']['9']['id'], 27000)
            attrs = row['active_character']['status']['attributes']
            self.assertEqual(attrs['values']['[physical attack]']['base'] - normal['values']['[physical attack]']['base'], 1000)
            self.assertEqual(attrs['elemental_damage'][0]['base'] - normal['elemental_damage'][0]['base'], 100)
            self.assertAlmostEqual(attrs['values']['[cast speed]']['multiplier']
                                   - normal['values']['[cast speed]']['multiplier'], 1.0)
        with closing(mysql_database.Session(self.db)) as db:
            rows = db.execute('SELECT space,item_id,durability FROM character_items WHERE slot=9 ORDER BY space')
            self.assertEqual(rows.fetchall(), [(0, 27000, 1), (3, 27004, 12)])

    def prepare_swordmaster(self):
        """给测试角色装入需要无色小晶块的技能。"""
        events = self.prepare_dojo()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE characters SET grow_type=17')
            db.execute('INSERT INTO character_skills SELECT character_id,86,1 FROM characters')
            db.execute('INSERT INTO character_skill_slots SELECT character_id,86,216 FROM characters')
        return events

    def test_training_no_cubes(self):
        """没有晶块仍可发动觉醒，一枚飞盘实际生成投掷物后仍在原格。"""
        events = self.prepare_swordmaster()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'SELECT character_id,0,4,6001,1,0 FROM characters')
        before = test_npc.NpcSession.state(self)
        tick = dict(type='tick', milliseconds=35)
        events += button('close') + press('Digit2')
        for n in range(4):
            events += [tick] * 4 + mark(f'throw{n}')
        events += [tick] * 24 + [dict(type='physical_key_state', key='KeyQ', down=True), tick,
                                 dict(type='physical_key_state', key='KeyQ', down=False)]
        events += [tick] * 4 + mark('cast') + button('open') + button('return')
        result = self.replay(events)
        frames = result['checkpoints']
        self.assertTrue(any(50400 in frames[f'throw{n}']['dungeon']['passive_objects'] for n in range(4)))
        self.assertIn('skill-cutscene', frames['cast']['control_names'])
        for row in [frames['cast'], result]:
            bag = row['game_ui']['data']['inventory']['spaces']['0']
            self.assertEqual(bag['4']['additional'], 1)
            self.assertFalse(any(item['id'] == 3037 for item in bag.values()))
        self.assertEqual(test_npc.NpcSession.state(self), before)

    def test_training_costs(self):
        """用最后一瓶药恢复生命，连续发动极鬼剑术暴风式，核对本机库存与频道存档。"""
        events = self.prepare_swordmaster()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                           'SELECT character_id,0,?,?,?,0 FROM characters', [(4, 1000, 1), (74, 3037, 5)])
        before = test_npc.NpcSession.state(self)
        tick = dict(type='tick', milliseconds=16)
        events += select(489, 79, 4) + [tick] + select(489, 79, 0) + [tick] + mark('low')
        events += press('Digit2') + [dict(type='tick', milliseconds=250), tick] + mark('healed')
        events += test_npc.click(400, 208) + button('close')
        for n in range(2):
            events += [dict(type='physical_key_state', key='KeyQ', down=True), tick,
                       dict(type='physical_key_state', key='KeyQ', down=False)]
            events += [tick] * 10 + mark(f'cast{n}')
            if n == 0:
                events += [dict(type='tick', milliseconds=120)] * 95
        events += button('open') + select(182, 156, 1) + button('apply') + mark('switch')
        events += button('return') + [dict(type='wait_server')]
        result = self.replay(events)
        frames = result['checkpoints']
        self.assertIn('HP_RECOVERED', [v['Play']['tag'] for v in frames['healed']['audio']['commands'] if 'Play' in v])
        self.assertGreater(frames['healed']['dungeon']['hp'], frames['low']['dungeon']['hp'])
        for n in range(2):
            self.assertIn('skill-cutscene', frames[f'cast{n}']['control_names'])
            previous = frames['healed' if n == 0 else 'cast0']
            self.assertLess(frames[f'cast{n}']['dungeon']['mp'], previous['dungeon']['mp'])
        for row in [*frames.values(), result]:
            data = row['game_ui']['data']
            self.assertEqual(data['fatigue'], frames['menu']['game_ui']['data']['fatigue'])
            bag = data['inventory']['spaces']['0']
            self.assertEqual(bag['4']['additional'], 1)
            self.assertEqual(bag['74']['additional'], 5)
        self.assertEqual(test_npc.NpcSession.state(self), before)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT used_fatigue,cumulative_fatigue FROM characters').fetchone(), (0, 0))

    def test_training_session(self):
        """从赛丽亚房间出门，走到风振，通过正式菜单进入，跨场景再回城。"""
        events = self.prepare_dojo()
        before = test_npc.NpcSession.state(self)
        click = test_npc.click
        events += select(605, 105, 4) + select(605, 130, 4) + select(605, 155, 5)
        events += select(274, 133, 1) + select(360, 133, 4) + select(360, 157, 2)
        events += click(400, 190) + click(515, 190) + button('summon') + button('close')
        events += [dict(type='physical_key_state', key='KeyX', down=True)]
        events += [dict(type='tick', milliseconds=35)] * 8
        events += [dict(type='physical_key_state', key='KeyX', down=False), dict(type='tick', milliseconds=200)]
        events += mark('hit') + button('open') + button('conditions') + click(357, 335) + button('conditions')
        events += press('Insert') + [dict(type='tick', milliseconds=9500)] + mark('two')
        events += press('Delete') + mark('empty')
        events += select(182, 156, 1) + mark('preview') + button('apply') + mark('switched')
        events += select(274, 133, 0) + click(152, 242) + press('Insert') + button('close') + mark('combat')
        events += [dict(type='tick', milliseconds=30050)] + mark('timeout')
        events += button('open') + button('return')
        result = self.replay(events)
        frames = result['checkpoints']
        self.assertIn('npc:training', frames['menu']['control_names'])
        for step in ['two', 'switched', 'combat']:
            self.assertEqual(frames[step]['dungeon']['training']['bonuses'], [1000, 100, 100], step)
        self.assertEqual(frames['preview']['dungeon']['map_index'], 16000)
        self.assertEqual(frames['switched']['dungeon']['map_index'], 3)
        hit = frames['hit']['dungeon']
        self.assertGreater(hit['training']['damage'], 0)
        self.assertGreater(hit['training']['critical'], 0)
        self.assertIsNotNone(hit['battle']['gauge'])
        target = hit['battle']['monsters'][0]
        self.assertEqual(target['hp'], target['max_hp'])
        monsters = frames['two']['dungeon']['battle']['monsters']
        self.assertEqual([(m['kind'], m['statuses']) for m in monsters], [(1, ['Freeze']), (3, [])])
        self.assertEqual(frames['empty']['dungeon']['battle']['monsters'], [])
        self.assertIn('training:open', frames['combat']['control_names'])
        self.assertNotIn('training:rank', frames['combat']['control_names'])
        self.assertEqual(frames['combat']['dungeon']['battle']['monsters'][0]['kind'], 0)
        self.assertEqual(frames['timeout']['dungeon']['battle']['monsters'], [])
        self.assertIn('training:stat-value-1', frames['timeout']['control_names'])
        base = frames['base']['active_character']['status']['attributes']
        for row, enabled in [(frames['two'], True), (frames['switched'], True), (result, False)]:
            attrs = row['active_character']['status']['attributes']
            for name in ['physical attack', 'magical attack', 'physical defense', 'magical defense']:
                tag = f'[{name}]'
                self.assertEqual(attrs['values'][tag]['base'] - base['values'][tag]['base'], 1000 * enabled)
            for a, b in zip(attrs['elemental_damage'], base['elemental_damage'], strict=True):
                self.assertEqual(a['base'] - b['base'], 100 * enabled)
            for tag in ['[attack speed]', '[cast speed]', '[move speed]']:
                self.assertAlmostEqual(attrs['values'][tag]['multiplier'] - base['values'][tag]['multiplier'],
                                       float(enabled), places=5)
        self.assertIsNone(result['dungeon'])
        self.assertEqual(result['town']['entry']['area'], 0)
        self.assertEqual(test_npc.NpcSession.state(self), before)


if __name__ == '__main__':
    unittest.main()
