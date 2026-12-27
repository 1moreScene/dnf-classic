"""隔离运行 Citris 60 的连击归属、计数和计时结束指令，验证离屏客户的实时评分。"""
import struct
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills
from viewport import check_frame


class OriginalCombo(OriginalSkills):
    """外部对象虚表提供身份、Z 和状态，保留原分支和两套计数器。"""

    def __init__(self):
        """复用固定哈希映像，隔离时钟、音频、目标类型转换和绘制设备。"""
        super().__init__()
        self.hud = self.allocate(0x900)
        self.target = self.allocate(0x2400)
        self.write_i(self.target, self.table)
        self.write_i(self.actor + 0xd4, self.vector)
        self.write_i(self.vector + 0x114, self.hud)
        self.write_i(0x10dc134, self.actor)
        self.protect(self.actor + 0x250, 0)
        self.protect(self.actor + 0x23c, 0)
        self.write_i(self.actor + 0x234, 0x3f800000)
        self.submissions = []
        self.resets = []
        for table, offset, body in [
                (self.actor_table, 0x1b0, 'c20400'),
                (self.actor_table, 0x2bc, '8b4104 c3'),
                (self.actor_table, 0x118, 'c21000'),
                (self.actor_table, 0x44, 'b80b000000 c3'),
                (self.table, 0x2c, 'b801000000 c20400'),
                (self.table, 0x32c, '8b442404 8b5108 8910 8b4104 c20800'),
                (self.table, 0xa0, '8b410c c3'), (self.table, 0x23c, '8b4110 c3')]:
            addr = self.allocate(32)
            self.cpu.mem_write(addr, bytes.fromhex(body))
            self.write_i(table + offset, addr)
        for address, body in {
                0xc5ba03: '8b442404 c3', 0xb8e410: 'c21000', 0xbc3c70: 'c3',
                0xbc3bf0: 'c20800', 0xb2c480: '31c0 c20400', 0x54de80: 'c20800',
                0x4498c0: 'c3', 0xb2eb90: 'c3', 0x52cbf0: 'c20c00',
                0xbb1b10: 'c20400', 0xbac6e0: 'c20400', 0xbcbaf0: 'c20c00',
                0xbb6d10: 'c21000'}.items():
            self.cpu.mem_write(address, bytes.fromhex(body))
        for address in (0xbc3bf0, 0x52cbf0, 0x4f952d):
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=address, end=address)
        for offset, ms in [(0x160, 1500), (0x190, 1500), (0x1c8, 3000), (0x1f8, 3000)]:
            self.protect(self.hud + offset, ms)

    def observe(self, cpu, address, size, data):
        """记录定时器和 52CBF0 的实际参数，在拒绝分支退出。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x4f952d:
            cpu.emu_stop()
        elif address == 0x52cbf0:
            self.submissions.append(struct.unpack('<iii', cpu.mem_read(sp + 4, 12)))
        else:
            self.resets.append(self.read_i(sp + 4))

    def contact(self, *, own=True, z=0, state=4, stuck=False, response=0, percent=100, mode=0):
        """进入攻击方 +268 的公共计数门，返回普通与空中计数。"""
        self.write_i(self.actor + 4, self.actor if own else self.target)
        for offset, value in [(4, response), (8, percent), (12, z), (16, state), (0x22dc, mode)]:
            self.write_i(self.target + offset, value)
        bp = 0x200e000
        self.cpu.reg_write(UC_X86_REG_EBP, bp)
        self.cpu.reg_write(UC_X86_REG_ESP, bp - 32)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.mem_write(bp + 8, struct.pack('<III', self.target, self.vector, int(stuck)))
        self.cpu.emu_start(0x4f93a2, 0x4f94c8, count=10000)
        return struct.unpack('<ii', self.cpu.mem_read(self.hud + 0x130, 8))

    def tick(self, age):
        """在相同时间采样两组原计时器，执行至连击显示结束。"""
        from unicorn.x86_const import UC_X86_REG_ECX
        self.write_i(0x20c7020, age)
        self.cpu.reg_write(UC_X86_REG_ECX, self.hud)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
        self.cpu.emu_start(0x54d7b0, 0x54da13, count=10000)
        return struct.unpack('<ii', self.cpu.mem_read(self.hud + 0x198, 8))


class DungeonScore(unittest.TestCase):
    """以原始指令确认来源和显示边界。"""

    def test_ownership(self):
        """执行角色、两级召唤和被动物件的原 +2BC，分别核对控制者和创建者。"""
        from unicorn.x86_const import UC_X86_REG_EDI
        m = OriginalCombo()
        hero, other, mob, child, obj = [m.allocate(0x3000) for _ in range(5)]
        for unit, table in [(hero, 0xdf1044), (other, 0xdf1844), (mob, 0xdf41b4),
                            (child, 0xdf48a4), (obj, 0xd56f7c)]:
            m.write_i(unit, table)

        def owner(unit):
            """直接调虚表，保留原 7AE9D0 的递归及空来源出口。"""
            return m.call(m.read_i(m.read_i(unit) + 0x2bc), [], unit)

        self.assertEqual(owner(hero), hero)
        self.assertEqual(owner(mob), 0)
        m.write_i(mob + 0x2924, hero)
        m.write_i(child + 0x2924, mob)
        self.assertEqual(owner(child), hero)
        m.cpu.reg_write(UC_X86_REG_ESI, child)
        m.cpu.reg_write(UC_X86_REG_EDI, obj)
        m.cpu.emu_start(0x4aa389, 0x4aa399, count=100)
        self.assertEqual(owner(obj), hero)
        m.write_i(mob + 0x2924, other)
        self.assertEqual(owner(child), other)
        self.assertEqual(owner(obj), hero)

    def test_sources(self):
        """攻击归属、空中状态、防御和 STUCK 分别影响计数及续时。"""
        m = OriginalCombo()
        for args in [dict(own=False), dict(response=3), dict(response=2, percent=0), dict(mode=22)]:
            self.assertEqual(m.contact(**args), (0, 0))
        self.assertEqual(m.resets, [])
        self.assertEqual(m.contact(z=1, state=3), (1, 0))
        self.assertEqual(m.contact(stuck=True), (1, 0))
        self.assertEqual(m.resets, [1500, 1500])
        self.assertEqual(m.contact(response=2, percent=1, z=1), (2, 1))
        self.assertEqual(m.resets[-4:], [1500, 3000, 1500, 3000])
        for _ in range(3):
            m.contact()
        self.assertEqual(m.tick(1499), (5, 0))
        self.assertEqual(m.submissions, [])
        self.assertEqual(m.tick(1500), (5, 0))
        self.assertEqual(m.submissions, [(5, 0, 11), (1, 2, 11)])
        self.assertEqual(m.tick(3000), (0, 0))

    def test_attack_fields(self):
        """确认三项攻击字段独立放行，空中 STUCK 仅重置普通计时。"""
        m = OriginalCombo()
        m.write_i(m.actor + 0x234, 0)
        self.assertEqual(m.contact(), (0, 0))
        m.protect(m.actor + 0x250, 1)
        self.assertEqual(m.contact(), (1, 0))
        m.protect(m.actor + 0x250, 0)
        m.protect(m.actor + 0x23c, 1)
        self.assertEqual(m.contact(z=1), (2, 1))
        m.resets.clear()
        self.assertEqual(m.contact(z=1, stuck=True), (2, 1))
        self.assertEqual(m.resets, [1500])

    def test_first_air(self):
        """首次空中命中可单独显示，地面不足五次不提交。"""
        m = OriginalCombo()
        self.assertEqual(m.contact(z=10), (1, 1))
        self.assertEqual(m.tick(1500), (0, 1))
        self.assertEqual(m.submissions, [(1, 2, 11)])

class LiveScore(unittest.TestCase):
    """通过正式登录与按键流驱动洛兰，不向客户端注入命中或分数。"""
    import test_dungeon_battle as battle
    base = battle.DungeonBattle
    setUp, tearDown = base.setUp, base.tearDown
    start, stop, peer, create = base.start, base.stop, base.peer, base.create

    def test_combat(self):
        """复用洛兰寻路，采集连击中及超时后的 HUD。"""
        self.base.play(self, 1, recovery_only=True)

    def fight(self, client, index, **kwargs):
        """按实际命中等待连击出现，然后松键直至结算。"""
        import json
        from reference_physics_exe import ROOT
        folder = ROOT / 'artifacts/dungeon'
        folder.mkdir(exist_ok=True, parents=True)

        captured = False
        submitted = None
        best = 0

        class Captured(Exception):
            """已取到所需样本，结束寻路。"""

        def frame(step):
            """读回正式角色帧，同步采集图片与评分状态。"""
            client.stdin.write(json.dumps(step) + '\n')
            client.stdin.flush()
            return json.loads(client.stdout.readline())

        def drive(step):
            """使用已有战斗输入，首次达到两击后保留显示及结束样本。"""
            nonlocal captured, submitted, best
            current = frame(step)
            best = max(best, current['combo'][0])
            if current['battle']['clear']:
                if submitted is None:
                    submitted = current['play_result']
                    self.assertEqual(current['live_score'], submitted)
                self.assertEqual(current['play_result'], submitted)
                if current['battle']['reward']:
                    self.assertTrue(captured)
                    self.assertGreaterEqual(best, 5)
                    self.assertGreater(submitted['style'], 0)
                    self.assertGreater(submitted['technic'], 0)
                    raise Captured()
            if not captured and current['combo'][0] >= 2:
                captured = True
                released = {k: False for k in step['keys']}
                for _ in range(10):
                    current = frame(dict(ms=32, keys=released))
                live = frame(dict(ms=32, keys=released, screenshot=str(self.root / 'combo.png')))
                self.assertGreaterEqual(live['combo'][0], 2)
                for _ in range(49):
                    ended = frame(dict(ms=32, keys=released))
                self.assertEqual(ended['combo'], [0, 0])
                self.assertGreaterEqual(ended['live_score']['style'], live['live_score']['style'])
                current = frame(dict(ms=1600, keys=released, screenshot=str(self.root / 'live-score.png')))
                for name in ('combo.png', 'live-score.png'):
                    check_frame(self.root / name)
                    (folder / name).write_bytes((self.root / name).read_bytes())
            return current

        with self.assertRaises(Captured):
            self.base.fight(self, client, index, pair=drive)
