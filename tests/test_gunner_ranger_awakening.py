"""枪神两项觉醒。仅以项目固定 SHA-256 的 Citris-60 客户端执行原始机器指令。"""
import hashlib
import json
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import ROOT, OriginalGameWindows
from gunner_skill_resources import Archive


class GunnerAwakening(unittest.TestCase):
    """虚表只返回输入的技能等级、武器、攻击阶段和 HP，选列、浮点和条件转移都在原映像执行。"""

    def setUp(self):
        """在离线映像建立角色与弹体，安装可观察的退出点，大地址不会进入客户端其它业务。"""
        self.m = m = OriginalGameWindows()
        self.actor, self.bullet = m.manager + 0x1000, m.manager + 0x7000
        for o in (self.actor, self.bullet):
            m.write(o, m.manager)
        for slot, code in ((0x670, '8b4104c20400'), (0x23c, '8b4108c3'),
                           (0x4dc, '8b410cc3'), (0x244, '8b4110c3')):
            stub = m.stop + slot
            m.write(m.manager + slot, stub)
            m.cpu.mem_write(stub, bytes.fromhex(code))
        for address in (0x679AA9, 0x6797BC):
            m.cpu.hook_add(UC_HOOK_CODE, self.stop, begin=address, end=address)

    @staticmethod
    def stop(cpu, address, size, user):
        """无匹配和未触发的原跳转出口。"""
        cpu.emu_stop()

    def column(self, skill, level=1, weapon=0, state=27, last=False):
        """直跑 67997F，保留武器门、末发与 47、5 的优先关系及 72 列。"""
        m = self.m
        m.write(self.actor + 4, level, state, last)
        m.write(self.bullet + 0x880, weapon, 0, skill)
        m.write(m.stack + 8, 0)
        for reg, v in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EDI, self.bullet),
                       (UC_X86_REG_EBX, skill), (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80)):
            m.cpu.reg_write(reg, v)
        m.cpu.emu_start(0x67997F, 0x679A2D, count=100)
        self.assertIn(m.cpu.reg_read(UC_X86_REG_EIP), (0x679AA9, 0x679A2D))
        return m.read(m.stack + 8)

    def test_columns(self):
        """各攻击都核对手炮、不学被动及普通末发三类门。反击本体的第 4 列不在弹体分支。"""
        for skill, column in ((47, 2), (6, 3), (5, 5), (9, 6), (64, 7), (72, 8)):
            self.assertEqual(self.column(skill), column)
            self.assertEqual(self.column(skill, level=0), 0)
            self.assertEqual(self.column(skill, weapon=3), 0)
        for skill, column in ((47, 2), (5, 5), (0, 1)):
            self.assertEqual(self.column(skill, state=8, last=True), column)
        self.assertEqual(self.column(0, state=8), 0)
        self.assertEqual(self.column(15), 0)

    def triggered(self, rate, base, hp, draw):
        """679650 到 67969A 原样执行两次单精度写回。在 93F9D0 边界只提供已抽好的整数。"""
        m = self.m
        m.cpu.mem_write(0x93F9D0, bytes.fromhex('a1') + struct.pack('<I', m.manager + 0x800) + bytes.fromhex('c20800'))
        m.write(m.manager + 0x800, draw)
        m.write(self.actor + 16, hp)
        m.cpu.mem_write(m.stack + 8, struct.pack('<fi', rate, base))
        for reg, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80), (UC_X86_REG_EDI, self.actor)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(0x679650, 0x6796A0, count=100)
        end = m.cpu.reg_read(UC_X86_REG_EIP)
        self.assertIn(end, (0x6796A0, 0x6797BC))
        return end == 0x6796A0

    def test_threshold(self):
        """严格大于。阈值刚好等于抽样值时不触发，目标最大 HP 翻倍后阈值减半。"""
        for hp in (4096, 8192, 16384):
            threshold = 4096 * 2500 // hp
            self.assertTrue(self.triggered(.25, 4096, hp, threshold - 1))
            self.assertFalse(self.triggered(.25, 4096, hp, threshold))
        self.assertTrue(self.triggered(.25, 50000, 100, 9999))

    def test_desperado_bullet(self):
        """6776B0…677A6A 读取四个外部数值，保持选列、已有 ATK 叠加与单精度运算。"""
        m = self.m
        m.write(m.manager + 0x6A0, m.stop + 0xD40)
        for address, code in ((m.stop + 0xD40, '8bc1c20400'), (0x4D9B00, '8b4424048b448120c21400'),
                              (0x562570, '8b4424048b448150c20800'), (0x40FF90, '8b4424048b000101c20400'),
                              (0x404540, '8b4424048b008901c20400'), (0x402180, '8b01c3'),
                              (0x438B60, 'd901c3')):
            m.cpu.mem_write(address, bytes.fromhex(code))
        for aerial, expected in ((False, 653), (True, 355)):
            for a, b, h in ((200, 300, 678), (75, 125, 512)):
                m.write(self.actor + 0x20, 653, 0, 0, 0, 355)
                m.write(self.actor + 0x50, a, b, 0, 0, 0, h)
                m.write(self.bullet + 0x244, 39)
                m.write(self.bullet + 0x3B4, 41)
                m.cpu.mem_write(self.bullet + 0x3BC, struct.pack('<f', 1.25))
                m.write(self.bullet + 0x8E4, aerial)
                for reg, value in ((UC_X86_REG_ESI, self.bullet), (UC_X86_REG_EDI, self.actor),
                                   (UC_X86_REG_EAX, 64), (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80)):
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x6776B0, 0x677A6A, count=180)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x677A6A)
                self.assertEqual(m.read(self.bullet + 0x244), 39 + expected - 100)
                self.assertEqual(m.read(self.bullet + 0x3B4), 41 * a // 100)
                self.assertEqual(struct.unpack('<f', m.cpu.mem_read(self.bullet + 0x374, 4))[0], h)
                self.assertAlmostEqual(struct.unpack('<f', m.cpu.mem_read(self.bullet + 0x3BC, 4))[0],
                                       1.25 * b * .01, places=6)

    def test_desperado_lift(self):
        """70A5DB 用不同 S6 和受体高度执行最小浮空判定，边界 30 不会被当作速度符号位。"""
        m = self.m
        m.write(m.manager + 0xA0, m.stop + 0x820)
        m.cpu.mem_write(m.stop + 0x820, bytes.fromhex('8b4104c3'))
        for height, z, expected in ((231, 20, 211), (333, 20, 313), (231, 201, 30), (231, 250, 30)):
            m.write(self.actor + 4, z)
            for reg, value in ((UC_X86_REG_EDI, self.actor), (UC_X86_REG_EAX, height),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x70A5DB, 0x70A60D, count=40)
            self.assertEqual(m.read(m.stack + 8), expected)

    def test_current_skill(self):
        """703D10 只比较同一 +3414 字段，不由当前状态号 27 区分 15 和 64。"""
        m = self.m
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for current in (-1, 15, 64):
            m.write(self.actor + 0x3414, current)
            for query in (15, 64):
                self.assertEqual(m.call(0x703D10, self.actor, query), int(current == query))

    def test_boss_checked(self):
        """548E00 写回相机指针，435152 的 127 结果通过 422D80 改变 70768E 和 6FF2D0 两个判断。"""
        m = self.m
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
        m.write(self.actor + 0x3414, 64)
        camera, scene = m.manager + 0xA000, m.manager + 0xB000
        m.call(0x548E00, camera, scene)
        self.assertEqual(m.read(scene + 0x114), camera)
        m.write(self.actor + 0xD4, scene)
        m.cpu.hook_add(UC_HOOK_CODE, self.stop, begin=0x7077EA, end=0x7077EA)
        for last in (False, True):
            if last:
                m.cpu.reg_write(UC_X86_REG_ESI, camera)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.emu_start(0x435152, 0x43515B, count=20)
            self.assertEqual(m.read(camera + 0xE0), int(last))
            self.assertEqual(m.call(0x6FF2D0, self.actor) & 255, int(not last))
            m.cpu.reg_write(UC_X86_REG_EBX, self.actor)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x70768E, 0x7076C7, count=40)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x7077EA if last else 0x7076C7)

    def test_death_state(self):
        """709B20 的受体选择器。运行怪物虚表中的 +408、+400、+5C8、+39C 和 +3C4。"""
        m, v = self.m, 0xDF48A4
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for slot in (0x2C, 0x400, 0x408, 0x5C8, 0x39C, 0x3C4, 0x38):
            m.write(m.manager + slot, m.read(v + slot))
        m.write(self.actor + 0xB4, 0x211)
        m.write(0x108BDD8, m.manager + 0xB000)
        m.write(self.actor + 0x1E18, 1)
        for kind, mode, motion, lock, expected in (
            (3, 3, 1, 0, 4), (8, 10, 1, 0, 4), (3, 3, 1, 1, 5),
            (3, 3, 0, 0, 5), (3, 4, 1, 0, 5), (0, 3, 1, 0, 5),
        ):
            m.write(m.manager + 0xB018, mode)
            m.write(self.actor + 0x2268, kind)
            m.write(self.actor + 0x1B08, motion)
            m.write(self.actor + 0x2D3C, lock)
            self.assertEqual(m.call(m.read(v + 0x408), self.actor, 0, 1), expected)

        # 8EE439 解析 MAP 的 [type]，49568D 仅对 [dummy] 地图安置的领主置 +2D3C。
        for map_type, expected in ((0, 0), (1, 0), (2, 1)):
            m.write(self.actor + 0x2D3C, 0)
            m.write(self.bullet + 0x10, map_type)
            m.write(m.stack - 0x18, self.bullet)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, self.actor)
            m.cpu.emu_start(0x49568D, 0x4957C7, count=12)
            self.assertEqual(m.read(self.actor + 0x2D3C), expected)
        m.write(self.actor + 0x2D3C, 0)

        # 7ABDE0 → 503E4C 只在模板编号非零时判断 [last action]。403FD0 读取声明字符串的长度。
        m.write(m.manager + 0xB018, 3)
        m.write(self.actor + 0x2268, 3)
        m.write(self.actor + 0x1B08, 1)
        for template, last, expected in ((0, "act", 4), (1, "", 4), (1, "act", 5)):
            m.write(self.actor + 0x2D68, template)
            m.write(self.actor + 0x238C + 0x14, len(last), 7)
            m.cpu.mem_write(self.actor + 0x238C + 4, (last + "\0").encode("utf-16-le"))
            self.assertEqual(m.call(m.read(v + 0x408), self.actor, 0, 1), expected)

    def test_recipient_flags(self):
        """4A5CA0 真实位掩码和 470BD0 类别向量。0x111、0x211 都通过 64 的生物门，66 还要查类别。"""
        m, holder = self.m, self.bullet + 0x100
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for slot in (0x2C, 0x400, 0x408):
            m.write(m.manager + slot, m.read(0xDF48A4 + slot))
        m.write(self.actor + 0x1E18, 1)
        # 4BAEAE 的角色分支先于 +5C8，特殊地图位不得影响它。
        m.write(self.actor + 0x2D3C, 1)
        m.write(self.actor + 0xB4, 0x111)
        self.assertEqual(m.call(0x4BAE80, self.actor, 0, 1), 4)
        m.write(m.stack + 0x18, self.actor)
        m.cpu.hook_add(UC_HOOK_CODE, self.stop, begin=0x6765D0, end=0x6765D0)
        for flags, categories, deadly in ((0x111, [0, 18], False), (0x111, [0], True),
                                         (0x211, [18, 0], False), (0x211, [0], True), (0x21, [0], False)):
            m.write(self.actor + 0xB4, flags)
            m.write(self.actor + 0x1F8, holder, holder + 4 * len(categories))
            m.write(holder, *categories)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x80)
            m.cpu.emu_start(0x679619, 0x67963E, count=150)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x67963E if deadly else 0x6797BC)
            m.cpu.reg_write(UC_X86_REG_EBX, self.actor)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x80)
            m.cpu.emu_start(0x676588, 0x6765A3, count=150)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x6765D0 if flags == 0x21 else 0x6765A3)

    def test_desperado_interval(self):
        """重放一级左轮地面连按至上限、空中不连按。执行原 71DC1C、71E690、B2FAA0 和 05 转段。"""
        from gunner_skill_resources import character_paths, parse
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")

        def values(path, tag):
            """只取原声明中首组连续数值，数值终点为下个标签。"""
            body = pvf.read(path).decode("latin1")
            return [int(n) for n in body.split("[" + tag + "]", 1)[1].split("[", 1)[0].split()]

        chr_path = "character/gunner/gunner.chr"
        skill = "skill/gunner/desperado.skl"
        static = values(skill, "static data")
        table = values(skill, "level info")
        level = table[1:1 + table[0]]
        base, = values(chr_path, "attack speed")
        speed = base * values("etc/gunnerdefaultguninfo.etc", "integer")[6] // 100
        m = self.m
        m.cpu.mem_write(0xBC3B90, bytes.fromhex("8b01c3"))
        m.write(self.actor + 0xD8, self.bullet)
        timer = self.actor + 0x3860
        for address in (0x722CCB, 0x723AED, 0x723A03):
            m.cpu.hook_add(UC_HOOK_CODE, self.stop, begin=address, end=address)

        def execute(start, end):
            """时钟、技能栏与武器值来自外部，保留加速积分、计数、比较和向量操作。"""
            for reg, val in ((UC_X86_REG_EBX, 0), (UC_X86_REG_ESI, self.actor),
                             (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x800)):
                m.cpu.reg_write(reg, val)
            m.cpu.emu_start(start, end, count=2000)
            return m.cpu.reg_read(UC_X86_REG_EIP)

        total = 1
        shots = []
        for stage in (0, 1, 3):
            air = stage == 3
            path, = character_paths(pvf, chr_path, 'etc motion', [53 + min(stage, 2)])
            body = parse(pvf.read(path))
            delays = [par['value']['value'] for frame in body['frames']
                      for par in frame['parameters'] if par['tag'] == '[DELAY]']
            duration = sum(d * 1000 // base for d in delays)
            total += (duration + 19) // 20 * 20
            m.write(self.actor + 0x38A0, stage)
            m.write(self.actor + 0x3854, speed, 0, 0)
            m.call(0xB2FA40, timer, static[2], level[6 if air else 2], 0, 1)
            m.call(0xB2FA60, timer)
            begin, halt = (0x71E690, 0x71E6F5) if air else (0x71DC1C, 0x71DC81)
            check, issue, wait = (0x723A61, 0x723ABB, 0x723AED) if air else (0x722C64, 0x722CB3, 0x722CCB)
            for t in range(20, 30001, 20):
                m.write(self.actor + 0x1E28, t)
                self.assertEqual(execute(begin, halt), halt)
                if m.cpu.reg_read(UC_X86_REG_EAX) & 255:
                    shots.append(total + t)
                    if m.read(timer + 16) == 4 and not air:
                        # 708955 接收已经达到连按上限的 1A。只调整当前计时器，不复位。
                        m.write(self.actor + 0x3854, speed * static[4] // 100)
                        m.call(0xB2FA40, timer, static[2], level[3], 0, 1)
                at = execute(check, issue)
                if at == wait:
                    self.assertLess(m.read(timer + 16), m.read(timer + 4))
                    continue
                self.assertEqual(at, issue)
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual(m.read(sp), 33)
                self.assertEqual(m.read(m.read(m.read(sp + 4) + 4)), stage + 1)
                self.assertEqual(m.read(timer + 16), level[6 if air else 3])
                total += t
                break
            else:
                self.fail("发射未进入收招")
        self.assertEqual(len(shots), level[3] * 2 + level[6])
        self.assertLess(shots[-2], 16001)
        self.assertGreater(shots[-1], 16001)
        # 7237F5 检查主体结束。阶段 3 不因主动画每圈结束换段，阶段 4 无目标才回到状态零。
        m.write(self.bullet + 0x168, 0x20)
        self.assertEqual(execute(0x7237F5, 0x723915), 0x723A03)
        m.write(self.actor + 0x38A0, 4)
        self.assertEqual(execute(0x7237F5, 0x723915), 0x723915)
        self.assertEqual(m.read(m.cpu.reg_read(UC_X86_REG_ESP)), 0)

    def test_actor_hold_queue(self):
        """70770C 与 709D00 执行原向量写入。停在 +2A0 调用指令核对状态、参数和优先级。"""
        m = self.m
        for begin, end, state, args in ((0x70770C, 0x707757, 9, [0, 0, 1]),
                                         (0x709D00, 0x709D6D, 4, [4, 0, 0, 300, 100])):
            for reg, val in ((UC_X86_REG_EAX, 4), (UC_X86_REG_ESI, self.actor), (UC_X86_REG_EDI, 0),
                             (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80)):
                m.cpu.reg_write(reg, val)
            m.cpu.emu_start(begin, end, count=8000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), self.actor)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(m.read(sp), state)
            vector = m.read(sp + 4)
            self.assertEqual([m.read(i) for i in range(m.read(vector + 4), m.read(vector + 8), 4)], args)
            self.assertEqual([m.read(sp + n) for n in (8, 12, 16)], [3, 0, 0])

    def test_weapon_texture(self):
        """711224 的两个栈参数依次由 EQU 向量和 AD8030 消费，5D1B40 不复制锚点。"""
        m = self.m
        m.write(m.manager + 0x154, m.stop + 0x880)
        m.cpu.mem_write(m.stop + 0x880, bytes.fromhex("8bc1c3"))
        layers, body, frames = m.manager + 0xA000, m.manager + 0xB000, m.manager + 0xC000
        m.write(self.actor + 4, layers, layers + 2 * 0x8C)
        m.write(layers + 4, body)
        m.write(body + 0x60, frames, frames + 15 * 0x8C)
        for i in range(15):
            m.write(frames + i * 0x8C, 90 + i, 199 + i, 2, 3)
        m.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x711224, 0x71123F, count=200)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), m.stack)
        frame = m.cpu.reg_read(UC_X86_REG_EAX)
        self.assertEqual(frame, frames + 12 * 0x8C)
        m.write(self.bullet + 0x74, body)
        m.write(frames, 0, 0, -283, -298)
        m.cpu.reg_write(UC_X86_REG_ECX, self.bullet)
        m.write(m.stack, m.stop, m.read(frame), 0, 0)
        m.cpu.emu_start(0x5D1B40, 0x5D1B61, count=100)
        self.assertEqual(struct.unpack('<4i', m.cpu.mem_read(frames, 16)), (102, 0, -283, -298))

    def test_gun_motion(self):
        """执行 5D1E80、5D1C30。只固定抽样值、帧时间、角色坐标、时钟和向量写入的存储。"""
        m = self.m
        m.cpu.mem_write(0x92B830, bytes.fromhex('b80d000000c3'))
        m.cpu.mem_write(0xAD6F00, bytes.fromhex('6b44240464c20400'))
        m.cpu.mem_write(0x5D2F90, bytes.fromhex('c20400'))
        m.write(m.manager + 0x94, m.stop + 0x700)
        m.cpu.mem_write(m.stop + 0x700, bytes.fromhex('31c0c20400'))
        m.write(self.bullet + 4, self.actor)

        def append(cpu, address, size, user):
            """测试映像预留六个固定缓冲，多数标准库操作仍留给 5D1C30 原指令执行。"""
            p = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            vector = cpu.reg_read(UC_X86_REG_ECX)
            index = (vector - self.bullet - 0x90) // 16
            pos = m.manager + 0xD000 + index * 0x100
            cursor = m.read(vector + 8) or pos
            m.cpu.mem_write(cursor, bytes(m.cpu.mem_read(p, 36)))
            m.write(vector + 4, pos, cursor + 36, pos + 256)

        m.cpu.mem_write(0xBC3B90, b'\xa1' + struct.pack('<I', m.manager + 0x700) + b'\xc3')

        def sample(elapsed, index):
            """只设置 BC3B90 的经过毫秒。返回 +F0 开始的实际缓存值。"""
            m.write(m.manager + 0x700, elapsed)
            m.call(0x5D1C30, self.bullet)
            return struct.unpack('<8iBB', m.cpu.mem_read(self.bullet + 0xF0 + 36 * index, 34))

        m.cpu.hook_add(UC_HOOK_CODE, append, begin=0x5D2F90, end=0x5D2F90)
        m.call(0x5D1E80, self.bullet, 0, 0, 77)
        self.assertEqual(m.read(self.bullet + 0x78), 163)
        self.assertEqual(sample(99, 0)[1], 0)
        self.assertEqual(sample(266, 0)[1:5], (255, 35, 0, 113))
        self.assertEqual(sample(600, 0)[1:5], (255, 47, -2, 0))
        self.assertEqual(sample(800, 0)[1], 0)
        self.assertEqual(sample(800, 2)[1:5], (127, 30, 0, 374))
        m.call(0x5D1E80, self.bullet, 1, 0, 77)
        self.assertEqual(m.read(self.bullet + 0x78), 526)
        self.assertEqual(sample(0, 3)[1:5], (255, -74, 0, 480))
        self.assertEqual(sample(100, 0)[9], 1)
        self.assertEqual(sample(300, 3)[1], 0)
        m.call(0x5D1E80, self.bullet, 2, 0, 77)
        self.assertEqual(sample(999, 2)[1:5], (255, 80, 0, 310))
        self.assertEqual(sample(999, 3)[1:5], (255, 40, 0, 310))
        self.assertEqual(sample(1300, 2)[1], 0)

    def test_display_contact(self):
        """703A50…703B16 运行一次场景扫描，监看 +2F4 开关、+248 的执行位以及两个成功回调。"""
        m = self.m
        owner, head, node = m.manager + 0xA000, m.manager + 0xB000, m.manager + 0xC000
        victim, source = self.actor, self.bullet
        m.write(owner + 8, head)
        m.write(head, node)
        m.write(node, head, head, source)
        m.write(self.actor + 0x3878, owner + 16, owner + 20)
        m.write(owner + 16, victim)
        visits = []

        def watch(cpu, address, size, user):
            """参数从原调用栈读取，交集成功与否由外部几何指定。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            visits.append((address, cpu.reg_read(UC_X86_REG_ECX), m.read(stack + 4), m.read(stack + 8), m.read(victim + 0x49D) & 255))

        callbacks = {0x2F4: 0x7A7030, 0x248: m.stop + 0x800, 0x1B0: m.stop + 0x840, 0x324: m.stop + 0x880}
        for slot, pc in callbacks.items():
            m.write(m.manager + slot, pc)
            m.cpu.hook_add(UC_HOOK_CODE, watch, begin=pc, end=pc)
        m.cpu.mem_write(callbacks[0x1B0], bytes.fromhex("c20400"))
        m.cpu.mem_write(callbacks[0x324], bytes.fromhex("c20800"))
        m.cpu.mem_write(callbacks[0x248], bytes.fromhex("8b4104c20c00"))
        for ok in (0, 1):
            visits.clear()
            m.write(source + 4, ok)
            m.write(m.stack - 0x1C, owner)
            for reg, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBX, owner), (UC_X86_REG_ECX, 0),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x703A50, 0x703B16, count=250)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x703B16)
            slots = [0x2F4, 0x248] + ([0x1B0, 0x324] if ok else []) + [0x2F4]
            self.assertEqual([v[0] for v in visits], [callbacks[i] for i in slots])
            self.assertEqual(visits[1][1:], (source, victim, 0, 1))
            if ok:
                self.assertEqual(visits[2][1:3], (source, victim))
                self.assertEqual(visits[3][1:3], (victim, source))
            self.assertEqual(m.read(victim + 0x49D) & 255, 0)

    def test_shake(self):
        """703B47…703C26。只提供 SD 两项和受体时钟，保留 92B830、BC7400 与 4A6A60。"""
        m = self.m
        m.cpu.mem_write(0xBC3B90, bytes.fromhex("8b01c3"))
        m.write(self.actor + 0x3878, m.manager + 0xE000)
        m.write(m.manager + 0xE000, self.bullet)
        for term, radius, rows in (
            (10, 0, [(0, (0, 0)), (40, (0, 0))]),
            (40, 12, [(0, (2, 0)), (40, (4, 2)), (105, (2, 5))]),
            (23, 31, [(21, (5, 0)), (23, (12, 6)), (105, (-2, 2)), (800, (10, -7))]),
        ):
            m.write(0xFE80B0, radius, term)
            for elapsed, expected in rows:
                m.write(self.bullet + 0x50, elapsed)
                for reg, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EDI, 0),
                                   (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80)):
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x703B47, 0x703C26, count=500)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x703C26)
                self.assertEqual(struct.unpack("<ii", m.cpu.mem_read(self.bullet + 0x1C0, 8)), expected)

    def test_resources(self):
        """校验清单所列 SKL、CHR、ATK 与 ANI 实际字节，防止更换资源后沿用旧的取数结论。"""
        client = ROOT / 'dnf-client'
        archive = Archive.open(client / 'Script.pvf')
        manifest = json.loads((client / 'gunner-ranger-awakening-resources.json').read_text())
        paths = {e['path']: e['sha256'] for e in manifest['scripts']}
        self.assertIn('data/skill/gunner.sd', paths)
        self.assertIn('skill/gunner/desperado.skl', paths)
        self.assertIn('skill/gunner/suddendeath.skl', paths)
        audio = json.loads((client / 'gunner-ranger-awakening-audio.json').read_text())
        for package in manifest['packages'] + audio['packages']:
            path = package.get('path') or package['output']
            self.assertEqual(hashlib.sha256((client / path).read_bytes()).hexdigest(), package['sha256'], path)
        for path, digest in paths.items():
            self.assertEqual(hashlib.sha256(archive.read(path)).hexdigest(), digest, path)


if __name__ == '__main__':
    unittest.main()
