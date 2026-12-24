"""逐项复核怪物分派记录、条件虚表、好战性和头顶量表。"""
import csv
from hashlib import sha256
import json
import subprocess
import unittest

from reference_game_windows_exe import OriginalGameWindows, ROOT
from audit_monster_behavior import OUT, table
from monster_condition_callbacks import generate


class MonsterDispatch(unittest.TestCase):
    """基准表独立于当前源码扫描，原版映像独立于生成的 Rust 回调。"""

    def test_baseline(self):
        """还原原四列并验证摘要，避免删掉已修改或重复的候选。"""
        with (OUT / 'monster-branches-review.tsv').open() as stream:
            header, *rows = csv.reader(stream, delimiter='\t')
        self.assertEqual([int(row[0]) for row in rows], list(range(1, 500)))
        self.assertTrue(all(len(r) == 7 and r[5] and r[6] for r in rows))
        baseline = table(header[1:5], [r[1:5] for r in rows])
        self.assertEqual(sha256(baseline.encode()).hexdigest(),
                         '279f07f5e03514d7e14f3fcb02cb29e9f3811d751ed8cdfe3827f4c1f46ebf49')

    def test_callbacks(self):
        """从原虚表与实际攻击行数重放条件，检查分派文件和证据一致。"""
        report = json.loads((OUT / 'monster-native-types.json').read_text())
        self.assertEqual(len(report['monsters']), 656)
        code, evidence = generate(report)
        self.assertEqual(code, (ROOT / 'crates/game/src/dungeon/battle/condition/callbacks.rs').read_text())
        self.assertEqual(evidence, (OUT / 'monster-conditions.tsv').read_text())

    def test_original(self):
        """直接调用未插桩的 getter、模式豁免和条件回调，验证字段与变化列。"""
        game = OriginalGameWindows()
        obj = game.manager
        self.assertEqual(game.call(0x7ae9c0, obj), obj + 0x2558)
        for mode in range(32):
            game.write(obj + 0x22dc, mode)
            self.assertEqual(game.call(0x500990, obj), int(mode in (5, 6, 7, 9, 10, 11, 12, 24)))
        for value in (0, 1, 2):
            game.write(obj + 0x3004, value)
            self.assertEqual(game.call(0x501790, obj), int(value == 1))
        for hp in (0, 2, -2):
            game.call(0x7dc0a0, obj, 0, hp)
            self.assertEqual(game.read(obj + 0x2576) & 255, int(hp != -2))
            game.call(0x815780, obj, 0, hp)
            self.assertEqual(game.read(obj + 0x258d) & 255, 1)
            self.assertEqual(game.read(obj + 0x25b4), 0 if hp == -2 else 0xffffffce)

    def test_template_copy(self):
        """5116E9 仅替换两个受保护整数的读取，核对复制区间和相邻的未复制开关。"""
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EBX, UC_X86_REG_ESP
        game = OriginalGameWindows()
        template, obj = game.manager, game.manager + 0x4000
        game.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for offset, value in ((0x6dc, 71), (0x6f0, 2), (0x6f4, 1), (0x6fc, 0x010101),
                              (0x704, 1), (0x710, 0x0101)):
            game.write(template + offset, value)
        game.cpu.reg_write(UC_X86_REG_ESI, template)
        game.cpu.reg_write(UC_X86_REG_EBX, obj)
        game.cpu.reg_write(UC_X86_REG_ESP, game.stack)
        game.cpu.emu_start(0x5116e9, 0x5117b4, count=100)
        self.assertEqual(game.read(obj + 0x2572) & 0xffffff, 0x010101)
        self.assertEqual(game.read(obj + 0x258e) & 0xffff, 0x0100)
        self.assertEqual(game.read(obj + 0x2594), 2)
        self.assertEqual(game.read(obj + 0x2598), 1)
        self.assertEqual(game.read(obj + 0x25a4), 1)
        self.assertEqual(game.read(obj + 0x25b0), 71)

    def test_resources(self):
        """核对原版全部登记项、所有可用图集及无效编号，任何新增缺口均须单独审核。"""
        from monster_act_objects import DUNGEON_IMAGES, inventory, load_sources, missing_table
        from audit_death_actions import registry
        from reference_pvf import Archive
        client = load_sources()['client']
        images, scripts, missing = inventory(client)
        monsters = registry(Archive.open(client / 'Script.pvf'), 'monster')
        self.assertEqual(len(monsters), 656)
        self.assertTrue(set(monsters.values()) <= scripts.keys())
        self.assertEqual(missing_table(missing), (OUT / 'monster-missing-assets.tsv').read_text())
        self.assertEqual(len({value for _, kind, value in missing if kind == 'PVF'}), 36)
        for group in DUNGEON_IMAGES:
            manifest = ROOT / 'dnf-client' / f'{group}-resources.json'
            report = json.loads(manifest.read_bytes())
            if group == 'dungeon-monster-objects':
                self.assertEqual(scripts, report['scripts'])
            images.difference_update(report['image_candidates'])
        self.assertFalse(images)

    def test_runtime(self):
        """实测双方实例、怪物攻击槽、寻路取样、派生类以及离屏绘制。"""
        for package, cases in (
            ('dnf-protocol', ['monster_message_words']),
            ('dnf-game', ['native_behavior_', 'breakable_vehicle_zealot', 'mob_attack_probability',
                          'mob_sight_and_attack_index', 'noirpera_targeting', 'noirpera_goliath',
                          'monster_salvo_lotus_']),
            ('dnf-client', ['monster_overhead_gauge_canvas', 'monster_guard_balloon_canvas']),
        ):
            result = subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', package,
                                     '--lib', '--', *cases], cwd=ROOT, check=True, stdout=subprocess.PIPE,
                                    text=True)
            for case in cases:
                self.assertIn(case, result.stdout)

    def test_original_guard(self):
        """隔离 7D7E50 的世界查询，用原分支观察模式请求，另执行 7D8390 的两次 x87 计算。"""
        import struct
        game = OriginalGameWindows()
        me, target = game.manager, game.manager + 0x4000
        table = game.manager + 0x5000
        game.write(me, table)
        game.write(target, table)
        game.write(me + 0x2430, target)
        game.write(me + 0x307c, 30, 60)

        def method(slot, code):
            """以本次对象的临时表提供输入字段，调用者仍为原映像。"""
            address = table + 0x1000 + slot * 8
            game.write(table + slot, address)
            game.cpu.mem_write(address, bytes.fromhex(code))

        game.cpu.mem_write(0x4a8e70, bytes.fromhex('b801000000c3'))
        method(0x23c, '8b4104c3')
        method(0x2c, '8b4424042341083b4424040f94c0c20400')
        method(8, '8b410cc20800')
        method(0x618, '8b442404894110c20400')
        game.cpu.mem_write(0x92b830, b'\xa1' + struct.pack('<I', me + 20) + b'\xc3')
        for state, flags, distance, roll, mode in (
            (8, 0x211, 99, 29, 22), (7, 0x111, 99, 30, 0), (8, 0x111, 100, 0, 0),
            (12, 0x211, 99, 0, 0), (12, 0x111, 99, 0, 22), (0, 0x111, 10, 0, 0),
        ):
            game.write(me + 12, distance, 0)
            game.write(target + 4, state, flags)
            game.write(me + 20, roll)
            game.call(0x7d7e50, me)
            self.assertEqual(game.read(me + 16), mode, (state, flags, distance, roll))

        # 共享伤害计算已完成，保留原版来源类别遍历、乘法、截断和防御判断。
        game.cpu.mem_write(0x5074e0, bytes.fromhex('b86d000000c21800'))
        game.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        game.write(target + 0x1f8, target + 0x100, target + 0x104)
        for state, category, expected in [(0, 18, 109), (0, 19, 436), (19, 18, 10), (19, 19, 43)]:
            game.write(me + 0x1e20, state)
            game.write(target + 0x100, category)
            self.assertEqual(game.call(0x7d8390, me, 0, 0, 0, target, 0, 0), expected)

    def test_original_speech(self):
        """实际执行 5041D0 的组、下标和死亡限制，将 +568 替换为文字指针记录。"""
        game = OriginalGameWindows()
        obj = game.manager
        table, items = obj + 0x5000, obj + 0x6000
        game.write(obj, table)
        game.write(items, 123, 456)
        for slot, code in ((0x400, '8b4104c3'), (0x98, '33c0c3'), (0x9c, '33c0c3'),
                           (0x44, '33c0c3'), (0x568, '8b442404894108c20400')):
            stub = table + 0x1000 + 4 * slot
            game.write(table + slot, stub)
            game.cpu.mem_write(stub, bytes.fromhex(code))
        game.cpu.mem_write(0xb30c10, bytes.fromhex('8b01c3'))
        for group in (22, 24):
            game.write(obj + 0x2708 + group * 16, items, items + 8)
        for group, index, dead, expected in [(24, 0, 0, 123), (24, 1, 0, 456), (24, 2, 0, 0),
                                              (24, 0, 1, 0), (22, 0, 1, 123), (23, 0, 0, 0)]:
            game.write(obj + 4, dead, 0)
            game.call(0x5041d0, obj, group, index)
            self.assertEqual(game.read(obj + 8), expected)

    def test_skeleton_modes(self):
        """保留 7D78F0 和派生第二次分派，模式写入、状态、坐标与随机输入由隔离对象提供。"""
        import struct
        game = OriginalGameWindows()
        me, target, table = game.manager, game.manager + 0x4000, game.manager + 0x5000
        game.write(me, table)
        game.write(target, table)
        game.write(me + 0x2430, target)
        game.write(me + 0x3080, 60)
        game.cpu.mem_write(0x50b180, b'\xc3')
        game.cpu.mem_write(0x92b830, b'\xa1' + struct.pack('<I', me + 20) + b'\xc3')
        for slot, code in ((0x23c, '8b4104c3'), (0x98, '8b4108c3'), (0xcc, '8b410cc3'),
                           (0x618, '8b4424048981dc220000c20400')):
            stub = table + 0x1000 + 4 * slot
            game.write(table + slot, stub)
            game.cpu.mem_write(stub, bytes.fromhex(code))
        for origin, target_x, right, roll, expected in (
            (13, 300, 1, 60, 13), (4, 300, 1, 60, 13), (22, 300, 1, 59, 4),
            (22, 300, 1, 60, 22), (22, 300, 0, 60, 5), (22, 250, 1, 60, 5),
            (22, 249, 0, 60, 22), (22, 249, 1, 0, 5),
        ):
            game.write(me + 4, 19, 250, right)
            game.write(me + 20, roll)
            game.write(target + 8, target_x)
            game.write(me + 0x22dc, origin)
            game.call(0x7d7cc0, me)
            self.assertEqual(game.read(me + 0x22dc), expected, (origin, target_x, right, roll))

    def test_jump_consumers(self):
        """执行状态 7 的真实虚表取值，截取主体、附层和攻击资料赋值参数，不模拟跳跃发动。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
        from audit_death_actions import registry
        from audit_monster_behavior import declarations
        from reference_pvf import Archive
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        factory = json.loads((OUT / 'monster-native-types.json').read_text())['monsters']
        game = OriginalGameWindows()
        me, table = game.manager, game.manager + 0x5000
        game.write(me, table)
        game.write(me + 0x1b14, 0x1234)
        game.write(me + 0x1bb4, 0x5678)
        for slot, code in ((0x508, 'c3'), (0xfc, '8b442404894104c20400'),
                           (0x10c, '8b442404894108c20400'), (0x1a4, '8b44240489410cc20400')):
            stub = table + 0x1000 + 4 * slot
            game.write(table + slot, stub)
            game.cpu.mem_write(stub, bytes.fromhex(code))
        counts = [0, 0]
        for index, path in registry(pvf, 'monster').items():
            mob = declarations(pvf.read(path))
            if '[jumpattack motion]' not in mob:
                continue
            counts[0] += 1
            counts[1] += int('[jumpattack info]' in mob)
            original = int(factory[str(index)]['vtable'], 16)
            for slot in (0x3a8, 0x3d0, 0x48c):
                game.write(table + slot, game.read(original + slot))
            game.write(me + 4, 0, 0, 0)
            game.write(game.stack + 8, 7)
            game.cpu.reg_write(UC_X86_REG_EBP, game.stack)
            game.cpu.reg_write(UC_X86_REG_ESI, me)
            game.cpu.reg_write(UC_X86_REG_ESP, game.stack - 0x80)
            game.cpu.emu_start(0x4ca148, 0x4cb7b1, count=100)
            self.assertEqual([game.read(me + i) for i in (4, 8, 12)], [0x1234, 0x5678, me+0x1be8], index)
        self.assertEqual(counts, [11, 10])

    def test_alert_classes(self):
        """核对所有 +38 和同族的次虚表。次虚表在主表前，由偏移 3008 的 RTTI 定位。"""
        game = OriginalGameWindows()
        rows = json.loads((OUT / 'monster-native-types.json').read_text())['monsters']
        counts = [0, 0, 0, 0]
        for index, row in rows.items():
            vt = int(row['vtable'], 16)
            ai = '.?AVCNAIMonster@@' in row['bases']
            self.assertEqual(game.read(vt + 0x38), 0x7abde0 if ai else 0x5fabd0, index)
            if ai:
                counts[0] += 1
                self.assertTrue(int(index))
                self.assertEqual((row['constructor'], game.read(vt+0x68c), game.read(vt+0x1a0)),
                                 ('7ACF30', 0x5113b0, 0x408fe0))
            for family, (name, check) in enumerate((('Tau', 0x7b1350), ('StarFish', 0x7b1320),
                                                      ('Zealot', 0x7b12f0)), 1):
                if f'.?AVCN{name}FriendShip@@' not in row['bases']:
                    continue
                counts[family] += 1
                second = next(a for a in range(vt-4, vt-48, -4) if game.read(a+4)==0x7b1380)
                self.assertEqual(game.read(game.read(second-4)+4), 0x3008)
                self.assertEqual((game.read(second+8), game.read(second+12)), (0x7b1220, check))
        self.assertEqual(counts, [270, 11, 5, 20])

    def test_original_alert(self):
        """在原 5069B0 枚举异队、领主及普通受体，原 501AA0 读回刚写出的六个 WORD。"""
        import struct
        game = OriginalGameWindows()
        source = game.manager
        receiver, other, boss, attacker, owner, old = [source + n * 0x4000 for n in range(1, 7)]
        world, stream, table, buf = [source + n * 0x4000 for n in (7, 8, 9, 11)]

        def method(slot, code):
            """构造世界和虚表边界，不替换原通知分支与换目标逻辑。"""
            addr = table + 0x1000 + slot * 8
            game.write(table + slot, addr)
            if isinstance(code, int):
                game.write(table + slot, code)
            else:
                game.cpu.mem_write(addr, bytes.fromhex(code))

        for address, kind, uid, team, rank in (
            (source, 0x211, 101, 12, 3), (receiver, 0x211, 102, 12, 0), (other, 0x211, 103, 13, 0),
            (boss, 0x211, 104, 12, 8), (attacker, 0x111, 11, 0, 0), (owner, 0x111, 22, 0, 0),
            (old, 0x111, 33, 0, 0),
        ):
            game.write(address, table, kind, uid, team, owner)
            game.write(address + 0xd4, world)
            game.write(address + 0x2268, rank)
        game.write(source + 0x2434, attacker)
        game.write(receiver + 0x4c8, owner)
        game.write(receiver + 0x2430, old)
        game.write(world + 0x90, world + 0x100, world + 0x110)
        game.write(world + 0x100, source, other, boss, receiver)
        game.write(0x108c6e8, stream)
        game.write(stream, table, buf)
        for slot, code in (
            (8, '33c0c20800'), (0x24, '8b51048b442404890283410404c20400'),
            (0x54, '8b51048b028b542404890283410404c20400'),
            (0x2c, 'b801000000c20400'), (0x38, 0x5fabd0),
            (0x40, '8b4104c3'), (0x44, '8b4108c3'), (0x16c, '8b4110c3'),
            (0x1d0, '8b410cc3'), (0x6cc, 0x503c70), (0x61c, 0x500990),
            (0x650, 0x503bf0), (0x46c, 'b801000000c20400'),
            (0x654, '8b442404898130240000c20400'), (0x63c, 0x503d50),
            (0x98, '8b4114c3'), (0x618, '8b4424048981dc220000c20400'),
            (0x56c, '8b442404894118c20800'),
        ):
            method(slot, code)
        game.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404c3'))
        game.cpu.mem_write(0x40fa20, b'\xc3')
        game.cpu.mem_write(0x4c34a0, bytes.fromhex('ff411cc20800'))
        game.cpu.mem_write(0x4c35d0, bytes.fromhex('ff411cc20800'))
        game.cpu.mem_write(0x51cc50, b'\xb8' + struct.pack('<I', attacker) + bytes.fromhex('c20800'))
        game.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        game.cpu.mem_write(0x92b830, b'\xa1' + struct.pack('<I', buf+32) + b'\xc3')
        game.write(receiver+20, 250)
        game.write(receiver+0x2558, 101)
        game.write(attacker+20, 300)
        game.call(0x5069b0, source)
        self.assertEqual(game.read(source+28), 1)
        self.assertEqual(game.read(stream+4), buf+24)
        self.assertEqual([game.read(buf+i*4) for i in range(6)], [0x211,102,22,11,0x111,11])
        for roll, speech in ((14,23),(15,0)):
            game.write(stream+4, buf+8)
            game.write(buf+32, roll)
            game.write(receiver+24, 0)
            game.call(0x501aa0, receiver)
            self.assertEqual(game.read(receiver+0x2430), attacker)
            self.assertEqual(game.read(receiver+0x22dc), 11)
            self.assertEqual(game.read(receiver+0x265c), 350)
            self.assertEqual(game.read(receiver+24), speech)
            self.assertEqual(game.read(receiver+28), 1)

        # 7B1380 另走世界 +10 的对象表。复用相同对象来测递增后严格大于上限的出口。
        method(0x2b8, '8bc1c3')
        method(0x60, '8b81d4000000c3')
        method(0x5d8, 0x7ae9b0)
        method(0x368, '8d8120010000c20400')
        method(0xc, 0x7b1350)
        game.write(source+0x3008, table)
        game.write(source+0x2448, 4, 9)
        game.write(receiver+0x1f8, receiver+0x300, receiver+0x304)
        game.write(receiver+0x300, 22)
        game.write(world+0x10, world+0x100, world+0x130)
        game.write(world+0x100, other, boss, *([receiver]*10))
        for level, count in ((4,5),(7,7),(9,9)):
            game.write(stream+4, buf)
            game.write(source+0x120, level)
            game.call(0x7b1380, source+0x3008, source, attacker)
            self.assertEqual(game.read(stream+4), buf+24*count)
            self.assertEqual([game.read(buf+i*4) for i in range(6)], [0x211,102,22,14,0x111,11])
        # 7B1220 不补选 9、10。处于豁免模式时在 501530 之前直接返回。
        game.write(receiver+0x2430, old)
        for mode, speech in ((9,0), (4,23)):
            game.write(receiver+0x22dc, mode)
            game.write(stream+4, buf+16)
            game.write(buf+32, 14)
            game.write(receiver+24, 0)
            game.call(0x7b1220, source+0x3008, receiver)
            self.assertEqual(game.read(receiver+24), speech)
            self.assertEqual(game.read(receiver+0x2430), old if mode == 9 else attacker)

    def test_original_skeleton_jump(self):
        """核对 11 个实际 +194、原槽资源及 7D8A10 的状态、帧门槛和 7D7AA0 的轴参数。"""
        from audit_death_actions import registry
        from audit_monster_behavior import declarations
        from reference_pvf import Archive
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP
        import struct
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        factory = json.loads((OUT / 'monster-native-types.json').read_text())['monsters']
        game = OriginalGameWindows()
        me = game.manager
        target, table, clip = me+0x4000, me+0x5000, me+0x8000
        game.write(me, table, 250, 180)
        game.write(target, table, 350, 280)
        game.write(me+0xd8, clip)
        game.write(me+0xc8, me+0x9000)
        game.cpu.mem_write(0x50d200, b'\xc3')
        game.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        game.cpu.mem_write(0x4a8e70, bytes.fromhex('b801000000c3'))
        game.cpu.mem_write(0x7d84f0, bytes.fromhex('33c0c20400'))
        game.cpu.mem_write(0x522b60, bytes.fromhex('8b4424048901c20400'))
        for slot, code in ((0x98, '8b4104c3'), (0x9c, '8b4108c3'), (0x1d8, '8b4424048b44810cc20400'),
                           (0x4b0, '8b4424048b54240889548114c21800'),
                           (0x4c4, '8b44240489411c8b442408894120c20c00')):
            addr = table + 0x1000 + slot * 4
            game.write(table + slot, addr)
            game.cpu.mem_write(addr, bytes.fromhex(code))

        def update(state, slot, frame, active):
            """截到下一段独立的槽开关更新，保留原版状态、动作、时间、缩放和截断。"""
            game.write(me + 0x1e20, state)
            game.write(me + 0x20dc, slot)
            game.write(me + 0x2430, target if active else 0)
            game.write(clip + 0xf8, frame)
            game.write(me + 20, 0, 0, 0, 0)
            game.write(me + 0x9000, 0)
            game.cpu.reg_write(UC_X86_REG_ESP, game.stack)
            game.cpu.reg_write(UC_X86_REG_ECX, me)
            game.cpu.emu_start(0x7d8a10, 0x7d8c83 if state == 8 and slot == 2 else 0x7d8db7, count=1500)
            self.assertIn(game.cpu.reg_read(UC_X86_REG_EIP), (0x7d8c83, 0x7d8db7))
            return tuple(game.read(me+offset) for offset in (20,24,28,32,0x9000))

        entries = set()
        for index,path in registry(pvf, 'monster').items():
            if '.?AVCNSkeleton@@' not in factory[str(index)]['bases']:
                continue
            mob = declarations(pvf.read(path))
            self.assertEqual(mob['[jumpattack motion]'][0][0], mob['[attack motion]'][0][2])
            if index != 1094:
                self.assertEqual(mob['[jumpattack info]'][0][0], mob['[attack info]'][0][2])
            vt = int(factory[str(index)]['vtable'],16)
            self.assertEqual([game.read(vt+s) for s in (0x6ac,0x62c,0x2a0)],
                             [0x50b660,0x7d8100 if index==1090 else 0x505800,0x4fc5b0],index)
            entry = game.read(vt+0x194)
            entries.add(entry)
            if entry != 0x7d8a10:
                data = bytes(game.cpu.mem_read(entry,0x500)).split(b'\xcc\xcc')[0]
                self.assertTrue(any(data[n] in (0xe8,0xe9)
                                    and entry+n+5+struct.unpack_from('<i',data,n+1)[0]==0x7d8a10
                                    for n in range(len(data)-4)),index)
            limit,rate = map(int,mob['[int data]'][0][:2])
            game.write(me+12,limit,rate)
            self.assertEqual(update(8,2,2,True),(rate//10,100,1,3,150),index)
        self.assertEqual(len(entries),9)
        for case in ((7,2,2),(8,1,2),(8,2,1)):
            self.assertEqual(update(*case,True),(0,0,0,0,0))
        self.assertEqual(update(8,2,2,False),(0,0,0,0,150))
        game.write(target + 4,-1000,-100)
        self.assertEqual(update(8,2,2,True),(limit,100,0,2,150))


        # 让原 50B660 的控制席枚举三行，仅第 2 号原槽通过 +62C，截到 +2A0 真实提交点。
        # 505800 的范围和三列概率另由 test_ai_attack_area 执行，此处只替换其返回值。
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EBP
        game.cpu.mem_write(0x505800, bytes.fromhex('837c2404020f94c0c20400'))
        game.cpu.mem_write(0x92b830, bytes.fromhex('33c0c3'))
        kinds = me + 0xb000
        game.write(me+0x2610, kinds, kinds+3*0x60)
        for n in range(3):
            game.write(kinds+n*0x60, 1)
        for check in (0x505800, 0x7d8100):
            game.write(table+0x62c, check)
            game.cpu.reg_write(UC_X86_REG_EBP, game.stack)
            game.cpu.reg_write(UC_X86_REG_ESP, game.stack-0x100)
            game.cpu.reg_write(UC_X86_REG_ESI, me)
            game.cpu.emu_start(0x50b76c,0x50b83f,count=3000)
            self.assertEqual(game.cpu.reg_read(UC_X86_REG_EIP),0x50b83f)
            sp = game.cpu.reg_read(UC_X86_REG_ESP)
            args = game.read(sp+4)
            self.assertEqual((game.read(sp),game.read(args+8)-game.read(args+4),game.read(game.read(args+4))),
                             (8,4,2))
