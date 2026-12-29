"""临时频道中走到阿法利亚选图，分别核对缺票、发放及入场结算。"""
from contextlib import closing
import mysql_database
import unittest

import test_characters as characters
from test_skill_quickslot import ENTER
from test_town_presence import enter_street, walk


def click(control):
    """通过正式控件输入点击。"""
    return dict(type='click', control=control)


class AncientEntry(unittest.TestCase):
    """不读写开发服角色，用同一条街道和同一版本 DGN 比较两种库存。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def noirpera(self, claim):
        """只预置等级与任务条件，物品由城镇领取，再通过真实命令 16 选图。"""
        peer = self.peer()
        peer.roster()
        peer.create('入场测试')
        peer.close()
        path = self.root / 'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,4,0,474,234,5 FROM characters')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,26,1 FROM characters')
            db.execute('INSERT INTO character_completed_quests SELECT character_id,4444 FROM characters')
        events = ENTER + enter_street()
        wait = dict(type='wait_server')
        if claim:
            events += [click('claim:open'), click('claim:tab:2'), click('claim:search'),
                       dict(type='commit', text='免疫魔法书'), click('claim:take:4343'),
                       dict(type='text', text='2'), click('stack-number:ok'), wait,
                       dict(type='checkpoint', name='book'), click('game-window:claim:close')]
        events += walk('Down', 550) + walk('Right', 9000) + [dict(type='tick', milliseconds=1800)]
        events += walk('Right', 5500) + [dict(type='tick', milliseconds=1800),
                  click('worldmap-dungeon-3'), click('worldmap-start'), wait,
                  dict(type='tick', milliseconds=1000), wait, dict(type='tick', milliseconds=2400)]
        data, _ = self.ui(events)
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT used_fatigue FROM characters').fetchone(), (int(claim),))
            self.assertEqual(db.execute('SELECT slot,additional FROM character_items WHERE item_id=4343').fetchall(),
                             [(105, 1)] if claim else [])
        return data

    def test_missing(self):
        """未持票时保留选图输入，消息包含真实角色、入场材料、数量和副本名。"""
        data = self.noirpera(False)
        self.assertIsNone(data['dungeon'])
        self.assertFalse(data['worldmap']['submitted'])
        self.assertIsNone(data['flow']['modal'])
        text = ''.join(row.get('text', '') for key, row in zip(data['control_names'], data['ui']['states'])
                       if key.startswith('worldmap-chat:line:'))
        self.assertIn('[入场测试]缺少[免疫魔法书]1个， 无法进入[诺伊佩拉]', text)

    def test_claim_and_enter(self):
        """材料页领取两本，原任务栏收到两本，入场只扣一本。"""
        data = self.noirpera(True)
        first = data['checkpoints']['book']['game_ui']['data']['inventory']['spaces']['0']['105']
        self.assertEqual((first['id'], first['additional']), (4343, 2))
        self.assertEqual(data['dungeon']['phase'], 'Ready')
        self.assertEqual(data['dungeon']['start']['info']['Create']['map_index'], 7101)


if __name__ == '__main__':
    unittest.main()
