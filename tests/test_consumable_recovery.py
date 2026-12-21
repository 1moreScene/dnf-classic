"""本地原档、独立频道、临时数据库和离屏道具输入联合验证。"""
from contextlib import closing
import csv
import sqlite3
import struct
import subprocess
import unittest
from unittest.mock import patch

import test_dungeon_session as dungeon
from test_characters import ROOT
from test_equipment import right_click
from test_skill_quickslot import key
from reference_dungeon_exe import DungeonMachine, loading_data


class RecoveryPeer(dungeon.characters.Peer):
    """编译与离屏回放并行时，为临时账号注册和登录留出足够时间。"""

    def receive(self):
        """只延长本测试 Python 连接的读取超时，保留频道的全部断言。"""
        self.sock.settimeout(30)
        return super().receive()


class RecoveryChannel(unittest.TestCase):
    """复用首房加载流程，只操作本次创建的测试实例。"""
    for method in ('start', 'stop', 'tearDown', 'peer', 'ui', 'create', 'loading_peer'):
        locals()[method] = getattr(dungeon.DungeonSession, method)

    def setUp(self):
        """只替换本用例的独立协议测试端，结束时恢复原夹具。"""
        self.enterContext(patch.object(dungeon.characters, 'Peer', RecoveryPeer))
        dungeon.DungeonSession.setUp(self)

    def test_server(self):
        """加载期间、等级、复合效果、空间、旧快照与共享冷却拒绝，尾件删除和数据库一致。"""
        rows = [(3, 1000, 2), (41, 1001, 3), (42, 1002, 1), (43, 1171, 2), (44, 1074, 2), (45, 6516, 2)]
        rows.extend([(47, 8, 2), (48, 1032, 1), (49, 1085, 2)])
        peer, loading = self.loading_peer(materials=rows)
        currency, _ = loading_data(self.root, '加载校验')
        denied = (1, 47, bytes([0, 19, 0]))

        def use(slot, space=0, check=None):
            """用独立的原指令校验计算当前库存值。"""
            if check is None:
                value = DungeonMachine().inventory(currency, [], [(*r, None, 0) for r in rows], 0x5566)
                check = struct.pack('<I', value)
            peer.send(47, struct.pack('<HB', slot, space)+check)
            return peer.receive()

        self.assertEqual(use(3), denied)
        peer.send(40, loading)
        self.assertEqual(peer.receive(), (0, 30, b''))
        for slot, space in [(3, 1), (45, 0), (46, 0), (43, 0), (44, 0)]:
            self.assertEqual(use(slot, space), denied)
        self.assertEqual(use(3), (1, 47, bytes([1, 3, 0, 0])))
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (3, 1000, 1)))
        rows[0] = (3, 1000, 1)
        self.assertEqual(use(42, check=loading[:4]), denied)
        self.assertEqual(use(41), denied)
        self.assertEqual(use(42), (1, 47, bytes([1, 42, 0, 0])))
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<HI', body, 3)), (0, 14, (42, 0xffffffff)))
        rows.pop(2)
        # 雷米与精灵啤酒共享组 2，魔力果汁则可以连续使用。
        self.assertEqual(use(47), (1, 47, bytes([1, 47, 0, 0])))
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (47, 8, 1)))
        rows[-3] = (47, 8, 1)
        self.assertEqual(use(47), denied)
        self.assertEqual(use(48), denied)
        for left in (1, 0):
            self.assertEqual(use(49), (1, 47, bytes([1, 49, 0, 0])))
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, struct.unpack_from('<HI', body, 3)),
                             (0, 14, (49, 1085 if left else 0xffffffff)))
            if left:
                rows[-1] = (49, 1085, left)
            else:
                rows.pop()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot>=3 ORDER BY slot').fetchall(), rows)

    def test_input(self):
        """城镇不扣道具，首房快捷键和右键都等成功回包，连续使用同组只扣一次。"""
        self.check_input((1000, 1002, 1001), (1, 1))

    def test_food_input(self):
        """肉干与同组药剂共用冷却，右键可乐同时启动 HP 与 MP 恢复。"""
        self.check_input((1013, 7102, 1001), (2, 1))

    def test_derived_input(self):
        """快捷键使用雷米，右键尝试同组精灵啤酒，再右键使用魔力果汁。"""
        self.check_input((8, 1085, 1032), (1, 2))

    def test_remy_right_click(self):
        """先用普通 HP 药并验证同组拦截，再右键使用最后一件雷米。"""
        self.check_input((1000, 8, 1001), (2, 1))

    def check_input(self, ids, sounds):
        """按相同操作比较 STK 声明及物品工厂派生的恢复效果。"""
        self.create()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,?,? FROM characters', [(3,ids[0],2), (4,ids[1],1), (5,ids[2],2)])
        first = [key('Digit1', True), key('Digit1', False), dict(type='wait_server')]
        events = dungeon.gate_events()
        events[3:3] = first + [dict(type='checkpoint', name='town')]
        events += [dict(type='click', control='worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
                   dict(type='wait_server'), dict(type='tick', milliseconds=16)]
        events += first + right_click(158, 455) + right_click(128, 455)
        events += [dict(type='tick', milliseconds=250), dict(type='checkpoint', name='used')]
        states = self.ui(events, 'recovery')[0]['checkpoints']
        def bag(name):
            """只读取离屏客户端从频道收到的主背包快照。"""
            return states[name]['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual(bag('town')['3']['additional'], 2)
        self.assertEqual(bag('used')['3']['additional'], 1)
        self.assertNotIn('4', bag('used'))
        self.assertEqual(bag('used')['5']['additional'], 2)
        tags = [v['Play']['tag'] for v in states['used']['audio']['commands'] if 'Play' in v]
        for tag, count in zip(('HP_RECOVERED','MP_RECOVERED','ALERT_1'), (*sounds, 1)):
            self.assertEqual(tags.count(tag), count, tags)


class RecoveryRules(unittest.TestCase):
    """从独立 PVF 清单对比 Rust 实际开放集合。"""

    def test_tower_gate(self):
        """原 4C746E 读取塔内使用限制，原 483BE0 判区间，核对物品 24 例外和上下界。"""
        from test_monster_control import OriginalMaster
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP
        u = OriginalMaster()
        scene, dungeon, item = 0x2060000, 0x2061000, 0x2062000
        u.write(u.module + 0x100 + 0x8c, 0x2063000)
        u.cpu.mem_write(0x2063000, struct.pack('<BIB', 0xb8, scene, 0xc3))
        u.write(scene + 0x94, dungeon)
        u.write(item, u.table)
        u.write(u.table + 0x18, 0x2063100)
        u.cpu.mem_write(0x2063100, bytes.fromhex('8bc1 c3'))
        # 4C74B3 进入失败返回，4C74BD 继续其余资格检查。
        u.cpu.hook_add(UC_HOOK_CODE, lambda cpu, *_: cpu.emu_stop(), begin=0x4c74b3, end=0x4c74b3)
        for index in (8, 24, 6499, 6500, 6501, 6516, 6999, 7000):
            u.write(item + 8, index)
            for limited in (0, 1):
                u.write(dungeon + 0x284, limited)
                u.cpu.reg_write(UC_X86_REG_ESI, item)
                u.cpu.reg_write(UC_X86_REG_EDI, u.obj)
                u.cpu.reg_write(UC_X86_REG_ESP, u.stack)
                u.cpu.emu_start(0x4c746e, 0x4c74bd, count=80)
                expected = 0x4c74bd if not limited or index == 24 or 6500 <= index < 7000 else 0x4c74b3
                self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), expected, (index, limited))

    def test_factory(self):
        """从 5956A0 按编号分派到实际虚表，截取恢复构造参数，使用者 HP、MP 上限均为 1000。"""
        from test_monster_control import OriginalMaster
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_ESP
        u = OriginalMaster()
        item, effect = 0x2061000, 0x2062000
        u.write(effect, u.table)
        u.write(u.table + 0x50, 0x2063000)
        u.write(u.table + 0x244, 0x2063100)
        u.write(u.table + 0x420, 0x2063100)
        for address, code in [(0x58b240, '8bc1 c20400'), (0x47f700, 'c20c00'),
                              (0x2063000, 'c21c00'), (0x2063100, 'b8e8030000 c3'),
                              (0x472690, '8bc1 c21000'), (0x472880, '8bc1 c20c00')]:
            u.cpu.mem_write(address, bytes.fromhex(code))
        seen = []

        def observe(cpu, address, size, user):
            """区分 HP 的浮点参数和 MP 的整数参数，各自取紧随其后的持续毫秒。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            hp = address == 0x472690
            amount, duration = struct.unpack('<fI' if hp else '<iI', cpu.mem_read(sp + 4, 8))
            seen.append(('hp' if hp else 'mp', amount, duration))

        for address in (0x472690, 0x472880):
            u.cpu.hook_add(UC_HOOK_CODE, observe, begin=address, end=address)
        # 幸运糖果的两种结果都经过物品工厂和实际恢复构造。只控制随机入口的返回值。
        u.cpu.mem_write(0x92b830, b'\xa1' + struct.pack('<I', 0x2064000) + b'\xc3')
        for index, expected in [
            (8, [('hp', 300, 1000), ('mp', 300, 1000)]),
            (1085, [('mp', 299, 100)]),
            (6500, [('hp', 499, 100)]),
            (6501, [('mp', 499, 100)]),
            (7185, [('hp', 400, 1000)]),
            (7185, [('mp', 400, 1000)]),
            (7175, [('hp', 200, 1000), ('hp', 600, 300000)]),
            (7176, [('mp', 200, 1000), ('mp', 600, 300000)]),
        ]:
            seen.clear()
            u.write(0x2064000, 51 if expected[0][0] == 'hp' else 50)
            u.cpu.mem_write(0x401e80, struct.pack('<BIB', 0xb8, item, 0xc3))
            u.cpu.reg_write(UC_X86_REG_EBX, index)
            self.assertEqual(u.call(0x5956a0, 0), item, index)
            u.cpu.mem_write(0x401e80, struct.pack('<BIB', 0xb8, effect, 0xc3))
            u.call(u.read(u.read(item) + 0xc0), item, u.obj, 0, 0)
            self.assertEqual(seen, expected, index)

        # 7102 在构造派生物品前已经构造两个对象。保留工厂实参，在 592350 边界停止。
        seen.clear()
        u.cpu.hook_add(UC_HOOK_CODE, lambda cpu, *_: cpu.emu_stop(), begin=0x592350, end=0x592350)
        u.cpu.reg_write(UC_X86_REG_EBX, 7102)
        u.call(0x5956a0, 0)
        self.assertEqual(seen, [('hp', 500, 1000), ('mp', 300, 1000)])
        self.assertEqual(u.read(u.cpu.reg_read(UC_X86_REG_ESP)+16), 2)
        self.assertEqual(u.read(0xd36294+0xc0), 0x589b10)

    def test_my_status(self):
        """执行原判定与参数压栈，替换随机源，核对指定解除的返回分支。"""
        from test_monster_control import OriginalMaster
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESP
        u = OriginalMaster()
        m = u.cpu
        bp, item, data, values = u.stack, 0x2060000, 0x2061000, 0x2062000
        m.mem_write(0x92b830, b'\xa1'+struct.pack('<I', 0x2063000)+b'\xc3')
        m.hook_add(UC_HOOK_CODE, lambda cpu, *_: cpu.emu_stop(), begin=0x47f687, end=0x47f687)
        u.write(bp-0x10, item)
        u.write(bp+8, u.obj)
        u.write(item+0x148, data)
        u.write(data+4, values, values+12)
        for status, chance, duration, level in [(3, 5, 2000, 25), (8, 10, 5000, 40), (8, 100, 5000, 25)]:
            m.mem_write(values, struct.pack('<fff', 5, status, level))
            u.write(data+0x10, duration, chance)
            for roll in (chance-1, chance):
                if roll >= 100:
                    continue
                u.write(0x2063000, 100+roll)
                m.reg_write(UC_X86_REG_EBP, bp)
                m.reg_write(UC_X86_REG_ESP, bp-0x100)
                m.emu_start(0x47f51b, 0x47f6e3, count=200)
                self.assertEqual(m.reg_read(UC_X86_REG_EIP), 0x47f687 if roll < chance else 0x47f6e3)
                if roll < chance:
                    self.assertEqual(struct.unpack('<7I', m.mem_read(m.reg_read(UC_X86_REG_ESP), 28)),
                                     (status, level, u.obj, 0, duration, bp-0x30, 0))
        # 47F453 挂接指定解除后，两种虚表返回值均不通往 47F51B。
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EDI
        u.write(u.table+0x50, 0x2064000)
        u.write(u.table+0x58, 0x2064100)
        m.mem_write(0x2064000, bytes.fromhex('c21c00'))
        m.mem_write(0x2064100, b'\xa1'+struct.pack('<I', 0x2063000)+b'\xc3')
        for result, end in [(0, 0x47f6e3), (data, 0x47f48c)]:
            u.write(0x2063000, result)
            m.reg_write(UC_X86_REG_ESI, u.obj)
            m.reg_write(UC_X86_REG_EDI, item)
            m.reg_write(UC_X86_REG_ESP, bp-0x100)
            m.emu_start(0x47f453, end, count=30)
            self.assertEqual(m.reg_read(UC_X86_REG_EIP), end)

    def test_resources(self):
        """只读重建并核对两份资源包，独立解码每个 IMG 的全部帧。"""
        from recovery_resources import prepare
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        prepare(check=True)
        package = ROOT / 'dnf-client/ImagePacks2/recovery_sprite_common_commoneffect.npk'
        count = 0
        with package.open('rb') as stream:
            entries = read_index(stream, package.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe'))
            self.assertEqual(len(entries), 4)
            for entry in entries:
                stream.seek(entry['offset'])
                data = stream.read(entry['bytes'])
                img = parse_img(data)
                for index in range(len(img['frames'])):
                    decode_pixels(data, img, index)
                    count += 1
        self.assertEqual(count, 26)

    def test_all_status_visual(self):
        """按原 47F25A 的槽位分派实跑边界，all 跳过指定异常的粒子对象。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI
        m = DungeonMachine()
        for index, target in [(17, 0x47f266), (18, 0x47f51b), (19, 0x47f51b)]:
            m.cpu.reg_write(UC_X86_REG_EBP, m.bp)
            m.cpu.reg_write(UC_X86_REG_ESI, index)
            m.cpu.emu_start(0x47f25a, target, count=3)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), target)

    def test_percentage(self):
        """从原程序 HP、MP 两条换算指令开始，保留 C5C294 朝零取整的边界。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_FPCW
        for start, end in [(0x47e1cd, 0x47e1e0), (0x47e2cd, 0x47e2e0)]:
            m = DungeonMachine()
            for maximum, expected in [(100,19), (101,20), (1000,199), (827,165), (315,62)]:
                m.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
                m.write_i(m.bp+8, maximum)
                m.write_i(m.bp+12, 20)
                m.cpu.reg_write(UC_X86_REG_EBP, m.bp)
                m.cpu.reg_write(UC_X86_REG_ESP, m.bp-0x1000)
                m.cpu.emu_start(start, end, count=300)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), expected)

    def test_runtime(self):
        """覆盖真实角色、异常等级、累计恢复、同队消费和重复消息。"""
        with (ROOT/'docs/pvf-script/items/consumables.tsv').open(encoding='utf-8') as f:
            rows = list(csv.DictReader(f, delimiter='\t'))
        self.assertEqual(len(rows), 377)
        self.assertEqual(sum(row['范围']=='恢复' for row in rows), 118)
        self.assertEqual({int(r['编号']) for r in rows if r['范围']=='派生恢复'}, {8, 1085, 7102, 7185})
        self.assertEqual({int(r['编号']) for r in rows if r['范围']=='派生恢复 死亡之塔'}, {6500, 6501})
        result = subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                                 '--config', 'profile.dev.package.dnf-client.opt-level=0',
                                 'test', '--offline', '-p', 'dnf-client', '--lib',
                                 'consumable_recovery', '--', '--ignored', '--nocapture'],
                                cwd=ROOT, stdout=subprocess.PIPE, text=True, encoding='utf-8')
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn('dungeon::recovery_test::consumable_recovery ... ok', result.stdout)
