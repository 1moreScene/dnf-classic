"""通过真实频道检查防具说明、转职刷新和穿脱后的基础属性。"""
import os
import unittest

import test_career_dungeons as career
from test_characters import ROOT
from test_equipment import right_click
from test_item_hover import OPEN, checkpoint, pointer, texts
from test_npc import ENTER, click


def stats(point):
    """读取参与战斗的角色属性，独立于说明文字和穿戴记录。"""
    values = point['active_character']['status']['attributes']['values']
    return tuple(values[key]['base'] for key in ('[physical attack]', '[physical defense]', '[hit recovery]'))


def delta(after, before):
    """隔离角色自身成长，仅比较同级同职业的穿脱差值。"""
    return tuple(a - b for a, b in zip(stats(after), stats(before)))


def panel_stats(point):
    """读取 M 窗口实际提交的力量与体力数字。"""
    states = dict(zip(point['control_names'], point['ui']['states']))
    return tuple(int(states[f'personal:attribute-value:{i}']['text']) for i in (2, 4))


class ArmorHover(unittest.TestCase):
    """用临时角色重放剑魂转职末项和地灵绝魂腰带的实际穿脱。"""
    fixture = career.CareerDungeons
    setUp, start, stop = fixture.setUp, fixture.start, fixture.stop
    peer, ui, create, tearDown = fixture.peer, fixture.ui, fixture.create, fixture.tearDown

    def test_mixed_armor(self):
        """轻甲两件合计后取整，强化按整三级计算，未掌握重甲只列惩罚。"""
        self.create(active=())
        with self.db as db:
            db.execute('UPDATE characters SET level=50,grow_type=1')
            db.execute('UPDATE character_progress SET experience=?,sp_awarded_level=50', (career.source()[-1][48],))
            db.execute('DELETE FROM character_skills WHERE skill_id=173')
            db.execute('INSERT INTO character_skills VALUES(1,94,1)')
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,attribute,durability) '
                           'VALUES(1,3,?,?,?,?)', [(12, 14907, 2, 30), (13, 13200, 0, 34), (15, 16902, 3, 25)])
        events = OPEN + [pointer(350, 96), checkpoint('shoulder'), pointer(384, 130), checkpoint('belt'),
                         pointer(416, 96), checkpoint('heavy')]
        cp = self.ui(events, 'mixed')[0]['checkpoints']
        for part, expected in [('shoulder', ['  力量 +27', '  体力 +7.5', '  硬直 +20']),
                               ('belt', ['  力量 +13.68', '  体力 +3.8', '  硬直 +10'])]:
            lines = texts(cp[part]['ui']['item_info'])
            start = lines.index('[剑魂轻甲专精]') + 1
            self.assertEqual(lines[start:start+3], expected)
        heavy = cp['heavy']['ui']['item_info']['entries']
        rows = [e['text'] for e in heavy if e['color'] == 0xffac8faf]
        self.assertEqual(rows, ['[无精通类技能]', '  MP恢复速度 -10%', '  施放速度 -10%', '  攻击速度 -10%'])
        with self.db as db:
            db.execute('DELETE FROM character_skills WHERE skill_id=94')
        plain = self.ui(OPEN + [checkpoint('plain')], 'control')[0]['checkpoints']['plain']
        self.assertEqual(delta(cp['belt'], plain), (40, 11, 30))

    def test_swordman(self):
        """两件相同实例只给穿戴格显示加成，交付后即生效，重登不叠加。"""
        self.create(active=((806, 0),), done=(101, 102, 201, 202, 203, 804, 805, 864))
        with self.db as db:
            db.execute('UPDATE characters SET level=50')
            db.execute('UPDATE character_progress SET experience=?,sp_awarded_level=50', (career.source()[-1][48],))
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                           'VALUES(1,?,?,16902,0,25)', [(3, 15), (0, 9)])
        inventory = dict(type='key', key='I')
        events = ENTER + career.enter_street() + career.walk('Down', 550) + career.walk('Right', 2700)
        events += [dict(type='tick', milliseconds=300), inventory, pointer(384, 130), checkpoint('before'), inventory]
        events += click(440, 286) + [
            dict(type='click', control='npc:quest'), dict(type='click', control='quest:row:806'),
            dict(type='key', key='Escape'), dict(type='click', control='quest:finish'),
            dict(type='wait_server'), dict(type='tick', milliseconds=1300),
            dict(type='key', key='Enter'), dict(type='click', control='class-change:accept'),
            dict(type='key', key='Escape'), inventory, pointer(384, 130),
            dict(type='checkpoint', name='worn', screenshot=str(self.root/'worn.png')),
            pointer(348, 220), checkpoint('bag'), dict(type='key', key='M'), pointer(84, 173),
            dict(type='checkpoint', name='panel', screenshot=str(self.root/'panel.png'))]
        points = self.ui(events, 'quest')[0]['checkpoints']
        if os.getenv('DNF_MASTERY_REPORT'):
            folder = ROOT/'artifacts/armor-mastery'
            folder.mkdir(exist_ok=True, parents=True)
            for name in ('worn.png', 'panel.png'):
                (folder/name).write_bytes((self.root/name).read_bytes())
        self.assertEqual(self.db.execute('SELECT skill_id,level FROM character_skills WHERE skill_id IN (94,172) '
                                        'ORDER BY skill_id').fetchall(), [(94, 1), (172, 1)])
        for name in ('before', 'bag', 'worn', 'panel'):
            page = points[name]['ui']['item_info']
            self.assertIsNotNone(page, name)
            self.assertEqual(page['id'], 16902)
            lines = texts(page)
            self.assertIn('力量 +10', lines)
            if name in ('before', 'bag'):
                self.assertFalse(any('专精' in line or '精通' in line for line in lines))
            else:
                row = lines.index('[剑魂轻甲专精]')
                self.assertEqual(lines[row+1:row+4], ['  力量 +13.5', '  体力 +3.75', '  硬直 +10'])
                self.assertIsNotNone(page['set'])
        self.assertEqual(panel_stats(points['panel']), stats(points['panel'])[:2])
        again = self.ui(OPEN + [pointer(384, 130), checkpoint('again')] + right_click(384, 130)
                        + [checkpoint('off')] + right_click(348, 220)
                        + [pointer(384, 130), checkpoint('on')], 'repeat')[0]['checkpoints']
        for name in ('again', 'on'):
            self.assertEqual(stats(again[name]), stats(points['worn']))
            self.assertEqual(delta(again[name], again['off']), (23, 3, 10))
            self.assertEqual(texts(again[name]['ui']['item_info']), texts(points['worn']['ui']['item_info']))
        with self.db as db:
            db.execute('DELETE FROM character_skills WHERE skill_id IN (94,172)')
        no_skill = self.ui(OPEN + [dict(type='key', key='M'), pointer(384, 130),
                                  checkpoint('plain')], 'plain')[0]['checkpoints']['plain']
        self.assertEqual(delta(points['worn'], no_skill), (13, 3, 10))
        self.assertEqual(panel_stats(no_skill), stats(no_skill)[:2])
        self.assertFalse(any('专精' in line or '精通' in line for line in texts(no_skill['ui']['item_info'])))


if __name__ == '__main__':
    unittest.main()
