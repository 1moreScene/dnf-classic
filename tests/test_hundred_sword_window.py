"""对照本机 Citris-60 的 20051 初击、斩击及同类短时物件。"""
from pathlib import Path
import os
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_FPCW

from reference_ani import parse
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive


class SwordField(OriginalGameWindows):
    """保留 D78DAC 虚表、643D60 更新、643EF0 重开以及 43E6F0 的两次历史重置。"""

    def __init__(self):
        """给剑阵和施放者提供独立的动画、计时器与数值容器。"""
        super().__init__()
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.obj = self.manager
        self.body = self.obj + 0x1000
        frames = self.obj + 0x2000
        self.owner = self.obj + 0x3000
        values = self.obj + 0x4000
        self.write(self.obj, 0xd78dac)
        self.write(self.obj + 0xd8, self.body)
        self.write(self.obj + 0xec, self.body)
        self.write(self.obj + 0x528, self.owner)
        # 用同一张表的 +23C 读取测试施放者状态。643D60 仍执行原来的状态分支。
        self.write(self.owner, 0xd78dac)
        self.write(self.owner + 0x7f4, 47)
        # HundredSwordHit.ani 首帧 100ms 且无框，第二帧有三个攻击框。AD6F00 取其起点。
        self.write(self.body + 0x60, frames, frames + 2 * 0x8c)
        self.write(0x1164310, 0)
        self.write(frames + 0x2c, frames + 0x2c + 100)
        self.cpu.mem_write(self.body + 0x104, struct.pack('<f', 100.0))
        self.write(0x1298bc8, values)
        self.write(values + 0x44, values + 0x100, values + 0x200)
        self.write(self.obj + 0x238, 1)
        self.write(self.obj + 0x890, 2)
        self.resets = []
        self.damage_reads = []
        # 替代基类更新、主人类型转换、历史容器内部清空、对象时钟读数和数值容器读取。
        for addr, code in [(0x4aae90, 'c3'), (0xc5ba03, '8b442404 c3'), (0x43e710, 'c3'),
                           (0xbc3b90, '8b01 c3'), (0x402180, '8b01 c3')]:
            self.cpu.mem_write(addr, bytes.fromhex(code))
        for addr in (0x43e710, 0x402180):
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=addr, end=addr)
        self.invoke(0x643fa0)
        self.write(self.obj + 0x88c, 212)  # 技能 86 等级 1 的 [pvp] 第 1 列，由创建附加区传入。
        self.invoke(self.read(0xd78dac + 0x2ec), 1)

    def observe(self, cpu, address, size, user):
        """记录真实回调选取的容器地址，区分历史清空与读取连斩伤害。"""
        events = self.resets if address == 0x43e710 else self.damage_reads
        events.append(cpu.reg_read(UC_X86_REG_ECX) - self.obj)

    def invoke(self, address, *args):
        """只允许原函数从受控返回地址正常退出。"""
        self.call(address, self.obj, *args)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop

    def tick(self, animation_ms, object_ms):
        """分别提供 4D9A80 所用的动画时刻和 BC3B90 所用的对象时刻。"""
        self.write(self.body + 0x54, animation_ms)
        self.write(self.obj + 0x80, object_ms)
        self.invoke(0x643d60)
        return self.read(self.obj + 0x49c) & 0xff

    def slash(self):
        """模拟 792CDE 的方向与角度实参，不在调用者一侧设置斩击开始时间。"""
        self.write(self.owner + 0x7f4, 48)
        self.invoke(0x643ef0, 1, 0)


