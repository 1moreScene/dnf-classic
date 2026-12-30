"""核对 Citris-60 圣职者的动画来源、4BA080 调用、实际挂接参数及碰撞销毁位。"""
import re
import struct
import unittest

from capstone import CS_ARCH_X86, CS_MODE_32, Cs
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
    UC_X86_REG_ECX, UC_X86_REG_EDX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_ani import parse
from character_resources import load_sources
from exe_disasm import load_pe
from mage_evidence import Archive, registry


class PriestEffects(unittest.TestCase):
    """用原脚本和隔离的 PE32 指令核对三线与共用技能，测试数据不写回游戏档案。"""

    def test_priest_pvf(self):
        """逐项比较 SKL、OBJ 及两个特效目录。已有 ANI 参数和运行时写入分开统计。"""
        source = Archive.open(load_sources()['client'] / 'Script.pvf')
        mounted = Archive.open(ROOT / 'dnf-client/Script.pvf')
        skills = registry(source, 'skill/priestskill.lst')
        objects = [r for r in registry(source, 'passiveobject/passiveobject.lst')
                   if r['path'].startswith('passiveobject/character/priest/')]
        self.assertEqual([r['id'] for r in skills if r['id'] < 169], list(range(1, 103)))
        self.assertEqual([r['id'] for r in objects], list(range(24001, 24035)))
        for row in skills + objects:
            path = row['path']
            self.assertEqual(source.read(path), mounted.read(path), path)
        for prefix, count in [('character/priest/effect/', 452),
                              ('passiveobject/character/priest/', 416)]:
            paths = [p for p in source.by_path if p.startswith(prefix) and p.endswith('.ani')]
            self.assertEqual(len(paths), count)
            for path in paths:
                data = source.read(path)
                self.assertEqual(data, mounted.read(path), path)
                ani = parse(data)
                for params in [ani['global_parameters'], *(f['parameters'] for f in ani['frames'])]:
                    self.assertFalse(any(p['code'] == 24 for p in params), path)

    def test_flip_sites(self):
        """同时查整段 4BA080 与取帧 AD8030 返回后直接写 +54 的指令。"""
        raw, base, sections, _ = load_pe(ROOT / 'raw-exe/DNF.exe')
        _, _, rva, length, pos = next(s for s in sections if s[0].rstrip(b'\0') == b'.text')
        code = raw[pos:pos + length]
        sites = set()
        frames = set()
        writes = set()
        disasm = Cs(CS_ARCH_X86, CS_MODE_32)
        for match in re.finditer(rb'[\xe8\xe9]', code[:-4]):
            i = match.start()
            address = base + rva + i
            target = address + 5 + struct.unpack_from('<i', code, i+1)[0]
            if target == 0x4ba080:
                sites.add(address)
            if target == 0xad8030:
                frames.add(address)
                for pc, _, op, args in disasm.disasm_lite(code[i+5:i+100], address+5):
                    if op in ('call', 'ret'):
                        break
                    if op == 'mov' and args.startswith('dword ptr [eax + 0x54],'):
                        writes.add(pc)
        self.assertEqual(len(sites), 188)
        self.assertEqual(len(frames), 363)
        self.assertEqual(writes, {0x4ba0bb, 0x5dd040, 0x6a1707, 0x6a171e})
        # 每行对应一个连续的职业派发区间，逐项归属见 docs/pvf-script/priest-effects.md。
        areas = [
            (0x5f8100, 0x5f8600, '5F8207 5F83B4 5F83C3 5F83D6 5F83E9 5F83FC 5F840F'),
            (0x69ff00, 0x6b5000, '''
                6A169A 6A16AE 6A16C7 6A16E6 6A172F 6A1743
                6A3904 6A393A 6A3970 6A39A5 6A39DA 6A3A12 6A3A48 6A3A7D 6A3AB2
                6A649C 6A64BF 6A7CD8 6A860B 6ACF66 6AD11C 6AD137 6AD14C 6AD161 6AD176 6AD19A 6AD1CF
                6AE5F4 6AE607 6B03F0 6B0405 6B041F 6B043F 6B045F
                6B440E 6B4423 6B4438 6B444D 6B4462'''),
            (0x756000, 0x77cc00, '''
                757BC0 757BCD 76087F 76091F 76528B 765316 765382 7654CB 765556 7655C2 765B28 765BA9
                76E048 76EFE3 76EFF0 76F9F7 770F53 771611 77161E 7716A1 771732 771827 77191C
                772E20 772E2D 772E3A 772E47 772E54 772E61 772E6E 772E7B 77596C 776163'''),
        ]
        for start, end, expected in areas:
            self.assertEqual({x for x in sites if start <= x < end},
                             {int(x, 16) for x in expected.split()})

    def machine(self, count=10, frames=2):
        """按所需帧数建立动画槽和当前缓存，+78 和 +80 仍执行原版取主体和 ETC 的函数。"""
        m = OriginalGameWindows()
        obj = m.manager
        array = obj + 0x5000
        layers = [obj + 0x6000 + 0x1000*i for i in range(count)]
        m.write(obj, 0xd6b18c)
        m.write(obj + 0xf4, array, array + 4*len(layers))
        m.write(array, *layers)
        for item in layers:
            m.write(item + 0x60, item + 0x400, item + 0x400 + frames*0x8c)
            m.write(item + 0xf8, 1)
        return m, obj, layers

    def execute(self, m, start, end, eax=0, edi=None):
        """只执行指定指令段，检查确实走到预期出口。"""
        for reg, value in [(UC_X86_REG_EAX, eax), (UC_X86_REG_EBX, m.manager),
                           (UC_X86_REG_EDI, m.manager if edi is None else edi),
                           (UC_X86_REG_ESI, m.manager), (UC_X86_REG_EBP, m.stack),
                           (UC_X86_REG_ESP, m.stack - 128)]:
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=5000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)

    def check_frames(self, m, layers, expected):
        """核对原版当前缓存及首尾帧，包含未被覆盖的相邻槽。"""
        for offset in [0xc0, 0x454, 0x454 + 0x8c]:
            self.assertEqual([m.read(p + offset) for p in layers], expected)

    def test_frame_writes(self):
        """原版对两种护盾和天启之珠部分帧直接调用 AD8030，和相邻整段赋值区分。"""
        m, obj, layers = self.machine(58, 8)

        def string(ptr):
            """读原版传给动画构造器的宽字符串。"""
            return bytes(m.cpu.mem_read(ptr, 128)).decode('utf-16-le').split('\0')[0]

        for mode, suffix in enumerate(('DivineLight/Appear.ani', 'HealWind/BuffAppear.ani')):
            m.cpu.reg_write(UC_X86_REG_EDX, mode)
            m.cpu.reg_write(UC_X86_REG_ECX, 0)
            self.execute(m, 0x5dce4c, 0x5dce5d, obj + 0x2000)
            directory = string(m.cpu.reg_read(UC_X86_REG_EDI))
            self.execute(m, 0x5dce78, 0x5dce84, layers[0], m.cpu.reg_read(UC_X86_REG_EDI))
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(string(m.read(sp)), directory)
            self.assertEqual(directory + string(m.read(sp+4)), 'Character/Priest/Effect/Animation/' + suffix)

        m.write(obj + 0x80, layers[0])
        self.execute(m, 0x5dd028, 0x5dd049)
        self.execute(m, 0x6a167f, 0x6a1748)

        def values(slot, count):
            """从原版帧表读取 +54，和整段赋值写入的缓存 +C0 独立检查。"""
            return [m.read(layers[slot] + 0x454 + i*0x8c) for i in range(count)]

        self.assertEqual(values(0, 8), [3, 3, 3, 0, 0, 0, 0, 0])
        self.assertEqual(values(40, 4), [0, 0, 3, 3])
        self.assertEqual([m.read(layers[i]+0xc0) for i in (0, 40)], [0, 0])
        for i in (4, 41, 43, 57):
            self.assertEqual(values(i, 8), [3]*8)
            self.assertEqual(m.read(layers[i]+0xc0), 3)
        archive = Archive.open(load_sources()['client'] / 'Script.pvf')
        for path, slot, count in [
                ('character/priest/effect/animation/divinelight/appear.ani', 0, 8),
                ('character/priest/effect/animation/healwind/buffappear.ani', 0, 8),
                ('passiveobject/character/priest/animation/apocalypse/change1.ani', 40, 4)]:
            frames = parse(archive.read(path))['frames']
            self.assertEqual(len(frames), len(values(slot, count)), path)

    def test_driver(self):
        """跟随插地、追加地面层和回收的原指令，截取 +104 的实参，不模拟翻转函数。"""
        m, obj, layers = self.machine()
        self.execute(m, 0x6b43fe, 0x6b4467)
        self.check_frames(m, layers, [3, 0, 3, 0, 0, 0, 3, 3, 3, 0])
        add = m.read(m.read(obj) + 0x104)
        args = []

        def attach(cpu, addr, size, user):
            """记录层号、动画槽、地面标记和结束卸载位。"""
            esp = cpu.reg_read(UC_X86_REG_ESP)
            args.append((m.read(esp+4), layers.index(m.read(esp+8)),
                         m.read(esp+24), m.read(esp+28)))

        m.cpu.mem_write(add, b'\xc2\x28\x00')
        m.cpu.hook_add(UC_HOOK_CODE, attach, begin=add, end=add)
        for start, end in [(0x6b39af, 0x6b3ac0), (0x6b3511, 0x6b355f), (0x6b3b46, 0x6b3b6d)]:
            self.execute(m, start, end)
        self.assertEqual(args, [(5, 0, 1, 1), (1, 1, 0, 1), (4, 2, 1, 1),
                                (1, 3, 0, 0), (3, 4, 1, 0), (2, 5, 1, 0), (1, 6, 1, 0),
                                (2, 7, 1, 0), (3, 8, 1, 0), (1, 9, 0, 1)])

    def test_job_layers(self):
        """依次运行虎袭、圣光球、星落打、神圣组合拳和圣愈之风的赋值指令。"""
        m, obj, layers = self.machine()
        m.write(obj + 0xec, layers[0])
        self.execute(m, 0x76e03d, 0x76e04d)
        self.execute(m, 0x6a85fd, 0x6a8610)
        m.write(obj + 0x3524, *layers[2:6])
        self.execute(m, 0x76efdb, 0x76eff5)
        self.execute(m, 0x770f46, 0x770f58, layers[6])
        self.assertEqual(m.read(obj + 0x3654), layers[6])
        self.check_frames(m, layers, [2, 3, 1, 0, 0, 3, 3, 0, 0, 0])
        m, obj, layers = self.machine()
        m.write(obj + 0x383c, *layers[:3])
        self.execute(m, 0x771609, 0x771623)
        for slot in range(3, 8):
            m.write(m.stack - 0x28, obj + 0x383c + slot*4)
            start, end = (0x771691, 0x7716a6) if slot < 6 else (0x771722, 0x771737)
            self.execute(m, start, end, layers[slot])
        self.check_frames(m, layers, [3, 3, 0, 3, 3, 3, 3, 3, 0, 0])

    def test_mixed_axes(self):
        """狂乱锤击、苍龙逐日和正义审判在相邻槽使用不同轴向，保留原版跳过的槽。"""
        m, obj, layers = self.machine(7)
        m.write(obj + 0xec, layers[6])
        self.execute(m, 0x5f83ac, 0x5f8414)
        self.check_frames(m, layers, [1, 1, 1, 1, 1, 0, 1])

        m, _, layers = self.machine(34)
        self.execute(m, 0x6a647d, 0x6a64ca)
        self.check_frames(m, layers, [0]*18 + [1]*3 + [3] + [1]*4 + [3]*8)

        m, _, layers = self.machine(63)
        self.execute(m, 0x6ad0fd, 0x6ad1da)
        flips = [0]*63
        for i in (2, 17, 21, 39, 40, 56):
            flips[i] = 1
        for i in (*range(3, 9), 32, 33, *range(41, 45), 57, 58, 60, 61, 62):
            flips[i] = 3
        self.check_frames(m, layers, flips)

    def test_summon_floor(self):
        """玄武、白虎用第五和第六参数固定图像方向并在地面遍绘制，第七参数独立控制卸载。"""
        m, obj, layers = self.machine(27)
        add = m.read(m.read(obj) + 0x104)
        args = []

        def attach(cpu, addr, size, user):
            """取实际 ETC、屏蔽转身、地面遍和结束卸载。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            args.append((layers.index(m.read(sp+8)), m.read(sp+20), m.read(sp+24), m.read(sp+28)))

        m.cpu.mem_write(add, b'\xc2\x28\x00')
        m.cpu.hook_add(UC_HOOK_CODE, attach, begin=add, end=add)
        for start, end in [(0x6aaf9e, 0x6aafea), (0x6a53bf, 0x6a5437),
                           (0x6a54dd, 0x6a5505), (0x6a55d1, 0x6a5671),
                           (0x6a58f5, 0x6a591d), (0x6a599c, 0x6a59c4)]:
            self.execute(m, start, end)
        self.assertEqual(args, [(i, 1, 1, int(i >= 24))
                                for i in (18, 19, 24, 25, 26, 7, 12, 24, 25, 26, 12, 19)])

    def test_collision(self):
        """从派生类创建到 4AB36D 的移动碰撞分支，使用相邻字节哨兵检查两类初始化的区别。"""
        m, obj, _ = self.machine()
        physics = obj + 0x4000
        m.write(obj + 0x538, 0x101)
        self.execute(m, 0x6abb85, 0x6abba7, -1500, physics)
        self.assertEqual(m.read(physics + 0x24), (-1500) & 0xffffffff)
        self.assertEqual(m.read(obj + 0x538), 0x100)
        self.execute(m, 0x4ab365, 0x4ab748)
        m.write(obj + 0x538, 0x101)
        self.execute(m, 0x6a7ad8, 0x6a7ae6)
        self.assertEqual(m.read(obj + 0x538), 0)
        self.execute(m, 0x4ab365, 0x4ab748)


if __name__ == '__main__':
    unittest.main()
