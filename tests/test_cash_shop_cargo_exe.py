"""在隔离的 x86 环境中执行原版金库档位读写和商城道具筛选。"""
import unittest

from reference_skill_exe import OriginalSkills


class CashShopCargoExe(unittest.TestCase):
    """按 CFC750 的容量表和 NewCashShop.etc 的在售行构造输入。"""

    def test_upgrade_goods(self):
        """A902DB 调用 A8A850 筛选道具，逐档核对货号和物品编号。"""
        m = OriginalSkills()
        capacities = (8, 24, 40, 56, 72, 88, 104, 120)
        kits = ((100063, 50), (100064, 57), (100065, 58), (100066, 59),
                (100067, 60), (100068, 61), (100069, 62))
        for tier, capacity in enumerate(capacities):
            m.protect(0x11627E8 + tier * 0x14, capacity)
        m.protect(0x1162888, -1)
        row, numbers = m.allocate(0x88), m.allocate(12)

        def visible(goods, item, *, upgrade=True):
            """写入原商品行的货号和物品编号，其他限售条件保持未启用。"""
            m.write_i(row + 8, goods)
            m.write_i(row + 0x14, item)
            self.assertEqual(m.call(0xA87950, [row]) & 0xFF, upgrade)
            return m.call(0xA8A850, [row]) & 0xFF

        for tier, capacity in enumerate(capacities):
            with self.subTest(capacity=capacity):
                m.call(0xA27140, [capacity])
                self.assertEqual(m.call(0xA26C60, []), tier)
                self.assertEqual(m.call(0xA26C70, []), capacity)
                m.call(0xA87A30, [numbers])
                # 满级时仍写默认货号，A879D0 的 -1 让 A8A8EA 拒绝该行。
                goods, item = kits[tier] if tier < len(kits) else (100063, -1)
                self.assertEqual([m.read_i(numbers + i) for i in (0, 4, 8)], [goods, -1, -1])
                self.assertEqual(m.call(0xA879D0, []), item)
                self.assertEqual(tuple(kit for kit in kits if visible(*kit)), kits[tier:tier + 1])
                # 交叉组合仅探测两次比较，不代表实际在售行。
                if 0 < tier < len(kits):
                    previous_goods, previous_item = kits[tier - 1]
                    self.assertFalse(visible(previous_goods, item))
                    self.assertFalse(visible(goods, previous_item))
                # 同一 [item] 段中紧邻升级工具的两种普通商品均应保留。
                self.assertTrue(visible(100052, 37, upgrade=False))
                self.assertTrue(visible(100075, 51, upgrade=False))


if __name__ == '__main__':
    unittest.main()
