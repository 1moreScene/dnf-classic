"""逐帧执行 Citris-60 的雷龙积分、转向、龙身创建和轨迹跟随。"""
import json
import struct
import unittest
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_game_windows_exe import OriginalGameWindows, UC_HOOK_CODE
from reference_physics_exe import OriginalPhysics
from test_fighter_projectiles import ROOT, Archive, dungeon_data

REPORT = ROOT / "docs/pvf-script/evidence/nen-dragon-frames.json"
FADE = ROOT / "docs/pvf-script/evidence/nen-dragon-fade.json"


def bits(v):
    """按原向量位模式传递单精度坐标。"""
    return struct.unpack("<I", struct.pack("<f", v))[0]


class Dragon:
    """向原虚表提供时钟、技能表、角色输入和坐标存储，不替换原计时、选速、历史和插值逻辑。"""

    def __init__(self, pvf, right):
        """初始化前景角色、原 +8BC 双端队列、+8E8 分节数组与 B2FA40 时钟。"""
        self.m = m = OriginalGameWindows()
        self.physics = OriginalPhysics()
        _, self.level, self.static = dungeon_data(pvf, "skill/fighter/lightningdragon.skl")
        self.right = right
        self.now = 0
        self.xyz = [300, 220, 60]
        self.velocity = [0, 0]
        self.position = self.xyz.copy()
        self.parts = []
        self.born = {}
        self.removed = []
        self.states = []
        self.table, self.head, self.actor, physics, vector, blocks, data, self.body = (
            m.manager + i for i in (0, 0x1000, 0x2000, 0x3000, 0x4000, 0x5000, 0x6000, 0x8000))
        m.write(self.head, self.table)
        m.write(self.actor, self.table)
        m.write(self.head + 0xc8, physics)
        m.write(physics, vector)
        m.write(vector, self.table)
        m.write(self.head + 0x87c, self.actor)
        m.write(self.head + 0x8c0, 1, blocks, 0, 0)
        m.write(blocks, data)
        m.write(self.head + 0x8e8, self.body, self.body, self.body + 0x200)
        m.write(self.head + 0x8f4, self.level[3], -1, 1)
        m.write(0xfc5cac, 512, self.body + 0x400)
        m.write(0x108d90c, 1)
        m.write(self.body + 0x600, bits(0.5))
        m.cpu.mem_write(0x438b60, b'\xd9\x05' + struct.pack('<I', self.body + 0x600) + b'\xc3')
        m.write(self.table + 8, 0x408580)
        for offset, pop in [(12, 8), (0x88, 8), (0x94, 4), (0x98, 0), (0x9c, 0), (0x170, 4),
                            (0xa0, 0), (0xcc, 0), (0x118, 16), (0x174, 0), (0x1ac, 0),
                            (0x1dc, 0), (0x23c, 0), (0x2a0, 20), (0x668, 4), (0x670, 4), (0x6a0, 4)]:
            m.write(self.table + offset, m.stop + offset)
            self.stub(m.stop + offset, pop)
        for address, pop in [(0x4aae90, 0), (0x4a8e70, 0), (0xbc3b90, 0), (0x562570, 8),
                             (0x562690, 32), (0x562760, 24), (0x4fa3a0, 0), (0x406070, 12),
                             (0x4abd50, 0), (0x4a8550, 16), (0xad79d0, 8), (0x4db890, 16)]:
            self.stub(address, pop)
        # 6504A9..6504B3 对已经登记到龙头的子节调用 62F9F0。模拟分配返回后保留实际 vector 写入。
        m.cpu.mem_write(0x4fa3a0, b'\x50\x54\xb9' + struct.pack('<I', self.head + 0x8e4) +
                        b'\xe8' + struct.pack('<i', 0x62f9f0 - 0x4fa3ac) + b'\x58\xc3')
        m.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        m.cpu.reg_write(UC_X86_REG_ESI, self.head)
        m.cpu.reg_write(UC_X86_REG_EDI, 90)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x64fabf, 0x64fbf2, count=10000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x64fbf2
        m.call(0xb2fa40, self.head + 0x900, self.static[10], -1, 0, 0)
        m.call(0xb2fa70, self.head + 0x900, 0)

    def stub(self, address, pop):
        """按此函数原调用约定仅替换场景接口。"""
        self.m.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
        self.m.cpu.hook_add(UC_HOOK_CODE, self.hook, begin=address, end=address)

    def hook(self, cpu, address, size, unused):
        """返回输入和当前时间，保留实际速度、分节及坐标写入。"""
        m = self.m
        receiver = cpu.reg_read(UC_X86_REG_ECX)
        stack = cpu.reg_read(UC_X86_REG_ESP)
        arg, val = m.read(stack + 4), m.read(stack + 8)
        if address == 0xbc3b90:
            if m.read(stack) == 0x6ebd7c:
                assert receiver == self.actor + 0x1e28
                result = self.now - self.state_start
            else:
                result = self.now - self.born.get(receiver - 0x50, 0)
        elif address == 0x562570:
            result = self.static[arg]
        elif address in (0x562690, 0x562760):
            result = self.level[arg]
        elif address == 0x4a8e70:
            result = 1
        elif address == 0x4fa3a0:
            obj = self.body + 0x1000 * (len(self.parts) + 1)
            m.write(obj, self.table)
            duration = struct.unpack('<H', cpu.mem_read(m.read(stack + 40) + 7, 2))[0]
            m.write(obj + 0x8a0, duration)
            self.born[obj] = self.now
            self.parts.append([val] + [m.read(stack + i) for i in (16, 20, 24)])
            result = obj
        elif address == 0xad79d0:
            self.alpha = val >> 24
            result = 1
        elif address == m.stop + 0x170:
            self.removed.append(receiver)
            result = 1
        elif address == m.stop + 0x2a0:
            self.states.append((receiver, arg))
            result = 1
        elif address in (m.stop + 0x98, m.stop + 0x9c) and receiver == self.head:
            result = self.xyz[(address - m.stop - 0x98) // 4]
        elif address == m.stop + 12:
            self.velocity[arg] = struct.unpack('<f', struct.pack('<I', val))[0]
            result = 1
        elif address == m.stop + 0x668:
            result = self.keys[arg]
        elif address == m.stop + 0x94:
            result = self.xyz[arg]
        elif address == m.stop + 0x88:
            self.parts[(receiver - self.body) // 0x1000 - 1][1 + arg] = struct.unpack('<i', struct.pack('<I', val))[0]
            result = 1
        else:
            # 控制状态 60、主人位置和初始方向均由用例提供。
            result = {0xcc: self.right, 0x98: 300, 0x9c: 220, 0xa0: 0,
                      0x6a0: 90, 0x670: 1, 0x23c: 60}.get(address - m.stop, 0)
        cpu.reg_write(UC_X86_REG_EAX, result & 0xffffffff)

    def frame(self, elapsed, keys):
        """用 520B50 逐轴积分和 449F70 取整，再由 650930 对本帧原始龙头进行更新。"""
        m = self.m
        self.keys = keys
        self.now += elapsed
        for i in range(2):
            axis = dict(position=self.position[i], velocity=self.velocity[i],
                        acceleration=0, acceleration_remaining_ms=-1)
            self.position[i] = self.physics.advance(dict(axis=axis, elapsed_ms=elapsed), i)['axis']['position']
            v = m.call(0x449f70, 0, bits(self.position[i]))
            self.xyz[i] = struct.unpack('<i', struct.pack('<I', v))[0]
        m.call(0x650930, self.head)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        assert m.read(self.head + 0x8ec) == self.body + len(self.parts) * 4
        assert self.parts[-1][0] == (21043 if len(self.parts) == self.static[9] else 21042)
        tail = m.read(self.body + 0x1000 * len(self.parts) + 0x87c)
        return [self.now, *keys, *map(bits, self.position[:2]), m.read(self.head+0x880), tail,
                *self.xyz[:2], *(v for part in self.parts for v in part[1:3])]

    def opacity(self):
        """捕获 AD79D0 实收的 ARGB，未设置动画色时保持原始的 255。"""
        result = []
        for obj in [self.head, *self.born]:
            self.alpha = 255
            self.m.call(0x64f6d0 if obj == self.head else 0x64f7d0, obj, 0, 0, 0, 0)
            result.append(self.alpha)
        return result

    def timeout(self, entered, elapsed):
        """执行 6EBD2D..6EBDC6，保留状态 60 的技能读取、+1E28 时钟选择和 +2A0 请求条件。"""
        self.states.clear()
        self.state_start, self.now = entered, entered + elapsed
        m = self.m
        m.cpu.reg_write(UC_X86_REG_EBX, self.actor)
        m.cpu.reg_write(UC_X86_REG_EDI, 0)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
        m.cpu.emu_start(0x6ebd2d, 0x6ebdc6, count=1000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x6ebdc6
        return self.states.copy()


def fading():
    """直行越过 4A6CE0 的距离上限，逐帧记录每一节的透明度和整套对象注销时刻。"""
    dragon = Dragon(Archive.open(ROOT/'dnf-client/Script.pvf'), 1)
    rows = []
    for _ in range(140):
        dragon.frame(20, [4, 4])
        if dragon.now >= 2060:
            rows.append([dragon.now, len(dragon.removed), *dragon.opacity()])
        if dragon.removed:
            break
    assert dragon.removed == [dragon.head, *dragon.born]
    return rows


def evidence():
    """左右起手和两套帧率下，实际通过水平、斜行、纵向及反向转向。"""
    pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
    traces = []
    for right, deltas in [(1, [20]), (0, [11, 17, 33, 19, 26, 16, 21])]:
        dragon = Dragon(pvf, right)
        rows = []
        for i in range(115):
            direction = [(4, 4), (4, 2), (1-right, 2), (1-right, 3), (right, 3), (right, 4)][i // 20]
            rows.append(dragon.frame(deltas[i % len(deltas)], direction))
        traces.append(rows)
    return traces


class DragonFrames(unittest.TestCase):
    """固定 PE 与 Script.pvf 对实际逐帧序列的回归。"""

    def test_follow(self):
        """原版时钟、首帧、转向、创建、取整、分节延迟与回收后插值均应重现。"""
        self.assertEqual(evidence(), json.loads(REPORT.read_text(encoding="utf-8")))

    def test_fade(self):
        """确认 650C23 的距离分支、各自的对象时钟及 650D0E、650D4D 的注销。"""
        self.assertEqual(fading(), json.loads(FADE.read_text(encoding="utf-8")))

    def test_state_clock(self):
        """角色入场一分钟后发动，零时刻及临界点前一毫秒不得向角色排队站立。"""
        dragon = Dragon(Archive.open(ROOT/'dnf-client/Script.pvf'), 1)
        end = dragon.level[3] + 1000
        for entered in [0, 60000]:
            for elapsed in [0, 40, end - 1, end, end + 1]:
                self.assertEqual(dragon.timeout(entered, elapsed), [(dragon.actor, 0)] if elapsed >= end else [])


if __name__ == "__main__":
    unittest.main()
