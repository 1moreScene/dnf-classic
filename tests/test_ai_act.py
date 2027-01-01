"""在本地 60Citris 原映像上核对目的地、按键名称和冷却边界。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
from test_monster_control import OriginalMaster


class AICharacter(unittest.TestCase):
    """只提供已经解析的名称表、实例和时钟，保留原比较及取值指令。"""

    def test_destination(self):
        """执行 546520 和 547660，目标两侧与横坐标相同的情况均验证落点。"""
        u = OriginalMaster()
        actor, target, ai = u.obj, 0x2020000, 0x2060000
        u.write(ai, actor)
        u.write(ai + 0x2d0, target)
        u.write(ai + 0x224, 120)
        u.write(target, u.table, 400, 93, 45)
        # 隔离位置、宽度、异常状态的虚表读取，保留目的地分派和距离计算。
        for i, (slot, code) in enumerate(((0x98, '8b4104c3'), (0x9c, '8b4108c3'),
                                          (0x1a0, '8d4104c3'), (0x434, '31c0c20400'))):
            address = 0x2070000 + 32 * i
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(code))
        for mode, x, expected in ((0, 200, 378), (0, 400, 422), (0, 500, 422),
                                  (1, 200, 280), (1, 400, 520), (1, 500, 520)):
            u.write(actor + 4, x)
            u.call(0x546520, ai, mode)
            self.assertEqual(u.call(0x547660, ai) & 255, 1)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)
            self.assertEqual((u.read(ai + 0x440), u.read(ai + 0x444)), (expected, 93))

        # 5477CF…547843 首次进入模式 11 时基准距离已经生效，后续两轴独立加减扰动。
        u.write(ai + 0x228, 80, 20, 30, 10)
        u.call(0x546520, ai, 11)
        for x, dx, dy, signs, expected in (
                (500, 0, 0, 0x0101, (480,113)), (200, 0, 0, 0x0101, (320,113)),
                (500, 7, 3, 0x0100, (473,116)), (200, 7, 3, 0x0001, (313,110))):
            u.write(actor + 4, x)
            u.write(ai + 0x450, dx, dy, signs)
            self.assertEqual(u.call(0x547660, ai) & 255, 1)
            self.assertEqual((u.read(ai + 0x440), u.read(ai + 0x444)), expected)

    def test_evade_destination(self):
        """54786C 与 Rust 用相同的错行目标、左右边界和连续转向，检查落点及方向记忆。"""
        u = OriginalMaster()
        actor, target, ai = u.obj, 0x2020000, 0x2060000
        u.write(ai, actor)
        u.write(ai + 0x2d0, target)
        u.write(actor + 4, 500, 240)
        u.write(target, u.table, 900, 315, 0x111)
        u.write(u.table + 0x434, u.stop + 0x20)
        u.cpu.mem_write(u.stop + 0x20, bytes.fromhex('31c0c20400'))
        probe = u.stop + 0x30
        u.write(u.table + 0xb8, probe)
        u.cpu.mem_write(probe, bytes.fromhex('c20c00'))

        def movable(cpu, address, size, user):
            """只隔离 +B8 地图查询，左右界为可通行区间，保留选边和落点计算。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual((u.read(sp + 8), u.read(sp + 12)), (240, 0))
            cpu.reg_write(UC_X86_REG_EAX, int(left <= u.read(sp + 4) < right))

        u.cpu.hook_add(UC_HOOK_CODE, movable, begin=probe, end=probe)
        for dx, left, right, expected, direction in (
                (401, 0, 1120, 500, 0), (-401, 0, 1120, 500, 0),
                (400, 0, 1120, 100, 0), (-400, 0, 1120, 900, 0), (0, 0, 1120, 900, 0),
                (200, 481, 1120, 500, 0), (199, 481, 1120, 900, 2),
                (401, 0, 1120, 500, 2), (200, 101, 1120, 900, 2),
                (200, 100, 1120, 900, 0), (200, 0, 1120, 100, 0),
                (-200, 0, 520, 500, 0), (-199, 0, 520, 100, 1),
                (-200, 0, 900, 100, 1), (-200, 0, 901, 100, 0),
                (-200, 0, 1120, 900, 0), (199, 481, 520, 900, 2)):
            u.write(ai + 0x428, 0)
            u.write(target + 4, 500 + dx)
            u.call(0x546520, ai, 2)
            self.assertEqual(u.call(0x547660, ai) & 255, 1)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)
            self.assertEqual(tuple(u.read(ai + k) for k in (0x440, 0x444, 0x3f4, 0x428)),
                             (expected, 240, direction, int(expected != 500)), (dx, left, right))
        # 54773D 无目标返回失败，区别于仍有目标但横距超出 400 时成功取得自身坐标。
        u.write(ai + 0x2d0, 0)
        self.assertEqual(u.call(0x547660, ai) & 255, 0)
        self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)

    def test_key_cooltime(self):
        """542D70 仅在实例、时间戳和持续时间均有效时检查无符号到期点。"""
        u = OriginalMaster()
        for owner, start, duration, now, expected in (
                (0, 1, 30, 10, 0), (u.obj, 0, 30, 10, 0),
                (u.obj, 12, 0, 10, 0), (u.obj, 10, 30, 39, 1),
                (u.obj, 10, 30, 40, 0), (u.obj, 10, 30, -1, 0)):
            u.write(u.manager + 0x40, owner)
            u.write(u.manager + 0x54, duration, start)
            u.write(u.obj + 0x50, now)
            self.assertEqual(u.call(0x542d70, u.manager) & 255, expected)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)

    def test_key_name(self):
        """89A300 顺序查找 UTF-16 名称，重复取首项，大小写和长度都须一致。"""
        u = OriginalMaster()
        table, key = 0x2060000, 0x2061000
        names = ('Move', '1', 'MOVE', 'Move')
        u.write(u.manager + 4, table, table + 28 * len(names))
        for i, name in enumerate(names):
            row = table + 28 * i
            u.cpu.mem_write(row + 4, (name + '\0').encode('utf-16le'))
            u.write(row + 20, len(name), 7)
        for name, expected in (('Move', 0), ('1', 1), ('MOVE', 2),
                               ('move', -1), ('Mov', -1), ('Move2', -1)):
            u.cpu.mem_write(key, (name + '\0').encode('utf-16le'))
            self.assertEqual(u.call(0x89a300, 0, key, u.manager), expected & 0xffffffff)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)

    def test_input_codes(self):
        """执行 53EBF0 的字符串比较和返回值分派，含负数方向键与空输入。"""
        u = OriginalMaster()
        key = u.arr
        codes = {
            '': 0x86, 'left': 0, 'right': 1, 'up': 2, 'down': 3, 'space': 13,
            'current direction': -2, 'opposite direction': -3, 'combo attack': -4,
            'target current direction': -5, 'target opposite direction': -6,
            'target current direction x': -7, 'target opposite direction x': -8,
            'target current direction y': -9, 'target opposite direction y': -10,
        }
        codes.update((c, 0x37 + ord(c) - ord('a')) for c in 'acdfghsxz')
        codes.update((str(i), 0x2d + i) for i in range(1, 7))
        for name, expected in codes.items():
            if len(name) > 7:
                u.write(key + 4, key + 128)
            u.cpu.mem_write(key + (4 if len(name) <= 7 else 128), (name + '\0').encode('utf-16le'))
            u.write(key + 20, len(name), max(len(name), 7))
            self.assertEqual(u.call(0x53ebf0, u.obj, key), expected & 0xffffffff, name)

    def test_input_check(self):
        """543450 读取下一条记录的状态检查类型，6 和 11 的允许范围不同。"""
        u = OriginalMaster()
        stream, record = 0x2060000, 0x2061000
        u.write(stream + 8, record, record + 0x70)
        u.write(stream + 0x40, u.obj)
        u.write(u.table + 0x23c, 0x2070000)
        u.cpu.mem_write(0x2070000, bytes.fromhex('8b4104c3'))
        for check, states in ((1, {0, 6, 11}), (2, {0, 11})):
            u.write(record + 0x30, check)
            for state in range(15):
                u.write(u.obj + 4, state)
                self.assertEqual(u.call(0x543450, stream, 0) & 255, int(state in states))

    def test_input_time(self):
        """5436DB 使用严格大于到期值的无符号比较，末条时间到后清空当前记录。"""
        u = OriginalMaster()
        stream, record = 0x2060000, 0x2061000
        u.write(stream, 0xd26f78)
        u.write(stream + 8, record, record + 0x70)
        u.write(record + 4, 1, 300)
        u.write(record + 0x68, 100)
        for now in (399, 400, 401):
            u.write(stream + 0x14, record, 0, now)
            u.call(0x5436a0, stream)
            self.assertEqual(u.read(stream + 0x14), record if now <= 400 else 0)
