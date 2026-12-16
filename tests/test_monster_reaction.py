"""执行原版状态 3 的选择与退出分支，核对洛兰哥布林的硬直和动作速度。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP
from test_dungeon import Archive, PVF
from test_hit_reaction import OriginalHitReaction
from town_area_resources import parse
from test_monster_control import OriginalMaster


class NativeMonsterReaction(unittest.TestCase):
    """对象、字段包装和外部请求接口由夹具提供，执行映像中原有的算术和分支。"""

    def setUp(self):
        """核对怪物虚表中的受击和攻速入口，另记录状态请求。"""
        self.u = u = OriginalMaster()
        for offset, entry in ((0x274, 0x848530), (0x404, 0x4be410), (0x540, 0x4c9960),
                              (0x398, 0x4bb3e0), (0x4bc, 0x4c8f20), (0x5b4, 0x4c9170)):
            self.assertEqual(u.read(0xdfce74 + offset), entry)
        for offset, address, code in ((0x434, 0x1300, '31c0 c20400'),
                                      (0x2a0, 0x1320, '8b442404 894104 c21400')):
            u.write(u.table + offset, u.table + address)
            u.cpu.mem_write(u.table + address, bytes.fromhex(code))

    def execute(self, start, end):
        """保留原局部变量寻址，限制执行步数并检查停点。"""
        u = self.u
        for register, value in ((UC_X86_REG_EBP, u.stack), (UC_X86_REG_ESP, u.stack - 0x500),
                                (UC_X86_REG_ESI, u.obj)):
            u.cpu.reg_write(register, value)
        u.cpu.emu_start(start, end, count=5000)
        self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), end)

    def test_goblin_hit_frames(self):
        """核对两套受击动作的保留帧和受击框，防止把 10000 毫秒作为硬直时间。"""
        pvf = Archive.open(PVF)
        for name in ('damage1', 'damage2'):
            clip = parse(pvf.read(f'monster/goblin/animation_goblin2/{name}.ani'))
            frame, = clip['frames']
            self.assertIn('[DAMAGE BOX]', {box['tag'] for box in frame['boxes']})
            self.assertEqual([p['value']['value'] for p in frame['parameters'] if p['tag'] == '[DELAY]'], [10000])

    def test_knockback_clock(self):
        """用实际恢复值 500 及普通 100% 受击生成原硬直时长，并作为退出条件的输入。"""
        u = self.u
        result = OriginalHitReaction().knockback(
            dict(kind=0, no_push=False, push_enabled=True, hit_scale=1, recovery=500,
                 recovery_multiplier=1, damage_motion_bonus=0, attacker_recovery_reduction=0),
            dict(recovery_max=2000, delay_max_ms=500, delay_min_ms=0))
        self.assertEqual(result, dict(speed=400, acceleration=-2666, duration_ms=375))
        u.write(u.obj + 0x1f74, result['duration_ms'])
        for elapsed in (0, 374, 375, 376):
            u.write(u.obj + 0x1e28, elapsed)
            u.write(u.obj + 4, 3)
            self.execute(0x4cc623, 0x4cd007)
            self.assertEqual(u.read(u.obj + 4), 3 if elapsed < result['duration_ms'] else 0)

    def test_second_hit(self):
        """仍在硬直中再次受击，原版切换另一受击主体。"""
        u = self.u
        u.write(u.obj + 0x1e20, 3)
        for previous in (0, 1):
            u.write(u.obj + 0x1f70, previous)
            self.execute(0x4c1edb, 0x4c1f16)
            self.assertEqual(u.read(u.stack - 0x20), 1 - previous)

    def test_walking_parameters(self):
        """执行 4CA1AF 取轴参数直至 4BC 调用前，保留原 450、浮点常量和整数截断。"""
        u = self.u
        calls = []

        def record(cpu, address, size, data):
            """保存设置轴参数的六个栈实参。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            calls.append(struct.unpack('<6i', cpu.mem_read(stack + 4, 24)))

        self.assertEqual(u.read(0xdfce74 + 0x450), 0x7a69d0)
        u.write(u.table + 0x450, 0x7a69d0)
        setter = u.table + 0x1380
        u.write(u.table + 0x4b0, setter)
        u.cpu.mem_write(setter, bytes.fromhex('c21800'))
        u.cpu.hook_add(UC_HOOK_CODE, record, begin=setter, end=setter)
        self.execute(0x4ca1af, 0x4ca249)
        self.assertEqual(calls, [(0, 143, 119, 1, 0, 0), (1, 114, 95, 1, 0, 0)])
        stack = u.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(struct.unpack('<4i2f', u.cpu.mem_read(stack, 24)), (1, 0, 1000, 1000, 1., 1.))

    def test_attack_rate_sources(self):
        """在 4BC 调用前读取两个来源、两个固定值和两个单精度倍率。"""
        u = self.u
        self.execute(0x4cb87c, 0x4cb898)
        stack = u.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(struct.unpack('<4i2f', u.cpu.mem_read(stack, 24)), (2, 2, 1000, 1000, 1., 1.))
