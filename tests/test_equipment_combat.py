"""装备召唤与独立攻击对象。原指令只替换父对象属性和对象时钟等外部调用。"""
import hashlib
import json
import struct
import subprocess
import sys
import unittest
from reference_pvf import scene_revisions
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from exe_disasm import load_pe


def word(value):
    """按原 x86 数据宽度写入保护属性 getter 的返回值。"""
    return struct.pack('<I', value & 0xffffffff)


class EquipmentCombat(unittest.TestCase):
    """固定同一版 EXE、PVF、16 和 2E 的声明来源。"""

    @classmethod
    def setUpClass(cls):
        """沿用装备证据指纹，防止地址与脚本来自不同版本。"""
        cls.raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        cls.offset = staticmethod(offset)
        refs = json.loads((ROOT / 'docs/pvf-script/evidence/equipment-effects-exe.json').read_bytes())
        if hashlib.sha256(cls.raw).hexdigest().lower() != refs['exe_sha256'].lower():
            raise AssertionError('EXE 版本不匹配')
        if hashlib.sha256((ROOT / 'dnf-client/Script.pvf').read_bytes()).hexdigest().lower() not in scene_revisions(refs['pvf_sha256'].lower()):
            raise AssertionError('PVF 版本不匹配')

    def machine(self):
        """加载本次实际执行的代码页及两张原虚表，独立提供栈和测试对象。"""
        u = Uc(UC_ARCH_X86, UC_MODE_32)
        u.mem_map(0x100000, 0x40000)
        for page in (0x43e000, 0x4aa000, 0x4d0000, 0x4d1000, 0x7a8000,
                     0xd11000, 0xdf3000, 0xdf4000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        u.reg_write(UC_X86_REG_ESP, 0x13f000)
        return u

    def test_blind_regeneration(self):
        """502C20 执行原有目标、无目标及失明分支。用固定值替换属性读取和精英选项搜索。"""
        u = self.machine()
        for page in (0x502000, 0xc5c000, 0xd26000, 0xd2a000, 0xd20000, 0xf14000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        for page in (0x402000, 0x438000, 0x404000, 0x92b000, 0x1298000):
            u.mem_map(page, 4096)
        mob, vt, attr, cells = 0x100000, 0x104000, 0x106000, 0x110000
        u.mem_write(mob, word(vt))
        u.mem_write(0x1298bc8, word(cells))
        u.mem_write(cells + 0x44, word(cells + 0x100) + word(cells + 0x200))
        u.mem_write(0x402180, b'\x8b\x01\xc3')
        u.mem_write(0x438b60, b'\xd9\x01\xc3')
        u.mem_write(0x404540, b'\x8b\x44\x24\x04\x8b\x00\x89\x01\xc2\x04\x00')
        u.mem_write(0x92b4d0, b'\x31\xc0\xc3')
        for slot, code in [(0x368, b'\xb8' + word(attr) + b'\xc2\x04\x00'),
                           (0x244, b'\xb8' + word(1000) + b'\xc3'),
                           (0x36c, b'\xc2\x04\x00')]:
            u.mem_write(vt + slot, word(0x120000 + 8 * slot))
            u.mem_write(0x120000 + 8 * slot, code)
        u.mem_write(vt + 0x434, word(0x123000))
        u.mem_write(0x123000, b'\xa1' + word(0x124000) + b'\xc2\x04\x00')
        for kind in range(9):
            for rates, boss in [((0.125, 0.5), (144, 519)), ((-1., 1.), (169, 619)),
                                ((0., 0.), (19, 19))]:
                u.mem_write(mob + 0x2268, word(kind))
                u.mem_write(mob + 0x29ec, word(-1) * 2)
                for i, rate in enumerate(rates):
                    u.mem_write(mob + 0x2d58 + 8*i, struct.pack('<f', rate))
                for target, blind in [(0, 0), (0, 1), (1, 1), (1, 0)]:
                    u.mem_write(0x124000, word(blind))
                    u.mem_write(attr + 0x208, word(19))
                    u.mem_write(cells + 0x100, word(0))
                    u.mem_write(0x13f000, word(0x130000) + word(target) + word(0))
                    u.reg_write(UC_X86_REG_ESP, 0x13f000)
                    u.reg_write(UC_X86_REG_ECX, mob)
                    u.emu_start(0x502c20, 0x130000, count=500)
                    self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x130000)
                    pair = boss if kind in (3, 8) else (19, 19)
                    if kind in (0, 4, 5):
                        self.assertEqual(u.mem_read(cells + 0x100, 4), word(0))
                        self.assertEqual(u.mem_read(attr + 0x208, 4), word(19))
                    elif blind and not target:
                        self.assertEqual(u.mem_read(attr + 0x208, 4), word(pair[1] // 4))
                    else:
                        self.assertEqual(u.mem_read(cells + 0x100, 4), word((cells + 0x100) ^ pair[1-target]))

    def test_aura_active_actor(self):
        """从死亡位写入至 5783F2 的剔除检查。固定空间判定为已在半径内。"""
        u = self.machine()
        for page in (0x4bc000, 0x578000, 0x5e4000, 0x7a6000, 0xdfc000, 0xdfd000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        u.mem_map(0x402000, 4096)
        u.mem_map(0x1298000, 4096)
        origin, mob, vt, cells, module, aura = 0x100000, 0x108000, 0x10c000, 0x110000, 0x112000, 0x114000
        u.mem_write(0x1298bc8, word(cells))
        u.mem_write(cells + 0x44, word(cells + 0x100) + word(cells + 0x200))
        u.mem_write(cells + 0x100, word(cells + 0x100))
        u.mem_write(0x402180, b'\xa1' + word(cells + 0x100) + b'\x35' + word(cells + 0x100) + b'\xc3')
        for table in (0xdf48a4, 0xdfc77c, 0xdfce74):
            for index in range(9):
                self.assertEqual(u.mem_read(table + 0x1dc + index*4, 4), word(0x7a6c10 + index*32))
            for slot, fn in ((0x400, 0x7a6d30), (0x3fc, 0x4bcc30), (0x1d0, 0x43e3f0)):
                self.assertEqual(u.mem_read(table + slot, 4), word(fn))
                u.mem_write(vt + slot, word(fn))
        u.mem_write(origin, word(vt))
        u.mem_write(mob, word(vt))
        u.mem_write(vt + 0x434, word(0x120000))
        u.mem_write(0x120000, b'\x31\xc0\xc2\x04\x00')
        u.mem_write(module + 8, word(aura))
        u.mem_write(aura, word(0x122000))
        u.mem_write(aura - 0x6c, word(origin))
        u.mem_write(aura + 0x4cc, word(1))
        u.mem_write(aura + 0x4c4, word(1))
        u.mem_write(0x12200c, word(0x5e4af0) + word(0x120010))
        u.mem_write(0x120010, b'\xb0\x01\xc2\x04\x00')
        for dead in (0, 1, 1, 0):
            u.mem_write(0x13f000, word(0x130000) + word(dead))
            u.reg_write(UC_X86_REG_ESP, 0x13f000)
            u.reg_write(UC_X86_REG_ECX, mob)
            u.emu_start(0x4bcc30, 0x130000, count=600)
            self.assertEqual(u.mem_read(cells + 0x100, 4), word((cells + 0x100) ^ dead))
            for team in (0, 100, 101, 200, 204):
                u.mem_write(mob + 0x47c, word(team))
                u.reg_write(UC_X86_REG_ESP, 0x13f000)
                u.reg_write(UC_X86_REG_ESI, mob)
                u.reg_write(UC_X86_REG_EBX, module)
                u.emu_start(0x5783d4, 0x5783fc if not dead and not team else 0x578412, count=90)
                self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x5783fc if not dead and not team else 0x578412)

    def test_sunslasher_team(self):
        """8085 构造时装入怪物队伍，实际 15h 接收入口随后调直接父对象的队伍接口。"""
        u = self.machine()
        for page in (0x4ad000, 0x944000, 0xd4c000, 0xdf1000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        actor, obj, doc = 0x100000, 0x110000, 0x120000
        u.mem_write(obj, word(0xd4cb04))
        u.mem_write(doc + 0x64, word(100))
        u.reg_write(UC_X86_REG_ESI, obj)
        u.reg_write(UC_X86_REG_EDI, doc)
        u.emu_start(0x4ad9ce, 0x4ad9e1, count=30)
        self.assertEqual(u.mem_read(obj + 0x47c, 4), word(100))
        u.mem_write(actor, word(0xdf1844))
        for team in (0, 1):
            u.mem_write(actor + 0x47c, word(team))
            u.reg_write(UC_X86_REG_ESP, 0x13f000)
            u.reg_write(UC_X86_REG_EDI, obj)
            u.reg_write(UC_X86_REG_ECX, actor)
            u.emu_start(0x944e70, 0x4aa389, count=30)
            self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x4aa389)
            self.assertEqual(u.mem_read(obj + 0x47c, 4), word(team))

    def test_sunslasher_runtime(self):
        """穿真实光炎剑，对照左右发射、独立伤害、同号连段和双端回放。"""
        result = subprocess.run([
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
            '--config', 'profile.dev.package.dnf-pvf.opt-level=0',
            '--config', 'profile.dev.package.dnf-client.opt-level=0',
            'test', '--offline', '--locked', '-p', 'dnf-client', '--lib', 'equipment_sunslasher',
        ], cwd=ROOT, stdout=subprocess.PIPE, encoding='utf8')
        self.assertEqual(result.returncode, 0, result.stdout)
        for case in ('equipment_sunslasher_party', 'equipment_sunslasher_hit'):
            self.assertIn(f'::{case} ... ok', result.stdout)

    def test_parent_getters(self):
        """4AA360 先用九个独立值检查写入，再让真实 OBJ 虚表作为父对象复制给下一层。"""
        u = self.machine()
        actor, table, first, second = 0x100000, 0x101000, 0x110000, 0x120000
        u.mem_write(actor, word(table))
        values = [55, 123, 456, -4, 789, 45, 67, -8, 90]
        for i, (slot, value) in enumerate([(0x1d0, 0), (0x2bc, actor)] +
                                          [(0x1dc + 4*j, v) for j, v in enumerate(values)]):
            fn = 0x103000 + i * 16
            u.mem_write(table + slot, word(fn))
            u.mem_write(fn, bytes([0xb8]) + word(value) + bytes([0xc3]))
        for source, child in [(actor, first), (first, second)]:
            u.mem_write(child, word(0xd11ad4))
            u.mem_write(0x13f004, word(source))
            u.reg_write(UC_X86_REG_ESP, 0x13f000)
            u.reg_write(UC_X86_REG_ECX, child)
            u.emu_start(0x4aa360, 0x4aa438, count=300)
            self.assertEqual(u.mem_read(child + 0x528, 4), word(source))
            self.assertEqual(list(struct.unpack('<9i', u.mem_read(child + 0x7a4, 36))), values)
        self.assertEqual(u.mem_read(0xd11ad4 + 0x1a4, 4), word(0x4fd250))

    def test_attack_bonus(self):
        """执行 5B0470 整个分派和原取整，替代保护字段的存取和附加对象的 +A0 查询。"""
        u = self.machine()
        for page in (0x5b0000, 0x5b1000, 0xc5c000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        for page in (0x402000, 0x438000, 0x40f000):
            u.mem_map(page, 4096)
        u.mem_write(0x402180, b'\x8b\x01\xc3')
        u.mem_write(0x438b60, b'\xd9\x01\xc3')
        u.mem_write(0x40ff90, b'\x8b\x44\x24\x04\x8b\x00\x01\x01\xc2\x04\x00')
        outer, table, buf, attr = 0x100000, 0x101000, 0x110000, 0x120000
        u.mem_write(outer, word(table))
        u.mem_write(table + 0xa0, word(0x102000))
        u.mem_write(0x102000, b'\x31\xc0\xc3')
        rows = [(6, 1, 15.9), (7, 1, -3.9), (6, 1, 2.1), (7, 0, 80)]
        raw = b''.join(struct.pack('<i4xi4xf4x', *row) for row in rows)
        u.mem_write(outer + 0x74, word(buf) + word(buf + len(raw)))
        u.mem_write(buf, raw)
        u.mem_write(0x13f000, word(0x103000) + word(attr))
        u.reg_write(UC_X86_REG_ECX, outer)
        u.emu_start(0x5b0470, 0x103000, count=500)
        self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x103000)
        self.assertEqual(struct.unpack('<i12xi', u.mem_read(attr + 0x360, 20)), (17, -3))

    def test_apc_lifetime(self):
        """执行祭司 APC 的原时长 getter 和到期状态分支，时钟和当前状态由夹具给出。"""
        u = self.machine()
        actor, options = 0x110000, 0x120000
        u.mem_write(actor, word(0xdf389c))
        u.mem_write(actor + 0x3308, word(options))
        u.mem_write(options, bytes([1, 2, 0]) + word(30000))
        u.mem_map(0xbc3000, 4096)
        u.mem_map(0x402000, 4096)
        # 固定夹具指令，只更新其读取的内存，避免模拟器复用上一轮翻译的立即数。
        u.mem_write(0xbc3b90, bytes([0xa1]) + word(0x100000) + bytes([0xc3]))
        u.mem_write(0x402180, bytes([0xa1]) + word(0x100004) + bytes([0xc3]))
        u.hook_add(UC_HOOK_CODE, lambda cpu, *_: cpu.emu_stop(), begin=0x4d1040, end=0x4d1040)
        for elapsed in (29999, 30000, 30001):
            for state in range(15):
                u.mem_write(0x100000, word(elapsed) + word(state))
                u.reg_write(UC_X86_REG_ESI, actor)
                u.reg_write(UC_X86_REG_ESP, 0x13f000)
                u.emu_start(0x4d0fd5, 0x4d1054, count=150)
                self.assertIn(u.reg_read(UC_X86_REG_EIP), (0x4d1040, 0x4d1054))
                self.assertEqual(u.reg_read(UC_X86_REG_EIP) == 0x4d1040,
                                 elapsed >= 30000 and state in (0, 1, 2, 3, 9))

    def test_apc_death(self):
        """执行普通地下城 APC 死亡时长赋值，保留原随机函数、插值和整数截断。"""
        u = self.machine()
        for page in (0x43f000, 0xbc7000, 0xc5c000, 0x92b000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        actor, table = 0x110000, 0x120000
        u.mem_write(actor, word(table))
        for i, slot in enumerate((0x244, 0x44)):
            fn = 0x103000 + i * 16
            u.mem_write(table + slot, word(fn))
            u.mem_write(fn, b'\xa1' + word(0x100000 + i * 4) + b'\xc3')
        for hp, uid in ((1, 1), (24000, 1003), (123456, 65535)):
            u.mem_write(0x100000, word(hp) + word(uid))
            u.reg_write(UC_X86_REG_EBP, 0x13e000)
            u.reg_write(UC_X86_REG_ESI, actor)
            u.emu_start(0x4d1802, 0x4d1847, count=300)
            self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x4d1847)
            seed, value = hp * uid, 0
            for mask in (2047, 1023, 1023):
                seed = (seed * 0x41c64e6d + 0x3039) & 0xffffffff
                value = (value << 10) | ((seed >> 16) & mask)
            self.assertEqual(u.mem_read(actor + 0x318c, 4), word(100 + 150 * (value % 101) // 100))

    def test_apc_unsummon(self):
        """执行 18 的原分派、控制权分支、43F720 和取整，仅截获销毁调用和最终颜色写入。"""
        u = self.machine()
        for page in (0x4cf000, 0x43f000, 0xbc7000, 0xc5c000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        for page in (0x4a8000, 0x402000, 0xbc3000, 0x4a4000):
            u.mem_map(page, 4096)
        actor, table = 0x110000, 0x120000
        u.mem_write(actor, word(table))
        u.mem_write(table + 0x7e4, word(0x103000))
        u.mem_write(0x103000, b'\xff\x05' + word(0x100008) + b'\xc3')
        u.mem_write(0x4a8e70, b'\xa1' + word(0x100000) + b'\xc3')
        u.mem_write(0xbc3b90, b'\xa1' + word(0x100004) + b'\xc3')
        u.mem_write(0x402180, b'\xb8' + word(18) + b'\xc3')
        u.mem_write(0x4a4b30, b'\xa3' + word(0x10000c) + b'\xc2\x08\x00')
        for local in (0, 1):
            for elapsed, alpha in ((299, 255), (300, 255), (575, 127), (849, 0), (850, 0), (851, 0)):
                u.mem_write(0x100000, word(local) + word(elapsed) + word(0) + word(0xffffffff))
                u.reg_write(UC_X86_REG_ECX, actor + 0x1e20)
                u.reg_write(UC_X86_REG_ESI, actor)
                u.reg_write(UC_X86_REG_ESP, 0x13f000)
                u.emu_start(0x4cf142, 0x4cf24f, count=250)
                self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x4cf24f)
                self.assertEqual(u.mem_read(0x100008, 4), word(int(local and elapsed >= 850)))
                self.assertEqual(u.mem_read(0x10000f, 1)[0], alpha)

    def test_camouflage_target(self):
        """执行原 501ED0、7AB290 和目标 +51C，分别核对伪装、同队及保持距离的优先级。"""
        u = self.machine()
        for page in (0x501000, 0x7ab000, 0x7a6000, 0xd26000, 0xc5c000, 0x402000, 0xdfc000, 0xdfd000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off+4096])
        actor, target, profile, table = 0x110000, 0x120000, 0x125000, 0x128000
        u.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        for obj in (actor, target):
            u.mem_write(obj, word(table))
        u.mem_write(table + 0x1d0, word(0x101000))
        u.mem_write(0x101000, bytes.fromhex('8b4104 c3'))
        u.mem_write(table + 0x2c, word(0x101010))
        u.mem_write(0x101010, bytes.fromhex('b801000000 c20400'))
        u.mem_write(table + 8, word(0x101020))
        u.mem_write(0x101020, b'\xa1' + word(0x100000) + bytes.fromhex('c20800'))
        u.mem_write(table + 0x51c, word(0x7a6f80))
        u.mem_write(actor + 0x3008, word(profile))
        u.mem_write(actor + 0x2558, word(10))
        u.mem_write(profile + 0x248, word(10) + word(1500))
        for vt, entry in ((0xdfce74, 0x501ed0), (0xdf48a4, 0x7ab290)):
            self.assertEqual(u.mem_read(vt+0x46c, 4), word(entry))
            self.assertEqual(u.mem_read(vt+0x51c, 4), word(0x7a6f80))
            for keep in (-1, 500):
                u.mem_write(actor + 0x25fc, word(keep))
                for distance in (13, 14, 699, 700):
                    u.mem_write(0x100000, word(distance))
                    for team, hidden in ((0, 0), (100, 0), (0, 1), (100, 1)):
                        u.mem_write(target + 4, word(team))
                        u.mem_write(target + 0x2134, word(hidden))
                        u.mem_write(0x13f000, word(0x103000) + word(target))
                        u.reg_write(UC_X86_REG_ESP, 0x13f000)
                        u.reg_write(UC_X86_REG_ECX, actor)
                        u.emu_start(entry, 0x103000, count=200)
                        self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x103000)
                        limit = 699 if entry == 0x501ed0 and keep == 500 else 13
                        self.assertEqual(u.reg_read(UC_X86_REG_EAX) & 255,
                                         distance <= limit and not (team and hidden),
                                         (entry, keep, distance, team, hidden))

    def test_equipment_vision(self):
        """执行 APC 和脚本怪物各自的 +46C。提供同队、距离、AI 标记和异常查询。"""
        u = self.machine()
        for page in (0x4cd000, 0x7ab000, 0xd26000, 0xc5c000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        actor, target, profile, table = 0x110000, 0x120000, 0x125000, 0x128000
        for obj in (actor, target):
            u.mem_write(obj, word(table))
        for slot, addr, pop in ((8, 0x100000, 8), (0x34, 0x100004, 0),
                                (0x1d0, 0x100008, 0), (0x434, 0x10000c, 4)):
            code = 0x102000 + slot * 4
            u.mem_write(table + slot, word(code))
            u.mem_write(code, b'\xa1' + word(addr) + b'\xc2' + struct.pack('<H', pop))
        u.mem_write(actor + 0x3330, word(profile))
        u.mem_write(actor + 0x3008, word(profile))
        for vtable, entry in ((0xdf389c, 0x4cdc40), (0xdf48a4, 0x7ab290)):
            self.assertEqual(u.mem_read(vtable + 0x46c, 4), word(entry))
            for vision in (0, 500):
                u.mem_write(profile + 0x248, word(vision) + word(1500))
                for blind in (0, 1):
                    for distance in (13, 14, 699, 700):
                        u.mem_write(0x100000, word(distance) + word(1) + word(0) + word(blind))
                        u.mem_write(0x13f000, word(0x103000) + word(target))
                        u.reg_write(UC_X86_REG_ESP, 0x13f000)
                        u.reg_write(UC_X86_REG_ECX, actor)
                        u.emu_start(entry, 0x103000, count=200)
                        self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x103000)
                        expected = distance <= 13 if blind and entry == 0x4cdc40 else not vision or distance <= 699
                        self.assertEqual(u.reg_read(UC_X86_REG_EAX) & 255, expected,
                                         (entry, vision, blind, distance))

    def test_apc_driver_damage(self):
        """从 24002 的 OBJ 读取 ATK，在原 8A19D0 安装后执行 4FD2C0 的实际伤害门。"""
        from reference_attack_info_exe import OriginalAttackInfo
        from test_character_attack_info import source_tokens
        from test_dungeon import Archive, PVF
        from audit_death_actions import registry, relative

        pvf = Archive.open(PVF)
        obj = registry(pvf, "passiveobject")[24002]
        tokens = source_tokens(pvf.read(obj))
        path = relative(obj, tokens[tokens.index("[attack info]") + 1])
        original = OriginalAttackInfo()
        # 技能夹具使用裸浮点输入，ATK 已安装完整字段，因此恢复原浮点 getter 的入口。
        off = self.offset(0x438b60)
        original.cpu.mem_write(0x438b60, self.raw[off:self.offset(0x438bcc)])
        original.install(source_tokens(pvf.read(path)))
        installed = original.snapshot()
        self.assertEqual(installed["lift_up"], 250)
        self.assertNotEqual(installed["damage_reaction"], 0)
        self.assertEqual(original.call(0x4700d0, [], receiver=original.attack), 0)
        for tag, value in (("[weapon damage apply]", 1), ("[damage]", 1.0), ("[absolute damage]", 1)):
            original.install([tag, value])
            self.assertEqual(original.call(0x4700d0, [], receiver=original.attack), 1, tag)

    def test_apc_driver_frames(self):
        """运行 27 的两段帧检查和 24002 的原计时。仅替换对象创建、时钟和状态请求。"""
        u = self.machine()
        for page in (0x762000, 0x767000, 0x6b3000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off+4096])
        for page in (0x757000, 0x766000, 0xbc3000):
            u.mem_map(page, 4096)
        actor, table, motion = 0x110000, 0x120000, 0x121000
        u.mem_write(actor, word(table))
        u.mem_write(actor + 0xd8, word(motion))
        u.mem_write(table + 0x2a0, word(0x103000))
        u.mem_write(0x103000, b'\x8b\x44\x24\x04\xa3' + word(0x100000) + b'\xc2\x14\x00')
        u.mem_write(0x757d80, b'\xff\x05' + word(0x100004) + b'\xc2\x08\x00')
        u.mem_write(0xbc3b90, b'\x8b\x01\xc3')
        u.mem_write(0x4aae90, b'\xc3')
        u.reg_write(UC_X86_REG_ESI, actor)
        u.reg_write(UC_X86_REG_EDI, 0)
        u.reg_write(UC_X86_REG_EBX, 3)
        for frame in (0, 2, 3, 3, 4, 5, 6):
            u.mem_write(0x100000, word(-1))
            u.mem_write(motion + 0xf8, word(frame))
            u.emu_start(0x7627eb, 0x766f3f, count=60)
            self.assertEqual(u.mem_read(0x100004, 4), word(frame >= 3))
            u.emu_start(0x767c39, 0x767d40, count=60)
            self.assertEqual(u.mem_read(0x100000, 4), word(0 if frame >= 5 else -1))
        u.mem_write(actor + 0x7f4, word(2))
        for phase in (0, 1):
            u.mem_write(actor + 0x890, bytes([phase]))
            for elapsed in (0, 69, 70):
                u.mem_write(0x100000, word(-1))
                u.mem_write(actor + 0x50, word(elapsed))
                u.mem_write(0x13f000, word(0x103020))
                u.reg_write(UC_X86_REG_ESP, 0x13f000)
                u.reg_write(UC_X86_REG_ECX, actor)
                u.emu_start(0x6b3440, 0x103020, count=80)
                self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x103020)
                self.assertEqual(u.mem_read(0x100000, 4), word(3 if elapsed >= 70 * phase else -1))

    def test_contact_creation(self):
        """原构造初值和 69AE40 共同给出空附加数据火球的派生参数，只截获 4FA3A0。"""
        u = self.machine()
        for page in (0x69a000, 0xc5c000, 0xdc6000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        for page in (0xfc5000, 0x4fa000):
            u.mem_map(page, 4096)
        obj, table, owner, data, stop = 0x101000, 0x102000, 0x103000, 0x104000, 0x105000
        u.mem_write(obj, word(table))
        u.mem_write(table + 0xcc, word(0x106000))
        u.mem_write(0x106000, bytes.fromhex('b801000000c3'))
        u.mem_write(obj + 0x528, word(owner))
        u.mem_write(0xfc5cac, word(4) + word(data))
        u.mem_write(0x13f000, word(stop))
        u.reg_write(UC_X86_REG_ECX, obj)
        u.emu_start(0x69ada0, stop, count=30)
        u.reg_write(UC_X86_REG_ECX, obj)
        u.mem_write(0x13f004, word(stop) + struct.pack('<3i', 205, 65, 35))
        u.emu_start(0x69ae40, 0x4fa3a0, count=180)
        self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x4fa3a0)
        args = struct.unpack('<12I', u.mem_read(u.reg_read(UC_X86_REG_ESP) + 4, 48))
        self.assertEqual(args, (owner, 23016, 0, 205, 65, 35, 1, 0, 4, data, 0, 0))
        self.assertEqual(bytes(u.mem_read(data, 4)), bytes([60, 0, 0, 0]))

    def test_wear(self):
        """执行技能耐久的两次截断、武器修正和严格小于边界，替换保护值读写与时钟。"""
        u = self.machine()
        for page in (0x4de000, 0x4df000, 0x45c000, 0xc5c000, 0xd16000):
            u.mem_map(page, 4096)
            off = self.offset(page)
            u.mem_write(page, self.raw[off:off + 4096])
        for page in (0x402000, 0x438000, 0x1092000, 0x92b000):
            u.mem_map(page, 4096)
        u.mem_write(0x402180, bytes.fromhex('8b01c3'))
        u.mem_write(0x438b60, bytes.fromhex('d901c3'))
        u.mem_write(0x10923b0, word(1000))
        u.mem_write(0x10923b8, struct.pack('<f', 0.6))
        actor, table, skill, kind, frame = 0x101000, 0x102000, 0x104000, 0x105000, 0x13e000
        u.mem_write(actor, word(table))
        for offset, code, rate in ((0x6cc, 0x106000, 0.2), (0x6d0, 0x106010, -0.95)):
            u.mem_write(table + offset, word(code))
            u.mem_write(code, bytes.fromhex('d905') + word(code + 8) + b'\xc3')
            u.mem_write(code + 8, struct.pack('<f', rate))
        for effect, expected in enumerate((12, 14, 0)):
            u.mem_write(kind, word(effect))
            u.mem_write(skill + 0x1b0, word(20))
            u.mem_write(frame + 4, word(0x103000))
            for reg, val in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, kind), (UC_X86_REG_EAX, skill),
                             (UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame - 12)):
                u.reg_write(reg, val)
            u.emu_start(0x4defad, 0x103000, count=160)
            self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x103000)
            self.assertEqual(u.reg_read(UC_X86_REG_EAX), expected)
        u.mem_write(0x92b830, b'\xa1' + word(0x107000) + b'\xc3')
        for rate in (7, 8, 20):
            for roll in (rate - 1, rate, rate + 1000):
                u.mem_write(0x107000, word(roll))
                u.reg_write(UC_X86_REG_ESI, rate)
                u.emu_start(0x45ca0e, 0x45ca24, count=10)
                self.assertEqual(u.reg_read(UC_X86_REG_EIP), 0x45ca24 if roll % 1000 < rate else 0x45caa0)

    def test_runtime(self):
        """走正式 Rust 对象安装、角色属性重算、组队回放和怪物控制权测试。"""
        for name, cases in (
                ('equipment_armor_delayed_sync', ('equipment_armor_delayed_sync',)),
                ('equipment_wear_callbacks', ('equipment_wear_callbacks',)),
                ('equipment_object_', ('equipment_object_catalog', 'equipment_object_contact_child',
                                        'equipment_object_vine', 'equipment_object_simultaneous',
                                        'equipment_object_inheritance', 'equipment_object_inheritance_act',
                                        'equipment_object_inheritance_cypher', 'equipment_object_inheritance_removed')),
                ('summon_', ('equipment_summon_party', 'equipment_summon_mage', 'equipment_summon_templates',
                             'equipment_summon_auras', 'equipment_summon_confuse', 'equipment_summon_visibility',
                             'equipment_summon_act', 'equipment_summon_act_kill', 'equipment_summon_regeneration',
                             'equipment_summon_blind', 'equipment_summon_tackle_transfer',
                             'equipment_summon_projectile_contacts',
                             'equipment_summon_apc_encounter',
                             'equipment_summon_apc_driver'))):
            result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', name],
                                    cwd=ROOT, stdout=subprocess.PIPE, encoding='utf8', check=True)
            for case in cases:
                self.assertIn(f'::{case} ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
