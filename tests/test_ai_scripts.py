"""同版本 AI、KEY、AIC 归档、指令和进图战斗测试。"""
import hashlib
import json
from pathlib import Path
import os
import re
import struct
import subprocess
import unittest

from reference_pvf import Archive, scene_revisions
from test_monster_control import OriginalMaster

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "docs/pvf-script"


class AiScripts(unittest.TestCase):
    """独立解密归档并检查测试、标签表与原程序是否使用同一版数据。"""

    def test_inventory(self):
        """逐文件校验 CRC，与生成表中的文件数和解密字节数交叉核对。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        self.assertIn(hashlib.sha256(archive.data).hexdigest(), scene_revisions())
        for ext, count, size in (("ai", 2569, 48), ("key", 2732, 25), ("aic", 214, 69)):
            paths = [p for p in archive.by_path if p.endswith("." + ext)]
            self.assertEqual(len(paths), count)
            total = sum(len(archive.read(p)) for p in paths)
            md = (DOC / f"generated/types/{ext}.md").read_text("utf-8")
            self.assertIn(f"文件数：{count}；解密后总字节数：{total}；", md)
            labels = json.loads((DOC / f"{ext}-meanings.json").read_text("utf-8"))
            self.assertEqual(len(labels), size)
            self.assertEqual(set(labels), set(re.findall(r"^\| (\[.*?\]) \|", md, re.M)))
            for name, meaning in labels.items():
                self.assertTrue(meaning and meaning in md, name)

    def test_map_names(self):
        """核对第 17 号词条表原始字节和全部地图角色名称引用。"""
        root = ROOT / "dnf-client"
        archive = Archive.open(root / "Script.pvf")
        self.assertRegex(archive.read("string.lst"), rb"17\s+`AICharacter/AICharacter.kor.str`")
        hud = json.loads((root / "dungeon-monster-hud.json").read_bytes())
        path = "Strings/aicharacter.txt"
        entry = next(v for v in hud["files"] if v["path"] == path)
        raw = (root / path).read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(), entry["sha256"])
        names = dict(line.split(">", 1) for line in raw.decode("gbk").splitlines()
                     if ">" in line and not line.startswith("//"))
        for p in archive.by_path:
            if p.endswith(".aic"):
                match = re.search(rb"\[minimum info\]\s+<17::([^>]+)>", archive.read(p))
                self.assertIsNotNone(match, p)
                self.assertTrue(names[match[1].decode("ascii")].strip(), p)

    def test_original_party_selection(self):
        """执行 4CFEB0 和 545440，核对正、负、零、越界和空指针选择。"""
        self.assertEqual(hashlib.sha256((ROOT / "raw-exe/DNF.exe").read_bytes()).hexdigest(),
                         "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a")
        u = OriginalMaster()
        ai, friends, members = 0x2060000, 0x2061000, 0x2062000
        u.write(ai, u.obj)
        u.write(u.obj + 0x3330, ai)
        u.write(u.obj + 0x32a4, members, members + 8)
        u.write(u.obj + 0x32b4, friends, friends + 4)
        u.write(friends, 0x2063000)
        u.write(members, 0x2064000, 0)
        for index, expected in ((0, u.obj), (1, 0x2064000), (3, 0x2064000),
                                (-1, 0x2063000), (-2, 0x2063000), (2, u.obj)):
            u.call(0x4cfeb0, u.obj, index)
            self.assertEqual(u.read(ai + 0x334), expected)

    def test_target_and_movement(self):
        """在隔离映像执行评分循环和移动阈值，仅替换候选的属性和场景接口。"""
        u = OriginalMaster()
        ai, target, vector = 0x2060000, 0x2061000, 0x2062000
        u.write(ai, u.obj)
        u.write(target, u.table, 180, 220, 0x111)
        for slot, code in {
            8: 'b840000000 c20800', 0x98: '8b4104 c3', 0x9c: '8b4108 c3',
            0xa0: 'b878000000 c3', 0x23c: 'b804000000 c3',
            0x240: 'b819000000 c3', 0x244: 'b864000000 c3',
            0x30c: 'b001 c20400', 0x434: 'b001 c20400',
            0x560: 'b801000000 c3', 0x100: '31c0 c3', 0x368: '8bc1 c20400',
        }.items():
            address = 0x2063000 + slot * 8
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(code))
        u.write(vector, 4, 9)
        for index in (20, 21):
            u.write(ai + 0xc4 + index * 16 + 4, vector, vector + 8)
        # 属性提取各用一列固定输入，比例、分支、上限和取整仍运行 5468BC…546A96。
        u.cpu.mem_write(0x4bb120, b'\xb8'+struct.pack('<I', target)+b'\xc3')
        for i, entry in enumerate((0x5487f0, 0x548810, 0x548830, 0x548850)):
            u.cpu.mem_write(entry, bytes([0x8b, 0x41, 32+i*4, 0xc3]))
        u.write(u.obj+32, 150, 100, 300, 100)
        u.write(target+32, 100, 125, 100, 300)
        scores = {0: 90, 1: 100, 2: 0, 3: 0, 4: 100, 5: 50, 6: 0, 7: 0, 8: 25,
                  9: 100, 10: 0, 11: 0, 12: 100, 13: 75, 14: 25, 15: 50,
                  16: 75, 17: 100, 18: 0, 19: 25, 20: 100, 21: 200}
        for index, expected in scores.items():
            u.write(ai + 0x6c + index * 4, 100)
            self.assertEqual(u.call(0x546650, ai, target), expected, index)
            u.write(ai + 0x6c + index * 4, 0)
        u.write(ai + 0x6c, *(100 if i in scores else 0 for i in range(22)))
        self.assertEqual(u.call(0x546650, ai, target), sum(scores.values()))
        u.write(ai + 0x6c, 0xffffffff)
        self.assertEqual(u.call(0x546650, ai, target), 0)
        for method, margin in [(0, 5), (1, 10)]:
            u.write(ai + 0x428, method)
            for delta in (-margin-1, -margin, 0, margin, margin+1):
                u.write(ai + 0x440, 500 + delta, 100 - delta)
                for entry in (0x5455b0, 0x545600):
                    self.assertEqual(u.call(entry, ai) & 255, int(abs(delta) <= margin))
        u.cpu.mem_write(0x92b830, bytes.fromhex('b863000000 c3'))
        u.call(0x546520, ai, 10)
        self.assertEqual([u.read(ai + i) for i in (0x3e8, 0x3ec, 0x3f0)], [10, 99, 99])

    def test_speech_threshold(self):
        """用 4D0A20 真实坐标种子和 92B830 验证严格小于累计值才选中该句。"""
        u = OriginalMaster()
        script, lines, weights = 0x2060000, 0x2061000, 0x2061100
        u.write(u.obj + 0x3114, script)
        u.write(u.obj + 16, 1)
        for slot, body in ((0x98,'8b4104 c3'),(0x9c,'8b4108 c3'),
                           (0x568,'8b442404 894118 c20400')):
            address = 0x2062000 + slot * 4
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(body))
        u.cpu.mem_write(0xb30c10, bytes.fromhex('8b01 c3'))
        u.write(script + 0x590, lines, lines+8)
        u.write(script + 0x5a0, weights, weights+8)
        u.write(lines, 17, 23)
        for x in range(100):
            u.write(u.obj + 4, x)
            u.write(weights+16, x + 100 + 10000)
            roll = u.call(0x92b830, 0, weights+16) % 100
            for first, second, expected in ((roll, 0, 0), (roll, 1, 23), (roll+1, 0, 17)):
                u.write(u.obj + 24, 0)
                u.write(weights, first, second)
                u.call(0x4d0a20, u.obj, 0, 0xffffffff)
                self.assertEqual(u.read(u.obj+24), expected)

    def test_far_reaction(self):
        """执行原 4CD9A0，截获按键流参数。地形接口只给出可站立的纵坐标范围。"""
        u = OriginalMaster()
        script, source, stream = 0x2060000, 0x2061000, 0x2062000
        u.write(u.obj + 0x3114, script)
        u.write(script + 0x994, 5000)
        u.write(script + 0xbbc, stream)
        u.write(u.obj + 0x50, 700)
        u.cpu.mem_write(0xbd3c60, bytes.fromhex('a1') + struct.pack('<I', u.arr) + bytes.fromhex('c3'))
        for slot, body in ((8, '8b410c c20800'), (0x98, '8b4104 c3'), (0x9c, '8b4108 c3'),
                           (0x75c, '8bc1 c3'),
                           (0xb8, '8b542408 31c0 3b5110 7c06 3b5114 0f9ec0 c20c00')):
            address = 0x2063000 + slot * 4
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(body))
        for address, body in ((0xbc3c70, 'c3'), (0xbc3bf0, 'c20800'),
                              (0x543810, '8b442404 8901 8b442408 894104 8b44240c 894108 c20c00')):
            u.cpu.mem_write(address, bytes.fromhex(body))
        for distance, roll, y, lo, hi, old, expected in (
                (149, 0, 200, 100, 300, 3, 0), (150, 5000, 200, 100, 300, 3, 0),
                (150, 4999, 199, 100, 300, 2, 3), (150, 14999, 200, 100, 300, 3, 2),
                (150, 0, 199, 120, 290, 2, 3), (150, 0, 199, 110, 290, 3, 2),
                (150, 0, 198, 199, 201, 2, 2), (150, 0, 200, 200, 200, 3, 3)):
            u.write(u.obj + 4, 200, 200, distance, lo, hi)
            u.write(source, u.table, 350, y)
            u.write(u.obj + 0x32f0, old)
            u.write(stream, 0, 0, 0)
            u.write(u.arr, roll)
            u.call(0x4cd9a0, u.obj, source)
            self.assertEqual(u.read(stream), expected)
            if expected:
                self.assertEqual((u.read(stream+4), u.read(stream+8)), (700, 1000))

    def test_limit_passiveobject(self):
        """保留 4FA3A0 和 4FA610 的整段编号遍历，命中时必须在首个网络写入前返回。"""
        u = OriginalMaster()
        script = 0x2060000
        u.write(u.obj + 0x3114, script)
        u.write(script + 0xbd8, u.arr, u.arr + 12)
        u.write(u.arr, 22001, 22002, 22003)
        for slot, body in ((0x174, '31c0 c3'), (0x68, 'b001 c3'), (0x34, 'b001 c3')):
            address = 0x2062000 + slot * 4
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(body))
        u.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404 c3'))
        for entry, passed in ((0x4fa3a0, 0x4fa41b), (0x4fa610, 0x4fa68b)):
            u.cpu.mem_write(passed, bytes.fromhex('31c0 5f 5e 5d c3'))
            for index in (22000, 22001, 22002, 22003, 22004):
                self.assertEqual(u.call(entry, 0, u.obj, index),
                                 0xffff if index in (22001, 22002, 22003) else 0)

    def test_item_packet(self):
        """执行 4C6BB0，复核席位控制、消息类型、原四次写入顺序与时钟宽度。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        u = OriginalMaster()
        u.write(u.obj+12, 0x111)
        u.cpu.mem_write(0x4a8e70, bytes.fromhex('8b4110 c3'))
        u.write(0xd0128c, 0x2063000)
        u.cpu.mem_write(0x2063000, bytes.fromhex('b8 785634f2 c3'))
        u.write(u.module+0x12c, 0x2063100)
        u.cpu.mem_write(0x2063100, bytes.fromhex('c20400'))
        fields = []

        def observe(cpu, address, size, unused):
            """在进入原虚表前按栈顺序读取调用参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            fields.append(u.read(sp))
            if address == 0x4c6bcc:
                fields.append(u.read(sp+4))

        for address in (0x4c6bcc, 0x4c6be5, 0x4c6bfd, 0x4c6c0c, 0x4c6c23):
            u.cpu.hook_add(UC_HOOK_CODE, observe, begin=address, end=address)
        u.call(0x4c6bb0, u.obj, 1059)
        self.assertEqual(fields, [])
        u.write(u.obj+16, 1)
        u.call(0x4c6bb0, u.obj, 1059)
        self.assertEqual(fields, [0x18, 2, 0x111, 10000, 1059, 0xf2345678])

    def test_equipment_network_branches(self):
        """原自有背包、18h 类别门和 14h 控制权门分别执行到分支汇合前。"""
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI,
                                       UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
        u = OriginalMaster()
        c = u.cpu

        def branch(start, obj):
            """保留分派指令，只在目标调用前截断执行。"""
            c.reg_write(UC_X86_REG_ESI, obj)
            c.reg_write(UC_X86_REG_ESP, u.stack)
            c.reg_write(UC_X86_REG_EBP, u.stack + 128)
            c.emu_start(start, 0x488d42 if not u.read(obj+0x34) else 0x488e6b, count=3)
            return c.reg_read(UC_X86_REG_EIP)

        for owned, dest in ((0, 0x488d42), (1, 0x488e6b)):
            u.write(u.obj+0x34, owned)
            self.assertEqual(branch(0x488d37, u.obj), dest)
        # 物品 +1C 对照实例类型，保留原 push 1 及其后的条件分派。
        u.write(u.table+0x1c, 0x2064000)
        c.mem_write(0x2064000, bytes.fromhex('8b4104 3b442404 0f94c0 c20400'))
        for kind, dest in ((1, 0x945b4f), (2, 0x945b55)):
            u.write(u.obj+4, kind)
            c.reg_write(UC_X86_REG_ESP, u.stack)
            c.reg_write(UC_X86_REG_ESI, u.obj)
            c.emu_start(0x945b37, dest, count=16)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), dest)
        # 944B2E 调用真实 4A8E70，以 +16C 的所有者决定是否写入接收值。
        u.write(0x10dc134, u.world)
        for owner, dest in ((u.world, 0x944b49), (u.arr, 0x944b43)):
            u.write(u.obj+0x4c8, owner)
            u.write(u.stack+128-0x28, u.obj)
            u.write(u.stack+128-0x50, 1234)
            c.reg_write(UC_X86_REG_EAX, u.obj)
            c.reg_write(UC_X86_REG_EDI, u.arr)
            c.reg_write(UC_X86_REG_ESP, u.stack)
            c.emu_start(0x944b2c, dest, count=32)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), dest)
            if owner != u.world:
                sp = c.reg_read(UC_X86_REG_ESP)
                self.assertEqual([u.read(sp+i*4) for i in range(3)], [1234, u.arr, 1])

    def test_gate_keeper(self):
        """执行 61D4F7 的计数与控制权检查，再执行原状态接收和 4A9DE0 的通行类型写入。"""
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EIP,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)
        u = OriginalMaster()
        c = u.cpu
        slots = c.mem_read(0x61b1b4, 0x17d)
        self.assertEqual([0x75f8+i for i, slot in enumerate(slots)
                          if u.read(0x61afe0+4*slot) == 0x6171d9], [30397, 30398])
        u.write(0x10dc134, u.world)
        c.mem_write(0xbc3c70, bytes.fromhex('c3'))  # 时钟重置
        for killed, local, opens in ((50073, True, False), (50097, False, False), (50097, True, True)):
            u.write(u.obj+0x4c8, u.world if local else u.arr)
            u.write(u.obj+0x8b0, u.arr, u.arr+4)
            u.write(u.arr, 50097, killed)
            u.write(0x10a2afc, u.arr+4, u.arr+8)
            c.reg_write(UC_X86_REG_ESI, u.obj)
            c.reg_write(UC_X86_REG_ESP, u.stack)
            c.reg_write(UC_X86_REG_EBP, u.stack+128)
            stop = 0x61d59e if opens else 0x61d5c4
            c.emu_start(0x61d4f7, stop, count=120)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), stop)
            self.assertEqual(u.read(u.obj+0x8bc), int(opens))
        self.assertEqual(bytes(c.mem_read(c.reg_read(UC_X86_REG_ESP), 20)), bytes(20))
        # 只替换声音入口和场景缓存查询，原虚表 +360 仍实际执行。
        u.write(u.obj, 0xd90864)
        u.write(u.obj+0x524, 2)
        u.write(u.module+0x100+0x8c, 0x2064000)
        c.mem_write(0x2064000, bytes.fromhex('8bc1 c3'))
        c.mem_write(0x4498c0, bytes.fromhex('c3'))
        u.write(u.stack, 0, 0)
        c.reg_write(UC_X86_REG_ECX, u.obj)
        c.reg_write(UC_X86_REG_ESP, u.stack)
        c.emu_start(0x61d290, 0x61d2c9, count=64)
        self.assertEqual(c.reg_read(UC_X86_REG_EIP), 0x61d2c9)
        self.assertEqual((u.read(u.obj+0x8bc), u.read(u.obj+0x524)), (2, 0))

    def test_equipment_slot(self):
        """执行原快捷格装备分派和部位冷却读取，截取 488A20 的三个参数。"""
        u = OriginalMaster()
        bag, slots, piece, output = 0x2060000, 0x2061000, 0x2062000, 0x2063000
        u.write(bag+0x20, slots)
        u.write(slots+4*4, piece)
        u.write(piece, u.table, 11)
        u.write(u.table+0x1c, 0x2064000)
        u.write(u.table+0xf8, 0x2064100)
        u.cpu.mem_write(0x2064000, bytes.fromhex("837c240402 0f94c0 c20400"))
        u.cpu.mem_write(0x2064100, bytes.fromhex("8d4104 c3"))
        u.cpu.mem_write(0x488a20, bytes.fromhex(
            "56 57 8d74240c bf00300602 b903000000 f3a5 5f 5e b801000000 c20c00"))
        self.assertEqual(u.call(0x48a720, bag, 4), 1)
        self.assertEqual([u.read(output+i*4) for i in range(3)], [4, 11, 1])
        u.write(u.obj+0x31e4+11*8, 10000)
        for now in (9999, 10000, 10001):
            u.write(0x108e404, now)
            self.assertEqual(u.call(0x4d2080, u.obj, piece) & 255, int(now < 10000))
        u.write(bag+0x44, 1)
        self.assertEqual(u.call(0x48a720, bag, 4) & 255, 0)

    def test_native_recovery(self):
        """执行 8、1085 的派生 +C0，截取实际恢复构造参数及持续时间。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        u = OriginalMaster()
        item, obj = 0x2061000, 0x2062000
        u.write(obj, u.table)
        u.write(u.table+0x50, 0x2063000)
        u.write(u.table+0x244, 0x2063100)
        u.write(u.table+0x420, 0x2063200)
        # 只替换通用 STK、分配器、最大值、构造和挂接边界。
        for addr, body in ((0x47f700,'c20c00'), (0x2063000,'c21c00'),
                           (0x2063100,'b8e8030000 c3'), (0x2063200,'b8e8030000 c3'),
                           (0x401e80,'b800200602 c3'), (0x472690,'8bc1 c21000'),
                           (0x472880,'8bc1 c20c00')):
            u.cpu.mem_write(addr, bytes.fromhex(body))
        seen = []

        def restore(cpu, address, size, user):
            """HP 的首项是 float，MP 首项是整数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            hp = address == 0x472690
            value = struct.unpack('<f' if hp else '<i', cpu.mem_read(sp+4,4))[0]
            seen.append((hp, value, u.read(sp+8)))
        for address in (0x472690,0x472880):
            u.cpu.hook_add(UC_HOOK_CODE, restore, begin=address, end=address)
        u.call(u.read(0xd366e4+0xc0), item, u.obj, 0, 0)
        self.assertEqual(seen, [(True,300,1000),(False,300,1000)])
        seen.clear()
        u.cpu.mem_write(0x58b240,bytes.fromhex('8bc1 c20400'))
        u.call(0x592dd0,item,1085,1,30,100)
        u.call(u.read(u.read(item)+0xc0),item,u.obj,0,0)
        self.assertEqual(seen, [(False,299,100)])

    def test_native_timed_effects(self):
        """执行原物品工厂两条构造分支，替换分配、封装字段和附加对象构造边界。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESP

        for item, entry, stop, types in ((1082, 0x595a1c, 0x5966f3, (93, 79)),
                                         (6502, 0x595d15, 0x595dd7, (103, 104))):
            u = OriginalMaster()
            cpu = u.cpu
            seen = []
            u.write(u.obj, u.table)
            u.write(u.table+0x58, 0x2063100)
            cpu.mem_write(0x2063100, bytes.fromhex("8bc1 c3"))
            cpu.mem_write(0x401e80, struct.pack('<BIB', 0xb8, u.obj, 0xc3))

            def observe(cpu, address, size, count):
                """记录原指令压入的参数，封装整数写入单独解引用。"""
                sp = cpu.reg_read(UC_X86_REG_ESP)
                if address == 0x404540:
                    seen.append(u.read(u.read(sp+4)))
                else:
                    seen.append(tuple(u.read(sp+4+i*4) for i in range(count)))

            for address, count in ((0x591630, 3), (0x404540, 1), (0x4776f0, 6), (0x4770b0, 5)):
                cpu.mem_write(address, bytes([0x8b, 0xc1, 0xc2, 4*count, 0]))
                cpu.hook_add(UC_HOOK_CODE, observe, count, begin=address, end=address)
            cpu.reg_write(UC_X86_REG_EBP, u.stack)
            cpu.reg_write(UC_X86_REG_ESP, u.stack-0x100)
            cpu.reg_write(UC_X86_REG_EBX, item)
            cpu.emu_start(entry, stop, count=400)
            self.assertEqual((u.read(u.stack-0x70), u.read(u.stack-0x6c)), types)
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual((u.read(sp), u.read(sp+12)), (item, 2))
            if item == 1082:
                self.assertEqual(seen, [(1, 2, 2), 60000, (2, 0, 10, 60000, 1, 0xd37ff0)])
                self.assertEqual(bytes(cpu.mem_read(0xd37ff0, 28)).decode('utf-16-le'), 'CHARM_FIRE_USE')
            else:
                self.assertEqual(seen, [(kind, 1, 0x41200000, 1800000, 1) for kind in (11, 10)])

    def test_native_blast(self):
        """执行 1025 的虚表入口，对照控制端和副本的十三项创建参数。"""
        for local in (0, 1):
            u = OriginalMaster()
            u.cpu.mem_write(0x47f700, bytes.fromhex('c20c00'))
            u.write(u.table+0x2cc, 0x2063000)
            u.cpu.mem_write(0x2063000, bytes.fromhex(
                '56 57 8d74240c bf00400602 b90d000000 f3a5 5f 5e 31c0 c23400'))
            u.cpu.mem_write(0x4a8e70, bytes([0xb0, local, 0xc3]))
            u.call(u.read(0xd361c4+0xc0), 0x2061000, u.obj, 0, 0)
            args = struct.unpack('<13I', u.cpu.mem_read(0x2064000, 52))
            self.assertEqual(args, (48001, 2, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0) if local else (0,)*13)

    def test_throw_parameters(self):
        """执行 +740 的 STK 参数读取，在 +2CC 捕获出手偏移、索引、等级和粒子。"""
        u = OriginalMaster()
        item, values, path = 0x2061000, 0x2062000, 0x2062100
        u.cpu.mem_write(0x4a8e70, bytes.fromhex('b001 c3'))
        u.cpu.mem_write(0xb3fad0, b'\xb8'+struct.pack('<I',item)+bytes.fromhex('c20400'))
        u.cpu.mem_write(0xb30c10, bytes.fromhex('8b01 c3'))
        u.cpu.mem_write(0xbd7b40, bytes.fromhex('8b442408 c20800'))
        u.write(u.table+0x2cc, 0x2063000)
        u.write(u.table+0x670, 0x2063100)
        # 复制十三项参数至隔离缓冲区，不创建图形资源。
        u.cpu.mem_write(0x2063000, bytes.fromhex(
            '56 57 8d74240c bf00400602 b90d000000 f3a5 5f 5e 31c0 c23400'))
        u.cpu.mem_write(0x2063100, bytes.fromhex('31c0 c20400'))
        u.write(item+0xc0, values, values+24)
        u.write(path, 77)
        for style, item_id, index in ((1, 6001, 50400), (2, 6001, 50400), (1, 6049, 0)):
            u.write(values, index, 0, 0, 450, 0, 100)
            u.write(u.obj+0x2cf8, style, item_id)
            u.write(u.obj+0x2d40, 44, 65, 1)
            u.write(item+0xd0, path, path+(4 if style==1 else 0))
            u.call(0x4e2290, u.obj)
            self.assertEqual([u.read(0x2064000+i*4) for i in range(13)],
                [index,0,77 if style==1 else 0,0,44,0,65 if style==1 else 0,4,0,0,0,0,0])

        # 4E238A 继续使用原职业虚表，固定等级和技能等级表结果，截获 11h 三个短整数。
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        u.write(0x10dc134, u.obj)
        u.write(u.obj+0x2ba4, 1)
        for slot, body in ((0x670, 'b802000000 c20400'), (0x78c, 'b001 c21000'),
                           (0x1dc, '8bc1 c3'), (0x6a0, '8bc1 c20400'),
                           (0x2cc, 'b834120000 c23400')):
            address = 0x2065000 + slot * 4
            u.write(u.table+slot, address)
            u.cpu.mem_write(address, bytes.fromhex(body))
        u.write(u.table+0x708, 0x7a7e60)
        u.cpu.mem_write(0x562760, bytes.fromhex('b814000000 c21800'))
        writes = []

        def observe_bonus(cpu, address, size, user):
            """在原写入调用点读取栈顶参数。"""
            writes.append(u.read(cpu.reg_read(UC_X86_REG_ESP)))
        for address in (0x4e2409, 0x4e2429, 0x4e2438, 0x4e2444):
            u.cpu.hook_add(UC_HOOK_CODE, observe_bonus, begin=address, end=address)
        u.write(values, 50400)
        u.write(u.obj+0x2cf8, 1, 6001)
        u.call(0x4e2290, u.obj)
        self.assertEqual(writes, [0x11, 0xf001, 0x1234, 20])

    def test_original_path(self):
        """在同一张 14×8 格图逐步执行 B2C390，方向顺序与 Rust ai_map_path 对照。"""
        from unicorn.x86_const import UC_X86_REG_EIP
        u = OriginalMaster()
        ctx, grid, out = 0x2070000, 0x2090000, 0x2091000
        u.write(ctx + 0x10088, 14, 8, grid)
        down = [(4, 4), (4, 5), (5, 6), (6, 5), (7, 4), (8, 3)]
        up = [(4, 2), (5, 1), (6, 2), (7, 3), (8, 3)]
        straight = [(x, 3) for x in range(4, 9)]
        for gap, kind, floating, path in [(6, 2, 0, down), (1, 2, 0, up), (7, 1, 1, straight),
                                         (6, 1, 0, down), (6, 3, 0, straight), (6, 4, 0, straight)]:
            u.cpu.mem_write(grid, bytes(kind if x == 5 and y != gap else 0
                                         for y in range(8) for x in range(14)))
            start = (3, 3)
            for expected in path:
                u.write(out, *start)
                self.assertEqual(u.call(0xb2c390, ctx, *start, 8, 3, out, out+4, 100, floating), 1)
                self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)
                start = u.read(out), u.read(out+4)
                self.assertEqual(start, expected)

    def object_grid(self, columns, rows, bounds):
        """用固定物件虚表执行 490980，保留原占格扫描和边界裁剪。"""
        u = OriginalMaster()
        grid, scene, ai, out = 0x2090000, 0x2064000, 0x2065000, 0x2066000
        u.write(scene+0x218, grid+8192, grid+8192+36*(columns//14))
        u.write(scene+0x28c, grid)
        u.write(u.world+0x90, u.arr, u.arr+4)
        u.write(u.arr, u.obj)
        u.write(u.obj+12, 0x21)
        u.write(u.obj+0x524, 2)
        u.cpu.mem_write(0x492990, bytes.fromhex('c3'))
        u.cpu.mem_write(0x492730, bytes.fromhex('c20800'))
        u.cpu.mem_write(0x4919c0, b'\xb8'+struct.pack('<I',rows)+b'\xc3')
        left, top, right, bottom = bounds
        for slot, value in [(0x208,right-left),(0x20c,bottom-top),(0x218,left),(0x21c,right),
                            (0x220,top),(0x224,bottom),(0x35c,u.obj+0x51c),(0x48,1),(0x98,48),
                            (0x9c,36),(0x214,0),(0x1d0,100)]:
            address = 0x2068000 + slot*4
            u.write(u.table+slot, address)
            u.cpu.mem_write(address, b'\xb8'+struct.pack('<I',value)+b'\xc3')
        u.call(0x490980, scene, u.world)
        u.write(0xfb5c18+0x10088, columns, rows, grid)
        return u, grid, ai, out

    def test_original_path_object(self):
        """以固定物件虚表运行 490980 与 545010，保留占格扫描、搜索与方向输出。"""
        u, grid, ai, out = self.object_grid(14, 8, (84,38,92,44))
        blocked = [divmod(i,14) for i,kind in enumerate(u.cpu.mem_read(grid,112)) if kind == 2]
        u.write(ai, u.obj)
        u.write(ai+0x440, 128, 36)
        u.call(0x545010, ai, out, out+4)
        self.assertEqual(blocked, [(2,4),(2,5),(2,6),(3,4),(3,5),(3,6)])
        self.assertEqual((u.read(out),u.read(out+4)), (1,3))

    def test_original_path_fountain(self):
        """龙人之塔 1615 只保留喷泉 240，检查原版网格在合法足迹处的搜索失败。"""
        u, grid, _, out = self.object_grid(112, 48, (1168,296,1264,332))
        cells = u.cpu.mem_read(grid, 112*48)
        self.assertEqual({divmod(i,112) for i,kind in enumerate(cells) if kind == 2},
                         {(y,x) for y in range(23,28) for x in range(72,81)})
        # (1180,292) 的飞龙足迹底边 295，尚未碰到喷泉；原八邻格搜索仍失败且不改写首步。
        start = (1180//16, 292//12)
        u.write(out, *start)
        self.assertEqual(u.call(0xb2c390, 0xfb5c18, *start, 1376//16, 321//12, out, out+4, 100, 1), 0)
        self.assertEqual((u.read(out),u.read(out+4)), start)

    def test_throw_missing_object(self):
        """核对原档 6049，再让原工厂查询只含编号一的有序表，捕获缺项诊断和空返回。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        names = archive.read("stackable/stackable.lst")
        file = re.search(rb"(?m)^6049\s+`([^`]+)`", names)[1].decode().lower()
        stk = archive.read("stackable/" + file)
        values = re.search(rb"\[int data\](.*?)\[/int data\]", stk, re.S)[1]
        self.assertEqual(list(map(int, values.split())), [0, 0, 0, 450, 0, 100])
        particle = re.search(rb"\[string data\]\s+`([^`]+)`", stk)[1].decode().lower()
        self.assertTrue(archive.read(particle))
        objects = archive.read("passiveobject/passiveobject.lst")
        self.assertEqual(min(map(int, re.findall(rb"(?m)^(\d+)\s+`", objects))), 1)
        u = OriginalMaster()
        head, node, log = 0x2064000, 0x2064100, 0x2069000
        u.write(0x114d7d4 + 4, head)
        u.write(head, node, node, node)
        u.write(head + 0x2d, 1)
        u.write(node, head, head, head, 1)
        u.write(0x107f5ac, 0x2068000)
        u.write(log, -1, -1)
        u.cpu.mem_write(0x2068000, bytes.fromhex("8b442404 a300900602 8b442408 a304900602 c3"))
        self.assertEqual(u.call(0x610710, 0, 0, 0), 0)
        self.assertEqual((u.read(log), u.read(log+4)), (0xdb8450, 0))

    def test_party_buff(self):
        """执行真实 +77C、+780 与 579AD0，核对别名、效果失效和错误职业。"""
        u = OriginalMaster()
        effect, vtable, query, vector = 0x2060000, 0x2060100, 0x2060200, 0x2060300
        u.write(effect, vtable, 1)
        u.write(vtable + 0x68, query)
        u.cpu.mem_write(query, bytes.fromhex('8b4104 c3'))
        u.write(u.table + 0x780, 0x4db680)
        u.write(u.table + 0x3e8, query+16)
        u.cpu.mem_write(query+16, bytes.fromhex('b8') + struct.pack('<I', vector) + b'\xc3')
        u.write(vector + 4, vector+12, vector+16, effect)
        table = {7: 30, 19: 37, 20: 38, 21: 39, 24: 37, 45: 46, 53: 41}
        for index in range(100):
            self.assertEqual(u.call(0x4db680, u.obj, 4, index), table.get(index, 187))
        for index, kind in table.items():
            u.write(effect + 0x5c, kind)
            for active in (1, 0):
                u.write(effect + 4, active)
                self.assertEqual(u.call(0x4db630, u.obj, 4, index) & 255, active)
                self.assertEqual(u.call(0x4db630, u.obj, 3, index) & 255, 0)

    def test_profession_conditions(self):
        """执行三个职业 +770。隔离公共资格和技能表读取，保留职业分派以及边界比较。"""
        u = OriginalMaster()
        fighter, gunner, priest = entries = [u.read(t + 0x770)
                                            for t in (0xdf2044, 0xdf2844, 0xdf389c)]
        self.assertEqual(entries, [0x6db9d0, 0x703740, 0x75c150])
        u.cpu.mem_write(0x4e9ad0, bytes.fromhex('b001 c20400'))
        u.cpu.mem_write(0x562570, bytes.fromhex('8b442404 c20800'))
        u.cpu.mem_write(0x6db380, bytes.fromhex('8b4140 c3'))
        for slot, body in ((0x6a0,'8bc1 c20400'),(0x98,'8b4104 c3'),(0x9c,'8b4108 c3'),
                           (0xcc,'8b4140 c3')):
            address = 0x2062000 + slot * 4
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(body))
        for count in (0, 1, 2, 3):
            u.write(u.obj+0x40, count)
            self.assertEqual(u.call(fighter, u.obj, 40) & 255, int(count < 2))
            self.assertEqual(u.call(fighter, u.obj, 41) & 255, 1)
        for i in range(3):
            u.write(u.obj+0x3930+i*4, 100)
            for count, elapsed, expected in ((0,99,1),(1,99,0),(1,100,1)):
                u.write(u.obj+0x3918+i*8, count)
                u.write(u.obj+0x80, elapsed)
                self.assertEqual(u.call(gunner, u.obj, 56+i) & 255, expected)
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        offset = int(re.search(rb'`bh x offset`\s*(\d+)', archive.read('data/skill/priest.sd'))[1])
        u.write(0x10dd89c, 1)
        u.write(0x10dd898, offset)
        # 记录 75BCF0 的中心和半径，返回预设范围内是否有自己的白虎。
        u.cpu.mem_write(0x75bcf0, bytes.fromhex(
            '8b442404 894144 8b442408 894148 8b44240c 89414c 8b4150 c20c00'))
        for right, sign in ((0,-1),(1,1)):
            for blocked in (0,1):
                u.write(u.obj+0x40, right)
                u.write(u.obj+0x50, blocked)
                self.assertEqual(u.call(priest, u.obj, 70) & 255, 1-blocked)
                self.assertEqual([u.read(u.obj+v) for v in (0x44,0x48,0x4c)],
                                 [500+sign*offset,100,1])

    def test_original_skill_on(self):
        """复核 APC 职业虚表 +778。只替换效果对象 +68 和加密整数读取。"""
        u = OriginalMaster()
        tables = (0xdf1844, 0xdf2044, 0xdf2844, 0xdf304c, 0xdf389c)
        sword, fighter, gunner, mage, priest = entries = tuple(u.read(t + 0x778) for t in tables)
        self.assertEqual(entries, (0x77d730, 0x7bce50, 0x703d10, 0x7358e0, 0x75bdc0))
        effect, vtable, query = 0x2060000, 0x2060100, 0x2060200
        u.write(effect, vtable, 1)
        u.write(vtable + 0x68, query)
        u.cpu.mem_write(query, bytes.fromhex("8b4104 c3"))
        for method, index, offset in (
            (sword, 18, 0x3908), (sword, 47, 0x3860), (sword, 52, 0x3910),
            (sword, 76, 0x3918), (sword, 84, 0x390c), (mage, 37, 0x3440)
        ):
            self.assertEqual(u.call(method, u.obj, index) & 255, 0)
            u.write(u.obj + offset, effect)
            for on in (1, 0):
                u.write(effect + 4, on)
                self.assertEqual(u.call(method, u.obj, index) & 255, on)
            u.write(u.obj + offset, 0)
        for skill in (15, 64, 47):
            u.write(u.obj + 0x3414, skill)
            for index in (15, 64):
                self.assertEqual(u.call(gunner, u.obj, index) & 255, int(skill == index))
        for flag in (0, 1):
            u.write(u.obj + 0x333c, flag)
            self.assertEqual(u.call(priest, u.obj, 13) & 255, int(not flag))
        self.assertEqual(u.call(fighter, u.obj, 18) & 255, 0)

    def test_apc_attributes(self):
        """以共享 CHR 成长记录为输入，执行 4D42F1 和原倍率循环，独立核对 82 字节。"""
        from reference_attribute_growth_exe import OriginalAttributeGrowth
        from reference_attributes_exe import FIELDS
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_ESP, UC_X86_REG_FPCW)
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        native = OriginalAttributeGrowth()
        script, info, frame = 0x20b0000, 0x20b4000, 0x200e000
        native.cpu.mem_write(0xb8e410, bytes.fromhex("c2 10 00"))
        program = os.environ.get("DNF_APC_TEST_PROGRAM")
        command = ([program, "ai_attribute_records", "--nocapture"] if program else
                   ["cargo", "test", "--quiet", "-p", "dnf-game", "--lib",
                    "ai_attribute_records", "--", "--nocapture"])
        run = subprocess.run(command, cwd=ROOT,
                             env=dict(os.environ, DNF_TEST_AIC_ATTRIBUTES="1"),
                             stdout=subprocess.PIPE, encoding="utf-8", check=True)
        records = re.findall(r"AIC_RECORD (\[.*\])", run.stdout)
        self.assertEqual(len(records), 214)
        for record in records:
            path, base, actual = json.loads(record)
            raw = archive.read(path).decode("gbk", errors="replace")
            native.reset()
            native.cpu.mem_write(script, bytes(0x300))
            native.cpu.mem_write(info, bytes(0xc00))
            native.cpu.mem_write(script + 0x20, bytes(base))
            native.write_i(native.actor + 0x3114, info)
            native.write_i(frame - 0x10, 0)
            native.write_i(frame - 0x14, script)
            native.write_i(frame - 0x20, 1)
            # 89EEFD 的顺序是前六项、负重至重量、一个字节、四种元素和异常抗性。
            extra = re.search(r"\[additional character status\](.*?)\[", raw, re.S)[1]
            columns = FIELDS[:6] + FIELDS[10:19] + [("", 82, 1, 0)] + FIELDS[6:10] + FIELDS[19:]
            for (_, offset, size, _), value in zip(columns, map(int, extra.split())):
                native.cpu.mem_write(info + 0x238 + offset, struct.pack("<i", value)[:size])
            rates = [1.] * 41
            for group in re.findall(r"\[character status rate\](.*?)\[", raw, re.S):
                row = list(map(float, group.split()))
                rates[:len(row)] = row
            for i, v in enumerate(rates):
                offset = (0x9a0 if i < 10 else 0xa98 - 80 if i < 20 else 0x9f0 - 160) + 8 * i
                native.protect(info + offset, struct.unpack("<I", struct.pack("<f", v))[0])
            for register, value in ((UC_X86_REG_EAX, script), (UC_X86_REG_EBX, native.actor),
                                    (UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame - 0x200),
                                    (UC_X86_REG_FPCW, 0x27f)):
                native.cpu.reg_write(register, value)
            native.cpu.emu_start(0x4d429e, 0x4d4ea8, count=20000)
            self.assertEqual(bytes(native.cpu.mem_read(frame - 0x84, 82)), bytes(actual[:82]), path)

    def test_ai_windows(self):
        """执行两种 AI 时钟的原判断，只替换时钟服务，检查未达到阈值时不消费。"""
        u = OriginalMaster()
        u.cpu.mem_write(0xbc3c70, bytes.fromhex("c3"))
        u.cpu.mem_write(0xbc3bf0, bytes.fromhex("c20800"))
        u.write(u.obj + 0x3094, 17)
        for minimum, passed, total in ((18, 0, 17), (17, 1, 0), (1, 0, 0)):
            self.assertEqual(u.call(0x7ab5a0, u.obj, minimum) & 255, passed)
            self.assertEqual(u.read(u.obj + 0x3094), total)
        for air, missed, hits in ((0, 0, (1, 0)), (1, 0, (2, 1)), (1, 1, (2, 1))):
            u.call(0x545470, u.obj, air, missed, 0)
            self.assertEqual(tuple(u.call(0x5454d0, u.obj, i) for i in (0, 1)), hits)
        u.cpu.mem_write(0x402180, bytes.fromhex("b8dc050000 c3"))
        u.cpu.mem_write(0xbc3b90, struct.pack("<BIB", 0xa1, u.arr, 0xc3))
        # 7AB611 的常规伤害返回值为 9，窗口到期时即使造成同样伤害也停止累计。
        u.cpu.mem_write(0x5074e0, bytes.fromhex("b809000000 c21800"))
        u.write(u.obj + 0x3098, 1500)
        for elapsed in (1499, 1500):
            u.write(u.arr, elapsed)
            u.call(0x7ab5f0, u.obj, 0, 0, 0, 0, 0, 0)
            self.assertEqual(u.read(u.obj + 0x3094), 9)
            u.call(0x5464c0, u.obj)
            self.assertEqual(u.read(u.obj + 0x348), 2 if elapsed == 1499 else 0)

    @staticmethod
    def attack_area(u, rows=1):
        """为 505800 提供普通目标、属性、敌我关系与随机输入，保留 504E30 的范围和朝向检查。"""
        c = u.cpu
        row, target, random = 0x2060000, 0x2061000, 0x2062000
        u.write(u.obj + 0x2610, row, row + 96 * rows)
        u.write(u.obj + 0x1b1c, u.arr, u.arr + 4)
        u.write(u.obj + 0x25fc, -1)
        u.write(u.world + 0x90, u.arr, u.arr + 4)
        u.write(u.arr, target)
        u.write(u.table + 0x6bc, 0x504e30)
        for slot, code in {
            0x98: "8b4104 c3", 0x9c: "8b4108 c3", 0xcc: "8b4118 c3",
            0x1d0: "31c0 c3", 0x208: "b814000000 c3", 0x20c: "b80c000000 c3",
            0x23c: "31c0 c3", 0x400: "31c0 c3", 0x46c: "b001 c20400",
            0x488: "31c0 c20400",
        }.items():
            address = 0x2063000 + slot * 8
            u.write(u.table + slot, address)
            c.mem_write(address, bytes.fromhex(code))
        c.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        c.mem_write(0x438b60, bytes.fromhex("d901 c3"))
        c.mem_write(0x4fb700, bytes.fromhex("b001 c20400"))
        c.mem_write(0x4f8df0, bytes.fromhex("31c0 c3"))
        c.mem_write(0x92b830, struct.pack("<BIB", 0xa1, random, 0xc3))
        return row, target, random

    def test_ai_attack_area(self):
        """505800 调用 504E30。替换对象属性和随机来源，保留范围、朝向及三列比较。"""
        u = OriginalMaster()
        c = u.cpu
        row, target, random = self.attack_area(u)
        for i, value in enumerate((15., 1., 4.)):
            c.mem_write(row + 8 + i * 8, struct.pack("<f", value))
        for i, value in enumerate((200, 30, 40, 40)):
            u.write(row + 0x28 + 16 * i, value)
        for sign in (-1, 1):
            u.write(u.obj + 24, int(sign > 0))
            for flags, dx, dy, limit in ((0x111, 205, 43, 1500), (0x111, 206, 43, 100),
                                         (0x111, 205, 44, 100), (0x221, 205, 43, 400)):
                u.write(target, u.table, 500 + sign * dx, 100 + dy, flags)
                for n in (limit - 1, limit):
                    u.write(random, n)
                    self.assertEqual(u.call(0x505800, u.obj, 0) & 255, int(n < limit),
                                     (sign, flags, dx, dy, n))

    def test_ai_event_slots(self):
        """记录 5427F0 收到的槽号和浮点值，验证两个事件的真实写入以及连击键转换。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI,
                                       UC_X86_REG_EDI, UC_X86_REG_EBX, UC_X86_REG_EAX)
        u = OriginalMaster()
        c = u.cpu
        slots = []
        def record(cpu, address, size, user):
            """只读取本次调用的原始参数，保留原 FILD 与 FSTP。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            slots.append(struct.unpack("<If", cpu.mem_read(sp + 4, 8)))
        c.mem_write(0x5427f0, bytes.fromhex("c20c00"))
        c.hook_add(UC_HOOK_CODE, record, begin=0x5427f0, end=0x5427f0)
        # 545770 的每次根入口均将 60 个事件变量置为 −1，未设置的 26/39 也参与比较。
        u.write(u.obj + 4, 0)
        u.call(0x539fa0, u.obj)
        self.assertEqual(slots, [(i, -1.) for i in range(60)])
        slots.clear()
        c.reg_write(UC_X86_REG_ESP, u.stack)
        c.reg_write(UC_X86_REG_EBP, u.stack + 128)
        c.reg_write(UC_X86_REG_ESI, u.obj)
        c.reg_write(UC_X86_REG_EDI, u.obj)
        u.write(u.stack + 144, 5, 1)
        u.write(u.obj + 0x348, 7, 4)
        c.emu_start(0x54607c, 0x5460b7, count=100)
        c.emu_start(0x546459, 0x546483, count=100)
        self.assertEqual(slots, [(5, 7.), (53, 5.), (54, 1.), (31, 7.), (32, 4.)])
        c.mem_write(0x4e0f00, bytes.fromhex("8b442404 8901 c20400"))
        c.reg_write(UC_X86_REG_EBX, u.obj)
        u.write(u.obj + 0x40, u.arr)
        for count in range(8):
            u.write(u.stack + 144, count)
            c.reg_write(UC_X86_REG_EDI, 0xfffffffc)
            c.emu_start(0x53e7c3, 0x53e7dc, count=50)
            self.assertEqual(u.read(u.arr), (count - 1) & 0xffffffff)
            self.assertEqual(c.reg_read(UC_X86_REG_EAX), 0x4e)

    def test_runtime(self):
        """执行 Rust 的全档装载、按键分支、角色战斗、双端复制和服务端房间测试。"""
        for args in (("-p", "dnf-game", "-p", "dnf-pvf", "--lib", "--", "ai_", "mob_"),
                     ("-p", "dnf-client", "--lib", "--", "ai_map_views"),
                     ("-p", "dnf-server", "--", "ordinary_rooms")):
            subprocess.run(["cargo", "test", "--quiet", *args, "--nocapture"],
                           cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
