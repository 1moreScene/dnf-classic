"""第一、第二脊椎章鱼派生类。隔离运行 Citris-60 指令，另行回放客户端战斗。"""
import hashlib
import json
import subprocess
import unittest

from test_monster_slot_evidence import ROOT, Constructors, dispatch
from test_temple_starfish import starfish
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP


class SpineStarfish(unittest.TestCase):
    """使用原始虚表，替换地图、计时器和可控随机输入。"""

    def test_factory(self):
        """原始工厂和最终派生类，额外核对同类召唤模板。"""
        image = Constructors()
        for q in (253, 60100):
            self.assertEqual(dispatch(image, q),
                             ['CNStarFishDevourer', '7b9680', 'e1fdf4', '82faa0', '830bf0', '830c80'])
        self.assertEqual(dispatch(image, 251),
                         ['CNStarFishKing', '7b9710', 'e204fc', '830510', '830e30', '82cd70'])

    def test_counter(self):
        """82E4C0 判定 STUCK 和 7% 标志后再调用 82E330。"""
        m, obj, _, calls, stub = starfish()
        vt = 0xE204FC
        m.write(obj, vt)
        stub(0x82E330, 3)
        for stuck, roll, expected in ((0, 6, 1), (0, 7, 0), (1, 6, 0)):
            m.write(0x2060000, roll)
            m.write(obj+0x3074, 0)
            m.call(m.read(vt+0x274), obj, 0x2020000, 0, stuck)
            self.assertEqual(m.read(obj+0x3074) & 255, expected)
            self.assertEqual(calls[-1], (0x82E330, 0x2020000, 0, stuck))

    def test_counter_ownership(self):
        """8310A9 仅控制席请求槽 7，831103 两个分支都清掉本轮受击标志。"""
        for controller in (0, 1):
            m, obj, _, calls, stub = starfish()
            vt = 0xE204FC
            m.write(obj, vt)
            m.write(obj+0x3074, 1)
            request = m.read(vt+0x2A0)
            stub(0x4A8E70, 0, controller)
            stub(0x407070, 1)
            stub(request, 5)
            m.cpu.reg_write(UC_X86_REG_ESI, obj)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack-256)
            m.cpu.emu_start(0x8310A9, 0x83110A, count=100)
            self.assertEqual(m.read(obj+0x3074) & 255, 0)
            self.assertEqual([c[1] for c in calls if c[0] == request], [8] if controller else [])
            if controller:
                self.assertEqual(m.read(m.stack+0x14), 7)

    def test_reflection(self):
        """82D330 按槽区分主动作三、第 5 号附加动作和跳跃附加动作二。"""
        m, obj, vt, calls, stub = starfish()
        stub(0x4A8E70, 0, 1)
        m.cpu.mem_write(m.read(vt+0x100), bytes.fromhex('a1 08000602 c3'))
        stub(m.read(vt+0x3AC), 1, 0x2070004)
        stub(m.read(vt+0x3B0), 1, 0x2070000)
        for slot, main, index, expected in ((1, False, 2, 1), (3, True, 3, 1), (3, False, 3, 0),
                                             (5, False, 5, 1), (5, True, 5, 0), (6, False, 6, 1)):
            calls.clear()
            m.write(0x2060000, 29, 1, 0x2070004 if main else 0x2070000)
            m.write(0x2030018, 0)
            m.write(obj+0x1E20, 8)
            m.write(obj+0x20DC, slot)
            self.assertEqual(m.call(m.read(vt+0x6E8), obj, 0x2020000)&255, expected)
            self.assertIn((m.read(vt+(0x3AC if slot == 3 else 0x3B0)), index), calls)

    def test_devourer_intercept(self):
        """82FF50 发送命中者身份，允许第三只教徒拦截，不能用 19 的原始目标代替 17。"""
        m, obj, _, calls, stub = starfish()
        vt, target, other = 0xE1FDF4, 0x2020000, 0xE2131C
        m.write(obj, vt)
        m.write(obj+0x1E20, 8)
        m.write(obj+0x20DC, 2)
        m.write(obj+0x3040, 0x2050000)
        m.write(target, other)
        m.write(target+0x1D8, 260)
        m.cpu.mem_write(0xC5BA03, bytes.fromhex("8b442404 c3"))
        stub(0x4A8E70, 0, 1)
        stub(0x507FA0, 3)
        stub(0x557BF0)
        stub(m.read(other+0x30C), 2, 1)
        stub(m.read(other+0x23C))
        stub(m.read(other+0x40), 0, 0x211)
        stub(m.read(other+0x44), 0, 10002)
        stub(m.read(other+0xC4), 1)
        stub(m.read(vt+0xCC), 0, 1)
        request = m.read(vt+0x2A0)
        stub(request, 5)
        m.cpu.mem_write(0x407070, bytes.fromhex('8b442404 8b00 a3 08000602 c20400'))
        for stuck in (0, 1):
            calls.clear()
            m.call(m.read(vt+0x268), obj, target, 0, stuck)
            self.assertEqual([c[1] for c in calls if c[0] == request], [] if stuck else [17])
            self.assertEqual(m.read(0x2060008), 10002)

    def test_ink_authority(self):
        """82F82E 检查施放者，+428 第四参为零时 4BFA08 仍检查受体。"""
        m, obj, _, calls, stub = starfish()
        stub(0x4A8E70, 0, 0)
        stub(0xBC3B90)
        m.call(0x82F810, obj)
        self.assertEqual(calls, [(0x4A8E70,)])
        self.assertEqual(bytes(m.cpu.mem_read(0x82F9EB, 2)), b'\x6a\x00')
        for vt in (0xDF1844, 0xE204FC):
            calls.clear()
            self.assertEqual(m.read(vt+0x428), 0x4BF9E0)
            m.write(obj, vt)
            m.call(m.read(vt+0x428), obj, 0, 5, 0, 0, 10000, 0, 0)
            self.assertEqual(calls, [(0x4A8E70,)])

    def test_channel_threshold(self):
        """8307A8 的 idiv 在乘 100 之前执行，999/1000 也会请求槽八。"""
        m, obj, _, calls, stub = starfish()
        vt = 0xE204FC
        m.write(obj, vt)
        stub(0x82FAA0)
        stub(0x4A8E70, 0, 1)
        stub(m.read(vt+0x244), 0, 1000)
        m.cpu.mem_write(m.read(vt+0x240), bytes.fromhex('a1 04000602 c3'))
        stub(m.read(vt+0x1D8), 1, 30)
        request = m.read(vt+0x2A0)
        stub(request, 5)
        m.cpu.mem_write(0x407070, bytes.fromhex('8b442404 8b00 a3 08000602 c20400'))
        stub(0x557BF0)
        for hp, stage, cast in ((1000, 2, False), (999, 2, True), (999, 4, True), (1, 5, False)):
            calls.clear()
            m.write(obj+0x1E20, 0)
            m.write(obj+0x3080, stage, 0)
            m.write(0x2060004, hp, 0)
            m.call(m.read(vt+0x194), obj)
            self.assertEqual(m.read(obj+0x3080), stage + cast)
            self.assertEqual([c[1] for c in calls if c[0] == request], [8] if cast else [])
            self.assertEqual(m.read(0x2060008), 8 if cast else 0)

    def test_devourer(self):
        """8303B0 同时检查生命边界、已追踪对象和已成功吞噬位。"""
        m, obj, _, calls, stub = starfish()
        vt = 0xE1FDF4
        m.write(obj, vt)
        stub(0x4A8E70, 0, 1)
        stub(m.read(vt+0x244), 0, 1000)
        m.cpu.mem_write(m.read(vt+0x240), bytes.fromhex('a1 04000602 c3'))
        stub(0x82EA90, 0, 0)
        for hp, prey, done, scan in ((301,0,0,False),(300,0,0,True),(299,1,0,False),(10,0,1,False)):
            calls.clear()
            m.write(0x2060004,hp)
            m.write(obj+0x3040,prey)
            m.write(obj+0x3028,done)
            m.call(0x8303B0,obj)
            self.assertEqual((0x82EA90,) in calls,scan)

    def test_devoured_report(self):
        """50BA74 读取教徒 +2604。第四项取整时还未累加第三项最后一次随机数。"""
        m, obj, _, _, stub = starfish()
        stub(0x4BF400, 0, 55)
        m.cpu.mem_write(0x7A6D60, bytes.fromhex('a1 00000602 c3'))
        m.cpu.mem_write(0xBD3C60, b'\xc3')
        m.cpu.mem_write(0xB3CB00, bytes.fromhex('c2 0800'))
        writes, draws = [], []

        def observe(cpu, pc, size, user):
            """只隔离 BD3C60 与频道写入，保留原分支、虚调用和有符号除法。"""
            if pc == 0xBD3C60:
                cpu.reg_write(UC_X86_REG_EAX, draws.pop(0))
            else:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual(m.read(sp+8), 4)
                writes.append(m.read(m.read(sp+4)))

        for pc in (0xBD3C60, 0xB3CB00):
            m.cpu.hook_add(UC_HOOK_CODE, observe, begin=pc, end=pc)
        for vt in (0xE2131C, 0xE2213C):
            self.assertEqual(m.read(vt+0x244), 0x7A6D60)
            self.assertEqual(m.read(vt+0x5E0), 0x7AE9C0)
            m.write(obj, vt)
            m.write(obj+0x25BC, 23)
            for marked, hp, rolls, expected in (
                (0, 50, [201], [56, 23]),
                (1, 50, [10000, 399], [249, 1]),
                (1, 558, [41, 18467], [666, 1]),
                (1, 559, [41, 18467], [667, 2]),
            ):
                writes.clear()
                draws[:] = rolls
                m.write(obj+0x2604, marked)
                m.write(0x2060000, hp)
                m.cpu.reg_write(UC_X86_REG_ESI, obj)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack-256)
                m.cpu.emu_start(0x50BA59, 0x50BAF4, count=160)
                self.assertEqual((writes, draws), (expected, []))

    def test_land_roll_selection(self):
        """普通地滚用第 5 槽，目标宽 20 深 12。0、1、6 的第二列仍参加抽取，7、8 只走派生入口。"""
        from test_spine_spirits import SpineSelector, Archive, load_sources
        pvf = Archive.open(load_sources()['client']/'Script.pvf')
        u = SpineSelector(pvf, 251, ('starfish/starfishking', 0xE204FC, 0x830510, 0x830E30, 0x82CD70))
        self.assertEqual(u.select(999, 165, 55), ([0, 1, 5, 6], [(8, [5])]))
        for facing in (False, True):
            for dx in (-205, 205):
                for dy in (-83, 83):
                    self.assertEqual(u.candidates(dx, dy, 999, facing), [0, 5])
                    self.assertEqual(u.candidates(dx, dy, 1000, facing), [])
                self.assertEqual(u.candidates(dx, 84, 999, facing), [0])
            self.assertEqual(u.candidates(206, 55, 999, facing), [0])

    def test_king_roll(self):
        """82E180 使用移动速度与浮点纵向比例，同时切换运动与面向。"""
        m, obj, _, calls, stub = starfish()
        vt = 0xE204FC
        m.write(obj, vt)
        stub(m.read(vt+0x368), 1, 0x2070000)
        stub(0x4C94B0, 0, 600)
        move, turn = m.read(vt+0x4B0), m.read(vt+0x4C4)
        stub(move, 6)
        stub(turn, 3)
        stub(m.read(vt+0xC8), 1)
        stub(m.read(vt+0xC4), 1)
        for roll, x, y in ((0,1,3), (1,0,2)):
            m.write(0x2060000, roll)
            calls.clear()
            m.call(0x82E180,obj)
            self.assertIn((move,0,600,600,0,0,0), calls)
            self.assertIn((move,1,209,209,0,0,0), calls)
            self.assertIn((turn,x,y,0), calls)
            self.assertIn((m.read(vt+0xC4),x), calls)

    def test_king_children(self):
        """82DF70 检查 16h 的模板、来源、原坐标、发射方式与 UID。"""
        m, obj, _, calls, stub = starfish()
        vt = 0xE204FC
        m.write(obj, vt)
        stub(0x4A8E70, 0, 1)
        for slot,value in [(0x98,300),(0x9C,250),(0xA0,30),(0xCC,1),(0x1D0,100),(0x60,0x2070000)]:
            stub(m.read(vt+slot),0,value)
        stub(m.read(vt+0xB8),3,1)
        stub(0x51E7F0,0,2222)
        send=m.read(vt+0x2DC)
        stub(send,16)
        for roll,index in enumerate([250,252,253]):
            m.write(0x2060000, roll)
            calls.clear()
            m.call(0x82DF70,obj,1,1,0xffffffff,37)
            packet, = [c for c in calls if c[0]==send]
            self.assertEqual(packet[1:9],(index,100,37,280+roll,240+roll,40,1,1))
            self.assertEqual(packet[10:],(8,2222,0,0,0,0,0))

    def test_devourer_roll_and_prey(self):
        """82D010 的高度下限及严格毫秒边界，82D1C0 的四种吞噬对象。"""
        m, obj, _, calls, stub = starfish()
        vt = 0xE1FDF4
        m.write(obj,vt)
        stub(0x4A8E70,0,1)
        m.cpu.mem_write(m.read(vt+0xA0), bytes.fromhex('a1 04000602 c3'))
        m.cpu.mem_write(0xBC3B90, bytes.fromhex('a1 00000602 c3'))
        stub(m.read(vt+0x47C),0,0x2070000)
        stub(m.read(vt+0x98),0,300)
        stub(m.read(vt+0x9C),0,250)
        position, state=m.read(vt+0x8C),m.read(vt+0x2A0)
        stub(position,3)
        stub(state,5)
        for elapsed,z in ((999,29),(1000,30),(1001,31)):
            calls.clear()
            m.write(0x2060000, elapsed,z)
            m.call(0x82D010,obj)
            self.assertEqual((position,300,250,30) in calls,z<30)
            self.assertEqual((state,0,0,0,0,0) in calls,elapsed>1000)
        for q in (250,260,261,262,263,264,55008,60102):
            m.write(0x20201D8, q)
            self.assertEqual(m.call(0x82D1C0,obj,0x2020000)&255,q in (260,263,264,55008))

    def test_original_resources(self):
        """原图和原循环音必须都已重打包，逐个核对安装包摘要。"""
        root = ROOT / 'dnf-client'
        images, sounds = (json.loads((root / name).read_text()) for name in
                          ('dungeon-starfish-resources.json', 'starfish-audio.json'))
        self.assertIn('sprite/monster/starfish/inkeffect.img', images['image_candidates'])
        self.assertIn('MOVING_ATTACK_LOOP', sounds['roots'])
        self.assertIn('sounds/effect/moving_attack.wav',
                      [q for p in sounds['packages'] for q in p['entries']])
        for pack in images['packages'] + sounds['packages']:
            self.assertEqual(hashlib.sha256((root / (pack.get('path') or pack['output'])).read_bytes()).hexdigest(),
                             pack['sha256'])

    def test_runtime(self):
        """真实 MAP、MOB、ANI、ATK、墨汁和控制端回放，保留神殿与罗特斯回归。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', '--',
                        'spine_starfish', 'temple_starfish', 'monster_salvo_starfish'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
