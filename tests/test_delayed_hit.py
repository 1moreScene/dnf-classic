"""在同版 x86 映像中检查追击位置、感电临时命中与场景反馈。"""
import json
import os
import re
import struct
import subprocess
import tempfile
from pathlib import Path
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from test_monster_height import NativeHeight, ROOT, CLIENT, Archive, body, assets


class OriginalContact(NativeHeight):
    """替代对象查询，执行原 63E47A 偏移登记、63D931 坐标分支和 AD61F0 图像测量。"""

    def __init__(self):
        """以隔离内存中的坐标、朝向、高度、主体指针和对象身份作为虚表返回值。"""
        super().__init__()
        self.table = self.manager + 0x2000
        self.owner = self.manager + 0x1000
        self.event = self.manager + 0x3000
        for obj in (self.manager, self.owner, self.effect):
            self.write(obj, self.table)
        self.write(self.effect + 4, self.owner)
        self.write(self.event, self.manager)
        # +94 接受一个轴号，其余 getter 分别返回对象内的固定字段。
        for slot, offset in [(0x198, 4), (0x98, 8), (0xa0, 16), (0xf0, 20),
                             (0xcc, 24), (0x100, 28), (0x40, 32), (0x44, 36)]:
            address = self.stop + 0x1000 + slot
            self.write(self.table + slot, address)
            self.cpu.mem_write(address, bytes([0x8b, 0x41, offset, 0xc3]))
        self.write(self.table + 0x94, self.stop + 0x100)
        self.cpu.mem_write(self.stop + 0x100, bytes.fromhex('8b442404 8b448108 c20400'))

    def run_range(self, start, end):
        """只允许在指定的共享出口停止。"""
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x800)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.emu_start(start, end, count=5000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end

    def contact(self, follow_owner, owner, right, height, image):
        """登记后同时移动双方，在调用 46FF80 前读取原始的三个整数实参。"""
        self.write(self.owner + 8, 300, 180, 0)
        self.write(self.manager + 8, 340, 180, 0)
        self.write(self.stack - 0x3c, int(follow_owner))
        self.write(self.stack + 12, self.owner)
        self.write(self.stack - 0x20c, self.manager)
        self.cpu.mem_write(self.stack - 0x1c, struct.pack('<3H', 340, 185, 30))
        self.run_range(0x63e47a, 0x63e4b2)
        self.write(self.event + 0x1d0, int(follow_owner))
        self.cpu.mem_write(self.event + 0x1d4, bytes(self.cpu.mem_read(self.stack - 0x38, 12)))
        self.write(self.owner + 8, *owner)
        self.write(self.manager + 8, 410, 210, 95, height, int(right), self.motion if image else 0)
        if image:
            # 原 +100 返回动画实例，当前帧缓存位于实例 +6C。
            self.frame(self.motion + 0x6c - 0x200, **image)
            self.write(self.motion + 0xf8, 0)
        self.cpu.reg_write(UC_X86_REG_EBX, self.effect)
        self.cpu.reg_write(UC_X86_REG_ESI, self.event)
        self.write(self.stack - 0x14, self.effect)
        self.run_range(0x63d931, 0x63dc27)
        return list(struct.unpack('<3i', self.cpu.mem_read(self.cpu.reg_read(UC_X86_REG_ESP), 12)))

    def lightning(self):
        """只替换时钟随机值、浮点容器访问和对象查询，运行取余、量化及 6BE920 正文写入。"""
        draws = iter([0, 90, 119])

        def random_value(cpu, address, size, data):
            """顺序提供三次 92B830 的返回值。"""
            cpu.reg_write(UC_X86_REG_EAX, next(draws))

        for address, code in [(0x92b830, 'c3'), (0x438b60, 'd901 c3'),
                              (0x44ff40, '8b442404 8b00 8901 c20400'),
                              (0x46f2f0, '8b442404 d900 d801 d919 c20400')]:
            self.cpu.mem_write(address, bytes.fromhex(code))
        self.cpu.hook_add(UC_HOOK_CODE, random_value, begin=0x92b830, end=0x92b830)
        self.write(self.manager + 32, 0x211, 10000)
        self.write(self.event + 0x30, self.manager)
        self.write(self.stack + 12, self.particle)
        self.write(self.stack - 0x18, 17)
        for i, value in enumerate((120.5, 135., 85., 7., 9., 11.)):
            self.cpu.mem_write(self.particle + 8 * i, struct.pack('<f', value))
        self.write(self.table + 0x2b4, self.read(self.table + 0x198))
        self.cpu.reg_write(UC_X86_REG_EBX, self.owner)
        self.cpu.reg_write(UC_X86_REG_ESI, self.event)
        self.run_range(0x527061, 0x527156)
        stack = self.cpu.reg_read(UC_X86_REG_ESP)
        packet = self.cpu.mem_read(0x10dd490, 18)
        return struct.unpack('<5i', self.cpu.mem_read(stack + 4, 20)), struct.unpack('<2H6h2B', packet)


class DelayedHit(unittest.TestCase):
    """对照原分支和本机两席回放。"""

    def test_original_remote_queue(self):
        """非控制席不派发 13。执行 63DFE0，确认同刻到期的两项仍分两次摘链并安装下一份 ATK。"""
        native = OriginalContact()
        cpu = native.cpu
        head, first, second = native.event, native.event + 0x100, native.event + 0x400
        native.write(native.effect + 0x880, head, 2)
        native.write(head, first, second)
        native.write(first, second, head, native.manager, 50)
        native.write(second, head, first, native.manager, 50)
        # 只提供通用物件更新、控制权、对象时钟、节点析构及 ATK 写入的接口。
        native.write(native.table + 0x1a4, native.stop + 0x200)
        native.write(native.table + 0x88, native.stop + 0x220)
        for address, code in [(0x4aae90, 'c3'), (0x4a8e70, '31c0 c3'), (0xbc3b90, '8b01 c3'),
                              (0x5edfa0, 'c3'), (native.stop + 0x200, '8b442404 894108 c20400'),
                              (native.stop + 0x220, 'c20800')]:
            cpu.mem_write(address, bytes.fromhex(code))
        for now, size, front in ((49, 2, first), (50, 1, second), (51, 0, head)):
            native.write(native.effect + 0x80, now)
            native.call(0x63dfe0, native.effect)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), native.stop)
            self.assertEqual(native.read(native.effect + 0x884), size)
            self.assertEqual(native.read(head), front)
            self.assertEqual(native.read(front + 4), head)
            if size == 1:
                self.assertEqual(native.read(native.effect + 8), second + 0x10)

    def test_original_combo_callback(self):
        """执行 78584E 的状态、子状态、武器和段数分支，在 780FC0 入口读取登记参数。"""
        native = OriginalContact()
        cpu = native.cpu
        # 用测试对象提供数值容器和武器虚接口的返回值，保留原来的取址、比较与方向选择。
        cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        native.write(native.table + 0x644, native.stop + 0x300)
        cpu.mem_write(native.stop + 0x300, bytes.fromhex('8b4104 c3'))
        calls = []

        def register(machine, address, size, user):
            """读取交给延迟对象的时间和方向，本例不运行物件工厂。"""
            stack = machine.reg_read(UC_X86_REG_ESP)
            calls.append(struct.unpack('<2I', machine.mem_read(stack + 12, 8)))

        cpu.hook_add(UC_HOOK_CODE, register, begin=0x780FC0, end=0x780FC0)
        cpu.mem_write(0x780FC0, bytes.fromhex('c2 2c 00'))
        for state, sub, weapon, index, expected in (
            (8, 67, 5, 0, [(50, 1)]), (8, 67, 5, 1, [(50, 2)]), (8, 67, 5, 2, [(50, 1)]),
            (8, -1, 5, 0, []), (8, 67, 1, 0, []), (32, 67, 5, 0, []),
        ):
            native.write(native.owner + 4, weapon)
            native.write(native.owner + 0x1E20, state)
            native.write(native.owner + 0x333C, sub)
            native.write(native.owner + 0x20DC, index)
            cpu.reg_write(UC_X86_REG_ESI, native.owner)
            calls.clear()
            native.run_range(0x78584E, 0x7858B8)
            self.assertEqual(calls, expected, (state, sub, weapon, index))

    def test_original_lightning(self):
        """创建 XYZ 保持原点，只有接触框副本加上三轴偏移，尺寸不变。"""
        created, contact = OriginalContact().lightning()
        self.assertEqual(created, (46002, 17, 120, 135, 85))
        self.assertEqual(contact, (0x211, 10000, 90, 135, 114, 7, 9, 11, 0, 0))

    def test_original_branches(self):
        """跟随受体、缺失主体、空图、左右不对称和翻转均经过原指令。"""
        native = OriginalContact()
        image = dict(xy=(-27, -83), trim=(6, 11), size=(58, 92), scale=(1.25, 1.5))
        owner = [80, 160, 0]
        self.assertEqual(native.contact(False, owner, True, 80, image), [410, 215, 125])
        self.assertEqual(native.contact(True, owner, True, 80, None), [120, 165, 30])
        empty = dict(image, size=(0, 0))
        self.assertEqual(native.contact(True, owner, True, 80, empty), [410, 165, 95])
        for right in (True, False):
            self.assertEqual(native.contact(True, owner, right, 80, image),
                             [384 if right else 364, 165, 95])
            self.assertEqual(native.contact(True, [600, 160, 300], right, 80, dict(image, flip=1)),
                             [456, 165, 175])

    def test_training(self):
        """回放修炼道场的光剑猛龙，在原画布检查受击点、暴击附层和两次伤害数字。"""
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder)
            if 'DNF_DAMAGE_OUTPUT' in os.environ:
                parent = Path(os.environ['DNF_DAMAGE_OUTPUT']).resolve()
                parent.mkdir(parents=True, exist_ok=True)
                output = Path(tempfile.mkdtemp(prefix='rapid-', dir=parent))
            result = subprocess.run(
                ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib',
                 'delayed_contact_training', '--', '--test-threads=1'],
                cwd=ROOT, env=dict(os.environ, DNF_DAMAGE_OUTPUT=str(output)), text=True,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertIn('1 passed', result.stdout)
            frames = list(output.glob('rapid-*.png'))
            self.assertEqual({p.stem for p in frames}, {f'rapid-{t}' for t in (200, 300, 400, 700)})
            for frame in frames:
                with frame.open('rb') as stream:
                    self.assertEqual(struct.unpack_from('>II', stream.read(24), 16), (854, 480))

    def test_battle(self):
        """洛兰真实动作的当前帧由独立 ANI、IMG 读取器提供给原代码，对比 Rust 在两席使用的坐标。"""
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
             'delayed_contact', 'mastery_actions_dual', 'mastery_actions_rapid', 'berserker_frenzy',
             'witch_broom_spin', 'fighter_brawler_strikes_sting_and_back', 'fighter_nen_spiral_thunder_and_field_damage',
             'fighter_suplex_thunder', 'soulbringer_slash_damage', 'status_projection_temporary_contact',
             '--nocapture', '--test-threads=1'],
            cwd=ROOT, env=dict(os.environ, DNF_DELAYED_COMPARE='1'), stdout=subprocess.PIPE,
            text=True, stderr=subprocess.STDOUT)
        self.assertEqual(result.returncode, 0, result.stdout)
        rows = re.findall(r'delayed-hit (\[.*\])', result.stdout)
        self.assertEqual(len(rows), 1, result.stdout)
        path, height, samples = json.loads(rows[0])
        native = OriginalContact()
        pvf = Archive.open(CLIENT / 'Script.pvf')
        image = body(pvf, assets(), path)
        self.assertEqual(len(samples), 12)
        for owner, right, scaled, actual in samples:
            frame = dict(image, scale=(1.5, 1.5), flip=1) if scaled else image
            self.assertEqual(actual, native.contact(True, owner, right, height, frame))


if __name__ == '__main__':
    unittest.main()