class HundredSwordWindow(unittest.TestCase):
    """从原指令读回 20051 的攻击许可、计时起点和每段命中历史。"""

    def test_landing(self):
        """初击关闭取第二帧起点加 50ms，与对象计时器无关。"""
        for speed, start in ((100.0, 100), (200.0, 50)):
            field = SwordField()
            field.cpu.mem_write(field.body + 0x104, struct.pack('<f', speed))
            self.assertEqual(field.read(field.obj + 0x888) & 0xff, 1)
            self.assertEqual(field.tick(start, 2000), 1)
            self.assertEqual(field.tick(start + 49, 4000), 1)
            self.assertEqual(field.tick(start + 50, 4001), 0)
            self.assertEqual(field.read(field.obj + 0x87c), 0xffffffff)
            self.assertEqual(field.resets, [])

    def test_slashes(self):
        """跨帧后才推进物件，每次从首次有效更新起算，初击动画和上一次斩击均不影响计时。"""
        field = SwordField()
        self.assertEqual(field.tick(150, 1000), 0)
        for count, now in enumerate((1200, 1600), 1):
            field.slash()
            self.assertEqual(field.read(field.obj + 0x888) & 0xff, 0)
            self.assertEqual(field.read(field.obj + 0x87c), 0xffffffff)
            self.assertEqual(field.resets, [0x3fc, 0x454] * count)
            self.assertEqual(field.damage_reads, [0x88c])
            self.assertEqual(field.tick(150, now), 1)
            self.assertEqual(field.read(field.obj + 0x87c), now)
            self.assertEqual(field.tick(150, now + 49), 1)
            self.assertEqual(field.tick(150, now + 50), 0)

        # 上一斩仍开放时再次触发也重置命中和计时，无须等待旧窗口自然关闭。
        field.slash()
        self.assertEqual(field.tick(150, 1700), 1)
        self.assertEqual(field.tick(150, 1720), 1)
        field.slash()
        self.assertEqual(field.tick(150, 1730), 1)
        self.assertEqual(field.tick(150, 1750), 1)
        self.assertEqual(field.tick(150, 1780), 0)
        self.assertEqual(field.resets, [0x3fc, 0x454] * 4)
        self.assertEqual(field.damage_reads, [0x88c])

    def test_disabled_before_first_tick(self):
        """+2F0 未放行的更新不写 +87C，开放后才记录第一轮时刻。"""
        field = SwordField()
        field.slash()
        field.invoke(field.read(0xd78dac + 0x2ec), 0)
        self.assertEqual(field.tick(500, 800), 0)
        self.assertEqual(field.read(field.obj + 0x87c), 0xffffffff)
        field.invoke(field.read(0xd78dac + 0x2ec), 1)
        self.assertEqual(field.tick(501, 910), 1)
        self.assertEqual(field.read(field.obj + 0x87c), 910)
        self.assertEqual(field.tick(501, 960), 0)


class PracticeObjects(unittest.TestCase):
    """核对延迟交付测试使用的原始攻击帧，区分动画时长与 EXE 关闭攻击的时刻。"""

    def test_attack_frames(self):
        """从原始 LST 解析物件和动画，逐份比对工程内同一路径的内容。"""
        source = Path(os.environ.get('CITRIS60', Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60'))
        original = Archive.open(source / 'Script.pvf')
        project = Archive.open(ROOT / 'dnf-client/Script.pvf')
        rows = original.read('passiveobject/passiveobject.lst').decode('cp949').lower().split()
        paths = dict(zip(rows[::2], rows[1::2]))
        # 每项给出主体或附加 ANI 的序号，以及原速下每帧的 DELAY 和攻击框数。
        thunder = [(120, 1), (120, 1), (120, 0)]
        clips = {
            20051: {0: [(100, 0), (None, 3)]},
            21032: {0: [(130, 3), (130, 0), (None, 0)]},
            23040: {0: [(150, 3), (150, 0), (None, 0)]},
            24012: dict.fromkeys(range(3), thunder),
            24013: dict.fromkeys(range(3), thunder),
            22017: {0: [(70, 0)] * 2 + [(70, 1)] * 5 + [(70, 0)] * 2,
                    3: [(70, 1)] * 7 + [(70, 0)] * 2},
            21038: {0: [(80, 0)] * 3 + [(100, 2)] * 2 + [(300, 2)] +
                    [(100, 0)] * 8 + [(100, 1)] * 2 + [(100, 0)]},
        }
        for index, actions in clips.items():
            path = 'passiveobject/' + paths[str(index)].strip('`')
            obj = original.read(path)
            self.assertEqual(obj, project.read(path), path)
            names = re.findall(r'`([^`]+\.ani)`', obj.decode('cp949'), re.I)
            for slot, expected in actions.items():
                name = path.rsplit('/', 1)[0] + '/' + names[slot]
                data = original.read(name)
                self.assertEqual(data, project.read(name), name)
                actual = []
                for frame in parse(data)['frames']:
                    delay = next((p['value']['value'] for p in frame['parameters'] if p['tag'] == '[DELAY]'), None)
                    actual.append((delay, sum(b['tag'] == '[ATTACK BOX]' for b in frame['boxes'])))
                self.assertEqual(actual, expected, name)


if __name__ == '__main__':
    unittest.main()
