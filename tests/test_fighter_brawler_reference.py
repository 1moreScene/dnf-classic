"""只读核对本地参考服的飞盘入口与扣量顺序，实际落库由同组 Rust 频道测试验证。"""
from pathlib import Path
import os
import unittest
from zipfile import ZipFile

from test_fighter_brawler import Archive, CLIENT, digest

SOURCE = Path(os.getenv('CITRIS_SERVER_ZIP', 'D:/BaiduNetdiskDownload/Citris60-Server-src-20261206.zip'))
SHA = '3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d'


class ReferenceServer(unittest.TestCase):
    """版本、调用链与运行结果分别验证，不编译或启动参考服存档组件。"""

    def test_debit_source(self):
        """核验 47 的参数、同号冷却、数量条件和成功后登记的先后关系。"""
        if not SOURCE.exists():
            self.skipTest('本机需配置 CITRIS_SERVER_ZIP 指向完整参考源码包')
        self.assertEqual(digest(SOURCE), SHA)
        with ZipFile(SOURCE) as archive:
            def source(path):
                """只读取已核对摘要的源码，不落地、不创建角色库。"""
                raw = archive.read('Citris60-Server/src/Citris60.Server/' + path)
                return ' '.join(raw.decode('utf-8-sig').split())

            handler = source('Handlers/Items/InventoryHandlers.cs')
            self.assertIn('services.ConsumeWithCooldown( charId, slot, itemId, item.ItemCount, key, '
                          'rule.CoolTime, rule)', handler)
            service = source('Services/GameServices.cs').split('public bool ConsumeWithCooldown(', 1)[1]
            record = service.index('_characters.ConsumeTimedItem(characterId, slot, item, count, rule, nowSec)')
            self.assertLess(service.index('if (deadline > now'), record)
            self.assertGreater(service.index('cooldowns[group] = now + duration;'), record)
            timed = source('Data/Inventory/CharacterStore.ItemLocksAndTimed.cs')
            self.assertIn('rule.HasCoolGroup ? (1L << 32) | rule.CoolGroup : item;', timed)
            self.assertIn('if (!ConsumeStackLocked(characterId, slot, item, expectedCount))', timed)
            stack = source('Data/Inventory/CharacterStore.Inventory.cs').split(
                'internal bool ConsumeStackLocked(', 1)[1].split('}', 1)[0]
            self.assertIn('expectedCount == 1 ? "DELETE FROM character_items', stack)
            self.assertIn('UPDATE character_items SET item_count=item_count-1', stack)
            self.assertEqual(stack.count('AND slot_index=?2 AND item_key=?3 AND item_count=?4'), 2)
            self.assertIn('return consume.StepDone() && Changes() == 1;', stack)
        script = Archive.open(CLIENT / 'Script.pvf').read('stackable/throw/w_disk1.stk')
        self.assertRegex(script, rb'\[minimum level\]\s+12\b')
        self.assertRegex(script, rb'\[cool time\]\s+3000\b')
        self.assertNotIn(b'[cooltime group]', script)
        self.assertNotIn(b'[cooltime maintenance]', script)


if __name__ == '__main__':
    unittest.main()
