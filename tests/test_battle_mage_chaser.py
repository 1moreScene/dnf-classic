"""通过 unittest 同步校验炫纹原指令记录。"""
import json
import unittest

from reference_battle_mage_chaser_exe import OUTPUT, evidence


class BattleMageChaser(unittest.TestCase):
    def test_native(self):
        """逐项核对原始版本、地址范围、属性索引、倍率及变身前后的位移。"""
        self.assertEqual(json.loads(OUTPUT.read_text(encoding="utf-8")), evidence())
