"""核对根特外围的原版工厂、点燃指令、角色开关和两端对象回放。"""
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP

from test_sky_dragon import scene
from test_antberr import CARGO
from test_monster_slot_evidence import ROOT, Constructors, dispatch, registry, Archive


class GentOuter(unittest.TestCase):
    """使用原始脚本与隔离的 EXE 映像生成预期结果。"""

    def test_factory(self):
        """7C22C0 选择 AI 类，610710 选择物件类及其附加构造参数。"""
        image = Constructors()
        for index in (56713, 61709, 61800, 61801, 61802, 61803):
            self.assertEqual(dispatch(image, index),
                             ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0', '7ad0c0', '7ab4a0'])
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x61a03c)
        for index, site, constructor, args in (
            (30006, 0x616191, 0x6047f0, [30008]),
            (30008, 0x6161cb, 0x604860, [14]),
            (50755, 0x6197bc, 0x60a9f0, [14]),
            (50756, 0x6197bc, 0x60a9f0, [14]),
            (40009, 0x6188d0, 0x5eedc0, [14]),
            (40003, 0x61861a, 0x5ef640, [14, 500, 1, 0]),
            (8176, 0x61861a, 0x5ef640, [14, 500, 1, 0]),
        ):
            image.selected = None
            image.call(0x610710, 0, index, 14)
            self.assertEqual(image.selected, (site, constructor), index)
            sp = image.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual([image.read(sp + i * 4) for i in range(len(args) + 1)],
                             [index, *args])
        for table, name in ((0xd8880c, 'CNKagelBomb'), (0xd88ba4, 'CNKagelBombSub'),
                            (0xda17a4, 'CNBentinckExplosiveOil'), (0xd52734, 'CNEarthFire'),
                            (0xd50344, 'CNFireExplosion')):
            descriptor = image.read(image.read(table - 4) + 12)
            self.assertEqual(image.cpu.mem_read(descriptor + 8, 64).split(b'\0')[0],
                             f'.?AV{name}@@'.encode())
        for table, offsets in (
            (0xda17a4, {0x168: 0x6b7f90, 0x190: 0x6b82a0, 0x194: 0x6b82e0,
                        0x274: 0x6b7fc0, 0x32c: 0x6b83a0, 0x390: 0x6b8480}),
            (0xd8880c, {0x194: 0x6cb7f0, 0x268: 0x6cb750, 0x274: 0x6cb310, 0x288: 0x6cb5a0}),
            (0xd88ba4, {0x194: 0x6cb990, 0x268: 0x6cb7a0}),
            (0xd52734, {0x194: 0x6b7910}),
        ):
            for slot, entry in offsets.items():
                self.assertEqual(image.read(table + slot), entry)

    def test_oil_creations(self):
        """原 +274 逐次调用 +2CC，分别隔离控制权、随机函数和提交边界。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        objects = registry(pvf, 'passiveobject')
        for index in (50755, 50756):
            script = pvf.read(objects[index])
            data = list(map(int, script.split(b'[int data]')[1].split(b'[/int data]')[0].split()))
            self.assertEqual(data, [2, 5, 500, 14, 14] if index == 50755 else [2, 2, 200, 14, 14])
            m, obj, _, calls, stub = scene()
            vt, params = 0xda17a4, 0x2020000
            m.write(obj, vt)
            m.write(obj + 0x208, params)
            m.write(obj + 0x1d8, index)
            m.write(params, *data)
            create = m.read(vt + 0x2cc)
            stub(create, 13)
            stub(0x4ac520, 3)
            stub(m.read(vt + 0x2f4), 1)
            stub(m.read(vt + 0x170), 1)
            for control, rand in ((0, 0), (1, 0), (1, 3), (1, 239)):
                m.cpu.mem_write(0x4a8e70, b'\xb8' + struct.pack('<I', control) + b'\xc3')
                m.cpu.mem_write(0x92b830, b'\xb8' + struct.pack('<I', rand) + b'\xc3')
                m.cpu.ctl_flush_tb()
                m.call(0x6b8340, obj)
                calls.clear()
                m.call(m.read(vt + 0x274), obj, 0, 0, 0)
                m.call(m.read(vt + 0x274), obj, 0, 0, 0)
                expected = ([(40009, 500)] + [(40003, 14)] * (2 + rand % 4)
                            if index == 50755 else [(8176, 14)] * 2)
                self.assertEqual([c for c in calls if c[0] == create],
                                 [(create, ident, level, 0, 0, (rand % 80 - 40) & 0xffffffff,
                                   (rand % 60 - 30) & 0xffffffff, 0, 4, 0, 0, 0, 0, 0)
                                  for ident, level in expected] if control else [])

    def test_oil_owner_and_finish(self):
        """6B8480 读取实际 +528，6B8303 只检查显示动画结束位，6B7F90 按身份清引用。"""
        m, obj, _, calls, stub = scene()
        vt, master, clip = 0xda17a4, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(obj + 0x528, master)
        m.write(master, 0xdf48a4)
        m.write(master + 0x47c, 72)
        stub(0x401e80)
        m.call(m.read(vt + 0x390), obj)
        self.assertEqual([m.read(obj + field) for field in (0x528, 0x47c, 0x898, 0x89c)],
                         [master, 100, 72, master])
        m.write(obj + 0x87d, 1)
        m.write(obj + 0x880, clip)
        stub(0x4aae90)
        destroy = m.read(vt + 0x170)
        stub(destroy, 1)
        for finished, removed in ((0, 0), (1, 0), (1, 1)):
            m.write(clip + 0x168, finished * 0x20)
            m.write(obj + 0x1bc, removed)
            calls.clear()
            m.call(m.read(vt + 0x194), obj)
            self.assertEqual((destroy, 0) in calls, bool(finished and not removed))
        stub(0x4ada00, 1)
        m.call(m.read(vt + 0x168), obj, master + 4)
        self.assertEqual(m.read(obj + 0x89c), master)
        m.call(m.read(vt + 0x168), obj, master)
        self.assertEqual(m.read(obj + 0x89c), 0)

    def test_followup_arguments(self):
        """实际执行 6B7000 与 6CB520，截取 4FA3A0 的全部十二个参数及顺序。"""
        m, obj, _, calls, stub = scene()
        vt, master = 0xd8880c, 0x2020000
        m.write(obj, vt)
        stub(0x4ada00, 1)
        stub(0x4a8e70, 0, 1)
        destroy = m.read(vt + 0x170)
        stub(destroy, 1)
        for slot, value in ((0x98, 320), (0x9c, 215), (0xa0, 0xfffffff9), (0xcc, 0)):
            stub(m.read(vt + slot), 0, value)
        # 4FA3A0 是调用者清理栈的普通函数。
        stub(0x4fa3a0, 12)
        m.cpu.mem_write(0x4fa3a5, b'\xc3')
        for creator in (master, 0):
            m.write(obj + 0x528, creator)
            for index in (50755, 50756, 30008):
                calls.clear()
                m.write(obj + 0x87c, index, 0)
                if index == 30008:
                    m.call(0x6cb520, obj)
                else:
                    m.call(0x6b7000, obj, obj)
                result = [c for c in calls if c[0] in (destroy, 0x4fa3a0)]
                z = 0xfffffff9 if index == 30008 else 0
                self.assertEqual(result, [(0x4fa3a0, creator or obj, index, 0, 320, 215, z, 0, 0, 0, 0, 0, 0)]
                                 + ([(destroy, 0)] if index == 30008 else []))

    def test_oil_defense(self):
        """6B83A0 通过原 43E3B0 和 472480 读取 ATK 元素集合，仅火属性清零后继续。"""
        m, obj, _, _, _ = scene()
        vt, src, head, node, percent = 0xda17a4, 0x2020000, 0x2030000, 0x2030100, 0x2030200
        m.write(obj, vt)
        m.write(src, 0xd88ba4)
        m.write(src + 0x234 + 0x40, head, 1)
        m.write(head, node, node, node, 0, 0x101)
        for element in range(5):
            m.write(node, head, head, head, element, 1)
            m.write(percent, 100)
            result = m.call(m.read(vt + 0x32c), obj, percent, src)
            self.assertEqual((result, m.read(percent)), (0, 0) if element == 0 else (3, 100))

    def test_bomb_layers(self):
        """6CB8A0 和 6CB8E0 实际写入构造音效，并在地面按 ETC 0、1、2 依次挂接。"""
        for z in (0, 30):
            m, obj, _, calls, stub = scene()
            table, motion = 0xd88ba4, 0x2020000
            m.write(obj, table)
            m.write(obj + 0xf4, motion)
            m.write(motion, 101, 102, 103)
            attach = m.read(table + 0x104)
            stub(attach, 10)
            stub(m.read(table + 0xa0), 0, z)
            stub(0x403410, 2)
            m.call(0x6cb8a0, obj, 30008)
            self.assertEqual(m.read(obj + 0x87c), 30008)
            m.call(0x6cb8e0, obj)
            self.assertEqual([m.cpu.mem_read(c[1], c[2] * 2).decode('utf-16-le')
                              for c in calls if c[0] == 0x403410],
                             ['THROW_BOMB', 'BOMB_EXPLOSION'])
            self.assertEqual([c[1:] for c in calls if c[0] == attach],
                             [(2, 101, 0, 0, 0, 1, 0, 0, 0, 1),
                              (1, 102, 0, 0, 0, 1, 0, 0, 0, 1),
                              (1, 103, 0, 0, 0, 0, 0, 0, 0, 1)] if not z else [])

    def test_bomb_callbacks(self):
        """原 +268 仅对怪物乘伤，6CBB08 仅在结束且拥有控制权时请求注销。"""
        for table in (0xd8880c, 0xd88ba4):
            for monster in (False, True):
                m, obj, _, calls, stub = scene()
                target, predicate = 0x2020000, m.read(0xdf48a4 + 0x2c)
                m.write(obj, table)
                m.write(target, 0xdf48a4)
                stub(predicate, 1, int(monster))
                stub(0x4ae1f0, 1)
                stub(0x4aa6d0, 3)
                m.call(m.read(table + 0x268), obj, target, 0, 0)
                self.assertIn((predicate, 0x211), calls)
                multipliers = [m.read(p[1]) for p in calls if p[0] == 0x4ae1f0]
                self.assertEqual(multipliers, [struct.unpack('<I', struct.pack('<f', .3))[0]]
                                 if monster else [])
                self.assertEqual(calls[-1], (0x4aa6d0, target, 0, 0))
        for control in (0, 1):
            m, obj, _, calls, stub = scene()
            vt, clip = 0xd88ba4, 0x2030000
            m.write(obj, vt)
            m.write(obj + 0x87c, 1, 1)
            stub(0x4aae90)
            stub(0x4a8e70, 0, control)
            stub(m.read(vt + 0x100), 0, clip)
            destroy = m.read(vt + 0x170)
            stub(destroy, 1)
            for finished in (0, 1):
                m.write(clip + 0x168, finished * 0x20)
                calls.clear()
                m.call(m.read(vt + 0x194), obj)
                self.assertEqual((destroy, 0) in calls, bool(control and finished))

    def test_bomb_rebound(self):
        """6CB310 复制原运动块，隔离玩家、地图与发包边界，逐字节核对两侧回击及权限。"""
        for control, player, src_x, rand in ((0, 1, 299, 0), (1, 0, 299, 0),
                                             (1, 1, 300, 19), (1, 1, 301, 20)):
            m, obj, _, calls, stub = scene()
            vt, src, src_vt = 0xd8880c, 0x2020000, 0x2021000
            movement, raw = 0x2030000, 0x2031000
            stream, stream_vt = 0x2040000, 0x2041000
            m.write(obj, vt)
            m.write(src, src_vt)
            m.write(movement + 0x78, movement)
            m.write(movement, src_vt)
            m.write(0x108c6e8, stream)
            m.write(0x114f928, stream)
            m.write(stream, stream_vt)
            original = bytes(range(103))
            m.cpu.mem_write(raw, original)
            for slot, args, value in ((0x2b8, 0, src), (0x1a8, 0, src + 0x234),
                                      (0x2c, 1, player), (0x98, 0, src_x), (0x10, 0, raw)):
                pc = 0x2050000 + slot * 4
                m.write(src_vt + slot, pc)
                stub(pc, args, value)
            for slot, args in ((8, 2), (0x24, 1), (0x20, 1), (0x34, 2), (0x2c, 1), (0x44, 4)):
                pc = 0x2060000 + slot * 4
                m.write(stream_vt + slot, pc)
                stub(pc, args)
            for slot, args, value in ((0x68, 0, 1), (0x4c, 0, movement), (0x98, 0, 300),
                                      (0x9c, 0, 200), (0xa0, 0, 24), (0xb8, 3, 1),
                                      (0x40, 0, 0x301), (0x44, 0, 1)):
                stub(m.read(vt + slot), args, value)
            stub(0x4ac520, 3)
            stub(0x4a8e70, 0, control)
            stub(0x92b830, 0, rand)
            m.call(m.read(vt + 0x274), obj, src, 0, 0)
            blocks = [c for c in calls if c[0] == m.read(stream_vt + 0x34)]
            self.assertEqual(len(blocks), int(control and player))
            if blocks:
                self.assertIn((m.read(stream_vt + 8), 9, 2), calls)
                self.assertIn((m.read(stream_vt + 0x2c), 0), calls)
                _, where, length = blocks[0]
                expected = bytearray(original)
                struct.pack_into('<iii', expected, 0, 300, 200, 25)
                struct.pack_into('<ii', expected, 18, 300, 300)
                struct.pack_into('<ii', expected, 34, 0, 0)
                struct.pack_into('<ii', expected, 76, 0, 45 + rand % 20 if src_x <= 300 else 135 - rand % 20)
                self.assertEqual(m.cpu.mem_read(where, length), expected)

    def test_battle(self):
        """以原始 MAP 摆放行和实际战斗更新验证攻击、换招、延时和两端收包。"""
        subprocess.run(CARGO + ['-p', 'dnf-game',
                        '--lib', 'gent_outer', '--', '--test-threads=1'], cwd=ROOT, check=True)

    def test_pixels(self):
        """原 10065 的普通队列和地面队列共用角色视角、贴图与局部重绘。"""
        subprocess.run(CARGO + ['-p', 'dnf-client',
                        '--lib', 'antberr_gent_outer_pixels'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
