"""隔离执行 Citris 60 的 AA80D0，记录奖励窗口提交的图、文字、声音和选牌请求。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP,
                               UC_X86_REG_ESP, UC_X86_REG_FPCW)

from reference_game_windows_exe import OriginalGameWindows


class RewardChest(unittest.TestCase):
    """保留阶段切换、向量删除和浮点插值，替换外部时钟、资源、绘图及网络接口。"""

    def setUp(self):
        """按 AA7470 的结果布置两个领主、五个精英和四列双排卡牌。"""
        m = self.m = OriginalGameWindows()
        m.cpu.reg_write(UC_X86_REG_FPCW, 0x27F)
        w = self.window = m.manager
        m.write(w + 4, 2)
        m.write(w + 0x19C, 4)
        m.cpu.mem_write(w + 0x3B9, b"\x01")
        self.roster(0xD0, 900, 2)
        self.roster(0xE0, 1000, 5)
        viewport, table, self.label = 0x2020000, 0x2020100, 0x2020200
        m.write(0x116A524, viewport)
        m.write(viewport, table)
        # AA754D 切换阶段后设置父控件可见，控件与视口在测试中共用返回桩。
        m.write(w + 0x40, viewport)
        m.write(table + 0x10, self.label + 4)
        m.write(table + 0x4C, self.label + 4, self.label + 8, self.label)
        self.start, self.sounds, self.commands = {}, [], []
        self.blend = 0
        # 只清理相应 thiscall 形参。图集查询以帧号作返回句柄，独立头像使用上面的序号。
        for address, pop in ((0xBC3B90, 0), (0xBC3C70, 0), (0xBC3BF0, 8),
                             (0xBB1B10, 4), (0xBAC6E0, 4), (0xBCBBE0, 36), (0xBCBC60, 40),
                             (0xBA9E40, 0), (0xBA9EB0, 0), (0x4498C0, 0),
                             (self.label, 16), (self.label + 4, 4), (self.label + 8, 0),
                             (0xB3CA20, 4), (0xB3DB10, 0)):
            m.cpu.mem_write(address, struct.pack("<BH", 0xC2, pop))
            m.cpu.hook_add(UC_HOOK_CODE, self.capture, begin=address, end=address)

    def roster(self, offset, first, count):
        """按 52DB40 的 40 字节布局写入头像和短名称，用同一序号核对二者随队列移动。"""
        base = self.window + offset * 16
        end = base + count * 40
        self.m.write(self.window + offset, 0, base, end, end)
        for i in range(count):
            self.m.write(base + i * 40, 0, 0, first + i, 0, first + i, 0, 0, 0, 1, 7)

    def capture(self, cpu, address, size, data):
        """从实际调用栈取参数，窗口总时钟和阶段时钟分别按各自的重启时刻读数。"""
        m = self.m
        sp = cpu.reg_read(UC_X86_REG_ESP) + 4
        receiver = cpu.reg_read(UC_X86_REG_ECX)
        if address == 0xBC3BF0:
            self.start[receiver] = self.now
        elif address == 0xBC3B90:
            cpu.reg_write(UC_X86_REG_EAX, self.now - self.start.get(receiver, 0))
        elif address == 0xBAC6E0:
            cpu.reg_write(UC_X86_REG_EAX, m.read(sp))
        elif address in (0xBA9E40, 0xBA9EB0):
            self.blend = m.read(sp) if address == 0xBA9E40 else 0
        elif address in (0xBCBBE0, 0xBCBC60):
            x, y, frame, sx, sy, angle, color, cx, cy = struct.unpack("<iiIfffIff", cpu.mem_read(sp, 36))
            self.images.append((frame, x, y, color >> 24, self.blend))
            if address == 0xBCBC60:
                self.transforms.append((frame, round(sx, 4), round(sy, 4), angle, cx, cy))
        elif address == self.label:
            x, y, color, name = struct.unpack("<iiII", cpu.mem_read(sp, 16))
            self.names.append((m.read(name), x, y, color >> 24))
        elif address == 0x4498C0:
            tag = bytes(cpu.mem_read(m.read(sp), 48)).decode("utf-16le").split("\0")[0]
            self.sounds.append((self.now, tag))
        elif address == 0xB3CA20:
            self.commands.append((self.now, m.read(sp)))

    def draw(self, ms):
        """调用一次原绘制与状态更新，保留后续帧要读取的窗口字段。"""
        self.now = ms
        self.images, self.names, self.transforms = [], [], []
        self.m.call(0xAA80D0, self.window, self.m.read(self.window + 0x40))
        self.assertEqual(self.m.cpu.reg_read(UC_X86_REG_EIP), self.m.stop)
        self.assertEqual(self.blend, 0)
        return self.m.read(self.window + 4)

    def test_champions(self):
        """首行飞入时名称与头像透明度相同，后续行减速上移，第五个精英在删除首项后出现。"""
        self.assertEqual(self.draw(400), 2)
        self.assertEqual(self.names, [(901, 133, 140, 127), (1000, 133, 184, 127),
                                     (1001, 133, 215, 127), (1002, 133, 246, 127), (1003, 133, 277, 127)])
        self.assertEqual(self.draw(800), 3)
        for t, frame in ((0, 50), (8, 50), (9, 51), (16, 51), (17, 52), (24, 52)):
            self.draw(800 + t)
            self.assertIn((frame, 0, 0, 220, 2), self.images)
        self.draw(825)
        self.draw(875)
        self.assertIn((1000, 180, 177, 142, 0), self.images)
        self.assertIn((1001, 105, 186, 255, 0), self.images)
        self.assertIn((1000, 208, 184, 142), self.names)
        self.assertIn((0, 0, 0, 127, 0), self.images)
        self.assertEqual(self.draw(925), 3)
        self.assertEqual(self.sounds, [(825, "REWARD_BOX_SET"), (925, "REWARD_ICON_OFF")])
        self.draw(926)
        self.assertEqual([name for name, *_ in self.names], [901, 1001, 1002, 1003, 1004])
        for t in (925, 1050, 1175, 1300):
            self.draw(t + 25)
            self.draw(t + 125)
        self.assertEqual(self.m.read(self.window + 4), 4)
        self.assertEqual(self.sounds[-1], (1425, "REWARD_BOX_GLITTER"))
        self.draw(1425 + 900)
        self.assertIn((0, 0, 0, 127, 0), self.images)
        self.assertIn((1, 0, 0, 127, 2), self.images)
        self.assertIn((2, 0, 0, 100, 2), self.images)
        self.assertIn((12, 0, 0, 127, 0), self.images)

    def test_seal_limit(self):
        """AA725F 限制印记数量，超过十一行时仍要等全部头像移走才进入发光阶段。"""
        self.roster(0xE0, 1000, 12)
        self.draw(800)
        for i in range(12):
            self.assertEqual(self.draw(825 + i * 125), 3)
            self.assertEqual(self.names[1][0], 1000 + i)
            self.assertEqual(self.draw(925 + i * 125), 3 if i < 11 else 4)
        self.assertEqual(self.m.read(self.window + 0xF0), 11)
        tags = [tag for _, tag in self.sounds]
        self.assertEqual(tags.count("REWARD_BOX_SET"), 11)
        self.assertEqual(tags.count("REWARD_ICON_OFF"), 12)

    def test_glitter_and_deal(self):
        """空精英队列直接发光，核对光圈中心、双排分牌延迟和第 73 号请求只发一次。"""
        self.roster(0xE0, 1000, 0)
        self.assertEqual(self.draw(800), 3)
        self.assertEqual(self.draw(801), 4)
        self.draw(801 + 1200)
        self.assertEqual(self.transforms, [(58, 0.652, 0.652, 4.0, 202.0, 202.0)])
        self.assertIn((58, 175, 20, 111, 2), self.images)
        self.assertIn((53, 0, 0, 85, 0), self.images)
        self.assertIn((54, 0, 0, 170, 2), self.images)
        self.assertIn((55, 0, 0, 133, 2), self.images)
        self.assertEqual(self.draw(2601), 5)
        self.assertEqual([img[3] for img in self.images if img[0] == 58], [91, 191])
        self.assertEqual(self.sounds, [(801, "REWARD_BOX_GLITTER"), (2601, "REWARD_DIVIDE")])
        self.draw(2601 + 600)
        self.assertIn((45, 121, 103, 127, 0), self.images)
        self.assertIn((124, 218, 356, 21, 0), self.images)
        self.draw(4300)
        self.assertFalse(self.commands)
        self.draw(4301)
        self.assertEqual([img[1] for img in self.images if img[0] == 124], [4, 162, 320, 478])
        self.assertEqual(self.draw(4400), 5)
        self.assertEqual(self.commands, [(4301, 73)])


if __name__ == "__main__":
    unittest.main()
