"""离屏执行 Citris 60 的球形槽计算和绘制指令，供客户端逐帧对照。"""
import json
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_physics_exe import ROOT
from reference_skill_exe import OriginalSkills

EVIDENCE = ROOT / 'docs/resources/evidence/hud-gauges.json'


class NativeGauges(OriginalSkills):
    """仅模拟外部对象、时钟、分配器及绘图设备，保留双链表和两次插值。"""

    # 普通 HP 直接从虚表入口开始，势力战用例可从同一函数的参战判断开始。
    hp_start = 0xa4efdd

    def __init__(self):
        """在同一 HUD 中建立两个空表和角色虚函数，并记录绘制提交。"""
        super().__init__()
        self.hud = self.allocate(0x1400)
        self.write_i(0x10dc134, self.actor)
        for offset in (0x4f8, 0x508):
            head = self.allocate(16)
            self.write_i(self.hud + offset + 4, head)
            self.write_i(head, head)
            self.write_i(head + 4, head)
        for i, slot in enumerate((0x240, 0x41c, 0x244, 0x420, 0x434)):
            getter = self.allocate(8)
            self.write_i(self.actor_table + slot, getter)
            # A41B48 的参数 2 由 HP 的状态查询 +434 弹出，MP 分支则直接用作 IMG 帧。
            ret = b'\xc2\x04\x00' if slot == 0x434 else b'\xc3'
            self.cpu.mem_write(getter, b'\xa1' + struct.pack('<I', self.vector + 4*i) + ret)
        self.cpu.mem_write(0xc487d4, b'\xa1' + struct.pack('<I', self.vector + 20) + b'\xc3')
        self.cpu.mem_write(0xc5abe3, b'\xc3')
        self.cpu.mem_write(0xbac6e0, bytes.fromhex('8b442404 c20400'))
        self.cpu.mem_write(0x4012d0, b'\xc3')
        for address, code in [(0x401280, 'c3'), (0xbcbaf0, 'c20c00'), (0xbcbbe0, 'c22400')]:
            self.cpu.mem_write(address, bytes.fromhex(code))
            self.cpu.hook_add(UC_HOOK_CODE, self.draw, begin=address, end=address)

    def draw(self, cpu, address, size, user):
        """保留实际屏幕裁剪上下沿、图像位置、帧号及颜色。"""
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        if address == 0x401280:
            self.bounds = [self.read_i(args + 4), self.read_i(args + 12)]
            return
        color = self.read_i(args + 24) if address == 0xbcbbe0 else -1
        if color & 0xff000000:
            self.calls.append([*struct.unpack('<3i', cpu.mem_read(args, 12)), *self.bounds,
                               f'{color & 0xffffffff:08x}'])

    def sample(self, time, hp, mp, poisoned):
        """从普通 HP/MP 虚函数取值点执行至损失队列维护结束，跨帧保留 HUD。"""
        self.calls = []
        self.write_i(0x20c7020, time)
        for i, value in enumerate((hp, mp, 100, 100, poisoned)):
            self.write_i(self.vector + i*4, value)
        for kind, start in enumerate((self.hp_start, 0xa4f024)):
            self.write_i(self.vector + 20, self.allocate(16))
            bp = 0x20ff000
            self.write_i(bp - 0x18, self.hud)
            self.write_i(bp + 8, kind)
            for reg, value in [(UC_X86_REG_ESP, bp-0x300), (UC_X86_REG_EBP, bp),
                               (UC_X86_REG_EBX, self.hud), (UC_X86_REG_EDI, self.actor),
                               (UC_X86_REG_FPCW, 0x27f)]:
                self.cpu.reg_write(reg, value)
            self.cpu.emu_start(start, 0xa4f2b1, count=20000)
            if self.cpu.reg_read(UC_X86_REG_EIP) != 0xa4f2b1:
                raise RuntimeError('球形槽指令未正常结束')
        return self.calls


def frames():
    """覆盖连续下降、部分恢复、满恢复、中毒切换、静止帧、闪光边界和收尾。"""
    hud = NativeGauges()
    inputs = [(0, 100, 70, False), (100, 60, 50, False), (250, 30, 50, True),
              (350, 40, 75, True), (400, 65, 100, False), (599, 65, 100, False),
              (600, 65, 100, False), (700, 65, 0, False), (950, 65, 0, False),
              (1199, 100, 0, False), (1200, 100, 0, False), (1300, 100, 0, False),
              (2100, 100, 0, False), (2200, 100, 99, False), (2300, 30, 95, False),
              (2400, 10, 60, False), (2900, 10, 60, False), (3100, 10, 60, False),
              (3500, 100, 100, False)]
    return [[list(row), hud.sample(*row)] for row in inputs]


class HudGauges(unittest.TestCase):
    """固定 Rust 离屏测试读入的原版绘制序列。"""

    def test_frames(self):
        """逐帧校验同版 EXE 与已保存的裁剪及颜色。"""
        self.assertEqual(json.loads(EVIDENCE.read_text('utf8')), frames())
