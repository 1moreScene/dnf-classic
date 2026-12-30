"""Citris-60 保护附加的隔离 CPU 分支与本地 NPK 导出验证。"""
import json
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from gunner_skill_resources import Archive, filename_key, read_index, sha
from priest_protection_resources import dependencies, resources


class PriestProtection(unittest.TestCase):
    """执行原始状态和物魔分支，避免以技能说明或本项目的结果作为原版证据。"""

    def test_fountain_lock(self):
        """5DE020 首次非正请求触发，复活等待期内连治疗也保存为一点。"""
        m = OriginalGameWindows()
        obj, value = m.manager, m.manager + 0x400
        for requested, expected, pending in [(1, 1, 0), (8, 8, 0), (0, 1, 1),
                                              (510, 1, 1), (-1000, 1, 1)]:
            m.write(value, requested)
            m.call(0x5DE020, obj, value, 0)
            self.assertEqual((m.read(value), m.read(obj+0xa8)), (expected, pending))

    def test_priest_check_skill_on(self):
        """75BDC0 查角色 +158、受体 +4 和有效位 +50，执行真实虚表，不替换查询入口。"""
        m = OriginalGameWindows()
        actor = m.manager
        vector, data, effect = (actor + i*0x1000 for i in (4, 5, 6))
        m.write(actor, 0xDF389C)
        m.write(actor+0x158, 1)
        m.write(actor+0x1B90, vector)
        m.write(vector + 4, data, data)
        m.write(data, effect)
        check = m.read(0xDF389C + 0x778)
        self.assertEqual(check, 0x75bdc0)
        self.assertEqual(m.call(check, actor, 22) & 255, 0)
        m.write(vector + 8, data+4)
        for table, category in [(0xDE4804, 0x48), (0xDE46C4, 0x26), (0xDE4764, 0x2d)]:
            m.write(effect, table)
            m.write(effect+0x5c, category)
            for enabled, owner, source, live, result in [
                    (0, actor, data, 1, 0), (1, data, actor, 1, 0),
                    (1, actor, actor, 0, 0), (1, actor, data, 1, 1),
                    (1, actor, actor, 1, 1)]:
                m.write(actor+0x158, enabled)
                m.write(effect+4, owner)
                m.write(effect+0x38, source)
                m.write(effect+0x50, live)
                self.assertEqual(m.call(check, actor, 22) & 255, result)
                self.assertEqual(m.call(check, actor, 20) & 255, 0)

    def test_physical_and_wind(self):
        """5DCD20 用整数 getter 和 +1A8 作为外部输入，执行模式和容量分支。"""
        m = OriginalGameWindows()
        obj, source, table, attack, value = (m.manager+i*0x1000 for i in range(5))
        m.write(source, table, attack)
        m.write(table+0x1a8, m.stop+0x100)
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for mode, capacity, kind, response in [(0, 10, 0, 1), (0, 10, 1, 0), (1, 10, 0, 1),
                                               (1, 10, 1, 1), (1, 0, 1, 0), (0, -1, 0, 0)]:
            m.write(obj+0x70, mode, capacity)
            m.write(attack+0x18, kind)
            m.write(value, 100)
            self.assertEqual(m.call(0x5DCD20, obj, value, source), response)
            self.assertEqual(m.read(value), 0 if response else 100)
        m.write(source+0xb8, 0x111, 12)
        self.assertEqual(m.call(0x408890, source), 0x0111000c)

    def test_share_caps(self):
        """5DD92D 至 5DD9C8 的实际浮点截断、两重上限和先减伤后查防御顺序。"""
        m = OriginalGameWindows()
        obj, value, caster, table, attack = (m.manager+i*0x1000 for i in range(5))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        m.write(table+0x240, m.stop+0x100)
        m.write(table+0x32c, m.stop+0x200)
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(m.stop+0x200, bytes.fromhex('8b442404c70032000000c20800'))
        m.cpu.mem_write(obj+0x98, struct.pack('<f', .30))
        for damage, hp, used, expected in [(7, 100, 0, 2), (100, 12, 0, 11), (1000, 1000, 11, 269)]:
            m.write(value, damage)
            m.write(caster, table, hp)
            m.write(obj+0x90, 280)
            m.write(obj+0xa0, used)
            m.write(m.stack+8, value, attack)
            m.write(m.stack-8, obj)
            for reg, n in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack-0x80),
                           (UC_X86_REG_ESI, obj), (UC_X86_REG_EDI, value), (UC_X86_REG_EBX, caster)]:
                m.cpu.reg_write(reg, n)
            m.cpu.emu_start(0x5DD92D, 0x5DD9C8, count=200)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x5DD9C8)
            self.assertEqual(m.read(value), damage-expected)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), 50*expected)

    def test_revenge_threshold(self):
        """5E0480 在生成物件前以两组独立阈值筛选，确认 +2D0 的实际目标。"""
        m = OriginalGameWindows()
        self.assertEqual(m.read(0xDF389C + 0x2d0), 0x4faa40)
        self.assertEqual(m.cpu.mem_read(0x5e0689, 5), bytes.fromhex('68cc5d0000'))
        m.write(m.manager + 0xe4, -1)
        m.cpu.mem_write(m.manager+0x80, struct.pack('<ff', 80., 15.))
        m.cpu.mem_write(m.stop, bytes.fromhex('ebfe'))
        for mode, roll, success in [(0, 799, True), (0, 800, False),
                                    (1, 1149, True), (1, 1150, False)]:
            m.write(m.stack, m.stop, mode, 0, roll)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX, m.manager)
            m.cpu.emu_start(0x5E0480, 0x5E04DC, count=160)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x5E04DC if success else m.stop)

    def test_revenge_attack_gate(self):
        """从 +24、+3C 执行至 5E0480。仅替换属性 getter、RTTI、受体查询和取样函数。"""
        m = OriginalGameWindows()
        obj, holder, attacker, table, attack, target, root = (m.manager+i*0x1000 for i in range(7))
        self.assertEqual(m.read(0xDE4764+0x24), 0x5e0880)
        self.assertEqual(m.read(0xDE4764+0x3c), 0x5e0790)
        self.assertEqual(m.cpu.mem_read(m.read(0xDE4764+0x14), 3), bytes.fromhex("c21000"))
        m.write(obj, 0xDE4764, holder)
        for actor in [holder, target, attacker]:
            m.write(actor, table, attack, root, 1, 100)
            m.write(actor+0x49e, 1)
        m.write(table+0x1a8, m.stop+0x100)
        m.write(table+0x2b8, m.stop+0x200)
        m.write(table+0x2c, m.stop+0x300)
        m.write(table+0x32c, m.stop+0x400)
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(m.stop+0x200, bytes.fromhex('8b4108c3'))
        m.cpu.mem_write(m.stop+0x300, bytes.fromhex('8b410cc20400'))
        m.cpu.mem_write(m.stop+0x400, bytes.fromhex('8b41108b5424048902c20800'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        m.cpu.mem_write(0x93f9d0, bytes.fromhex('8b442404c20800'))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex('8b4424048b4014c3'))
        calls = []
        def capture(cpu, _address, _size, _user):
            """记录原回调传入的模式、真实目标和随机取样编号，不执行创建。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append(tuple(m.read(sp+i) for i in (4, 8, 12)))
            cpu.emu_stop()
        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0x5e0480, end=0x5e0480)
        for stuck, weapon, reaction, attack_type, parent, damage_type, expected in [
            (0, 1, 0, 1, root, 0, True), (0, 0, 1, 1, root, 1, True),
            (1, 1, 0, 1, root, 0, False), (0, 0, 0, 1, root, 0, False),
            (0, 1, 0, 0, root, 0, False), (0, 1, 0, 1, 0, 0, False),
            (0, 1, 0, 1, root, 2, False)]:
            m.write(attack+0x18, attack_type, weapon)
            m.write(attack+0xec, reaction)
            m.write(attacker+8, parent)
            m.write(holder+0x4a0, damage_type)
            calls.clear()
            m.call(0x5e0880, obj, attacker, 0, stuck)
            self.assertEqual(calls, [(0, root, 0x18ca6a)] if expected else [])
        for source, bullet, flags, damage_type, defense, stuck, expected in [
            (holder, 0, 1, 0, 100, 0, True), (attacker, 1, 1, 0, 100, 0, True),
            (attacker, 0, 1, 0, 100, 0, False), (holder, 0, 0, 0, 100, 0, False),
            (holder, 0, 1, 2, 100, 0, False), (holder, 0, 1, 0, 0, 0, False),
            (holder, 0, 1, 0, 100, 1, False)]:
            m.write(source+20, bullet)
            m.write(target+12, flags, defense)
            m.write(target+0x4a0, damage_type)
            calls.clear()
            m.call(0x5e0790, obj, source, target, 0, stuck)
            self.assertEqual(calls, [(1, target, 0x18ca6b)] if expected else [])

    def test_fountain_angel_clock(self):
        """BD3000 实表、5DE0F0 双天使的起点与半周，以及 456910 每次为同一份 PTL 重启计时。"""
        m = OriginalGameWindows()
        m.write(0x1291af0, *(m.manager+0x10000+i*0x1000 for i in range(6)))
        for reg, val in ((UC_X86_REG_EAX, m.read(0x1291af8)),
                         (UC_X86_REG_ESI, m.read(0x1291af0)),
                         (UC_X86_REG_EDI, m.read(0x1291af4)),
                         (UC_X86_REG_EBP, m.stack+0x400), (UC_X86_REG_ESP, m.stack)):
            m.cpu.reg_write(reg, val)
        m.cpu.emu_start(0xbd2fd5, 0xbd3060, count=30000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xbd3060)
        obj, xy, receiver, emitter = (m.manager+i*0x1000 for i in range(4))
        m.write(obj+4, receiver)
        m.write(obj+0xb0, xy+12)
        m.cpu.mem_write(0xadb2a0, bytes.fromhex('8b4424048901c20400'))
        m.cpu.mem_write(0xbc3b90, bytes.fromhex('8b01c3'))
        for t, angle, stage, x, y, phase in [
                (0, 0, 0, 60, -130, 0), (0, 1, 0, -60, -130, 1000),
                (500, 0, 0, 0, -113, 500), (500, 1, 0, 0, -147, 1500),
                (1000, 0, 1, -35, -130, 1000), (1500, 1, 1, 0, -128, 500)]:
            m.write(receiver+0x80, t)
            m.write(obj+0xd4, 500, stage)
            m.call(0x5de0f0, obj, xy, xy+4, xy+8, angle, 2, t)
            self.assertEqual(struct.unpack("<iiII", m.cpu.mem_read(xy,16)), (x,y,1,phase))
        self.assertEqual([m.read(0xd1cc0c+i) for i in (12,40,92)], [0x456910,0x450d40,0x93bda0])
        m.cpu.mem_write(0xbc3c70, bytes.fromhex('c3'))
        for step in (0, 1):
            m.write(emitter+0x108, 1, 12, 100, 123, 4)
            m.call(0x456910, emitter, 0)
            self.assertEqual(struct.unpack("<IIffB", m.cpu.mem_read(emitter+0x108,17)),
                             (0, 0, 1., 1., 0))
            m.call(0x450d40, emitter, 41+step, 27, 9)
            self.assertEqual(m.read(emitter+0x20), 41+step)

    def test_resources(self):
        """核对目标脚本集合与已重打包的真实 NPK 目录，检查声音表七项。"""
        base = ROOT / 'dnf-client'
        pvf = Archive.open(base / 'Script.pvf')
        manifest = json.loads((base / 'priest-protection-resources.json').read_text())
        paths = dependencies(pvf)
        images, _, sounds = resources(pvf, base, paths)
        expected = {name: sha(pvf.read(name)) for name in paths}
        self.assertEqual({e['path'] for p in manifest['packages'] for e in p['entries']}, images)
        self.assertEqual({r['path']: r['sha256'] for r in manifest['scripts']}, expected)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for pack in manifest['packages']:
            path = base / pack['output']
            with path.open('rb') as f:
                actual = {v['path'] for v in read_index(f, path.stat().st_size, key)}
            self.assertEqual(actual, {v['path'] for v in pack['entries']})
        sound = json.loads((base / 'priest-protection-audio.json').read_text())
        self.assertEqual(set(sound['tags']), sounds)
