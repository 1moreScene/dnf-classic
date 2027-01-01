"""执行原版物品工厂调用点、附着类型写入和边框绘制，区分封装与绑定。"""
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP,
                                UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_item_move_exe import OriginalItemMove


class OriginalTradeIcons(unittest.TestCase):
    """用真实装备虚表 D29DFC 访问实例数据，不从 Rust 代码生成预期封装状态。"""

    def factory(self, start, attach, auction_seal=None):
        """保留调用点压入的八个参数。只越过工厂分配阶段，手工提供未初始化的实例。"""
        m = OriginalItemMove()
        m.cpu.reg_write(UC_X86_REG_EBP, m.bp)
        m.cpu.reg_write(UC_X86_REG_ESP, m.bp - 0x2000)
        if auction_seal is not None:
            # A3BABC 读 19 字节物品，封装字节后紧跟物品编号。
            m.cpu.reg_write(UC_X86_REG_EBX, m.obj)
            m.cpu.mem_write(m.obj + 0x9e, struct.pack('<BI', auction_seal, 27106) + bytes(14))
        m.cpu.emu_start(start, 0x59de80, count=60)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x59de80)
        sp = m.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(sp, m.bp - 0x2000 - 36)
        self.assertEqual(m.read_i(sp + 32) & 255, 1 if auction_seal is None else auction_seal)
        if auction_seal is not None:
            self.assertEqual(m.read_i(sp + 4), 27106)
        # 59E1A9 调虚表 +18 → 48BE20，实例 +8 是脚本数据起点。
        m.write_i(m.owner, 0xd29dfc)
        m.write_i(m.owner + 0x2c, attach)
        m.write_i(m.owner + 0x30, 0xff)
        m.cpu.reg_write(UC_X86_REG_EBP, sp - 4)
        m.cpu.reg_write(UC_X86_REG_ESI, m.owner)
        m.cpu.emu_start(0x59e1a9, 0x59e1ca, count=40)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x59e1ca)
        flag = m.read_i(m.owner + 0x30)
        return flag, m.decoration(attach, flag, 0, mark=False)

    def test_peer_offer(self):
        """交易通知 15 在换格和新建分支均传 1，只有类型 3 恢复封装。"""
        for start in (0x428314, 0x42835a):
            self.assertEqual(self.factory(start, 3), (1, [(10,20,119), (11,21,118)]))
            self.assertEqual(self.factory(start, 1), (0, [(10,20,200)]))
            self.assertEqual(self.factory(start, 0), (0, []))

    def test_private_store(self):
        """购买和进店商品也以 1 调工厂，不给普通材料或交易删除物品添加封装。"""
        for start in (0x982e7e, 0x98498e):
            self.assertEqual(self.factory(start, 3), (1, [(10,20,119), (11,21,118)]))
            self.assertEqual(self.factory(start, 2), (0, [(10,20,201)]))
            self.assertEqual(self.factory(start, 0), (0, []))

    def test_auction_row(self):
        """拍卖行有独立标志位。相同的类型 3 对 0、1 分别使用绑定与封装边框。"""
        self.assertEqual(self.factory(0xa3babc, 3, 0), (0, [(10,20,200)]))
        self.assertEqual(self.factory(0xa3babc, 3, 1), (1, [(10,20,119), (11,21,118)]))
