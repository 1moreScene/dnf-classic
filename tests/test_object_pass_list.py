"""执行本机 Citris-60 的通行名单登记、查询、注销和掉落坐标修复。"""
import hashlib
import json
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_object_pass import ObjectPassMachine
from test_character_world import case
from test_pvf import Archive, ROOT
from npk_img_probe import filename_key, read_index


class Machine(ObjectPassMachine):
    """保留真实碰撞函数和 ID 读取，只隔离不相关的基类通知、向量扩容和地图外部对象。"""

    def __init__(self):
        """预留两个名单与独立怪物表的存储，使用原版 4FC910 和 62F9F0 追加。"""
        super().__init__()
        self.cpu.mem_write(0x4a5fe0, bytes.fromhex("c20400"))
        self.cpu.mem_write(self.owner_table, bytes(self.cpu.mem_read(0xdf02ac, 0x398)))
        self.write_i(self.owner_table + 0x35c, 0x43ed10)
        self.write_i(self.owner, self.owner_table)
        self.xy = []
        self.cpu.hook_add(UC_HOOK_CODE, self.trace, begin=self.check_xy, end=self.check_xy)

    def trace(self, cpu, address, size, data):
        """记录原 523414 调用 +B8 时的真实候选坐标。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.xy.append((self.read_i(sp + 4), self.read_i(sp + 8)))
        cpu.reg_write(UC_X86_REG_EAX, int(self.xy[-1] != (104, 63)))

    def callback(self, cpu, address, size, data):
        """逐轴试验自备足迹回调，保留其余物理夹具接口。"""
        if address != self.check_xy:
            super().callback(cpu, address, size, data)

    def prepare(self, mask=0x21, mover=0, obstacle=2):
        """按原 OBJ 字符串赋值，模拟同一位置的两个有效实例。"""
        sample = case([110, 60, 0], 1, 1, 0)
        sample['obstacles'] = [dict(width=60, depth=30, position=[110, 60, 0],
                                    team=200, pass_type='[do not pass]')]
        self.install(sample)
        self.write_i(self.owner_table + 0xb8, 0x4f81e0)
        self.write_i(self.obj + 0x78, 0)
        for n, obj in enumerate((self.owner, self.member)):
            for i, offset in enumerate((0x4ac, 0x94c)):
                begin = self.code + 0x500 + n * 0x100 + i * 0x40
                self.cpu.mem_write(obj + offset, struct.pack('<III', begin, begin, begin + 32))
            self.write_i(obj + 0xbc, 25)
            self.write_i(obj + 0x95c, 25)
        self.write_i(self.owner + 0xb4, mask)
        self.write_i(self.owner + 0x524, mover)
        self.write_i(self.member + 0x524, obstacle)

    def invoke(self, pc, obj, *args, count=50000):
        """以原 thiscall 栈执行，返回 AL。"""
        self.cpu.mem_write(self.stack, struct.pack('<I' + 'I' * len(args), self.stop, *args))
        self.cpu.reg_write(UC_X86_REG_ECX, obj)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(pc, self.stop, count=count)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return bool(self.cpu.reg_read(UC_X86_REG_EAX) & 255)


class ObjectPassListTests(unittest.TestCase):
    """覆盖四个登记入口和实际碰撞消费者。"""

    @classmethod
    def setUpClass(cls):
        """同一份经 SHA-256 核验的原指令支持重复测试。"""
        cls.m = Machine()

    def test_registration(self):
        """类型和物件号都要正确，查询只比较指针。怪物另加人口表。"""
        m = self.m
        for pc, mask in ((0x625e00, 0x21), (0x6298e0, 0x211), (0x62f7c0, 0x211)):
            m.prepare(mask)
            for kind, uid in [(0x111, 25), (mask, 26), (mask, 25)]:
                m.write_i(m.owner + 0xb4, kind)
                m.write_i(m.owner + 0xbc, uid)
                m.invoke(pc, m.member, m.owner)
                match = kind == mask and uid == 25
                self.assertEqual(m.invoke(0x4fb560, m.member, m.owner), match)
                self.assertFalse(m.invoke(0x4fb560, m.member, m.member))
                self.assertEqual(m.read_i(m.member + 0x950) - m.read_i(m.member + 0x94c),
                                 4 if mask == 0x211 and match else 0)

    def test_two_sides(self):
        """任意一侧禁止通行即阻挡。清理一个指针后另一实例仍在。"""
        m = self.m
        m.prepare(mover=2)
        self.assertTrue(m.invoke(0x4fba80, m.owner, m.member))
        m.invoke(0x4fc910, m.member, m.owner)
        self.assertTrue(m.invoke(0x4fba80, m.owner, m.member))
        m.invoke(0x4fc910, m.owner, m.member)
        self.assertFalse(m.invoke(0x4fba80, m.owner, m.member))
        m.invoke(0x4fc910, m.member, m.member)
        m.invoke(0x4fbc00, m.member, m.owner)
        self.assertTrue(m.invoke(0x4fba80, m.owner, m.member))
        self.assertTrue(m.invoke(0x4fb560, m.member, m.member))
        m.prepare(0x211, obstacle=1)
        m.invoke(0x6298e0, m.member, m.owner)
        for height in (0, 30, 40):
            m.write_i(m.owner + 0x1f0, height)
            self.assertEqual(m.invoke(0x4fba80, m.owner, m.member), height == 0)

    def test_drop_passage(self):
        """4F81E0 真正执行 51C640 和地形消费者。CNItem 只被释放它的来源允许。"""
        m = self.m
        m.prepare(0x121)
        args = (0x4f81e0, m.owner, 110, 60, m.stack + 0x100)
        self.assertFalse(m.invoke(*args))
        m.invoke(0x4fc910, m.member, m.owner)
        self.assertTrue(m.invoke(*args))
        m.invoke(0x4fbc00, m.member, m.owner)
        self.assertFalse(m.invoke(*args))

    def test_drop_axes(self):
        """5232D3 对 X、Y 先读两个新坐标，再用 +24 回退受阻轴，随后重新取两个坐标。"""
        m = self.m
        m.xy.clear()
        m.write_i(m.owner_table + 0xb8, m.check_xy)
        ptl = m.code + 0x800
        m.write_i(ptl, 0xd22d94)
        m.cpu.mem_write(ptl + 0xa0, struct.pack('<iii', 104, 63, 17))
        m.write_i(m.obj + 0x74, m.owner)
        m.write_i(m.obj + 0x78, ptl)
        m.write_i(m.obj + 0x7c, 1)
        m.write_i(m.obj + 0x84, 1)
        frame = m.stack + 0x200
        m.cpu.mem_write(frame - 0x1c, struct.pack('<iii', 100, 60, 17))
        for reg, value in ((UC_X86_REG_ESI, m.obj), (UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, m.stack)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(0x5232d3, 0x523457, count=10000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x523457)
        self.assertEqual(m.xy, [(104, 63), (100, 63), (100, 63), (100, 63)])
        self.assertEqual(struct.unpack('<iii', m.cpu.mem_read(ptl + 0xa0, 12)), (100, 63, 17))
        self.assertEqual(m.read_i(m.obj + 0x84), 0x101)

    def test_monster_source_resources(self):
        """核对新增出生机关和怪物的真实声明，以及重封包目录和每段 IMG 的散列。"""
        directory = ROOT / 'dnf-client'
        manifest = json.loads((directory / 'dungeon-monster-sources-resources.json').read_text('utf-8'))
        archive = Archive.open(directory / 'Script.pvf')
        for path, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(archive.read(path)).hexdigest(), digest, path)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for package in manifest['packages']:
            source = directory / package['output']
            self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(), package['sha256'])
            with source.open('rb') as stream:
                rows = read_index(stream, source.stat().st_size, key)
                for row, entry in zip(rows, package['entries'], strict=True):
                    self.assertEqual(row, {k: entry[k] for k in row})
                    stream.seek(row['offset'])
                    digest = hashlib.sha256(stream.read(row['bytes'])).hexdigest()
                    self.assertEqual(digest, entry['sha256'])
                    self.assertIn(digest, [v['sha256'] for v in manifest['image_candidates'][row['path']]])

    def test_runtime(self):
        """使用真实 PVF，覆盖物件、掉落、怪物和收发路径。"""
        subprocess.run(['cargo', 'test', '--locked', '-p', 'dnf-game', '--lib',
                        '--quiet', '--', 'object_pass_list', 'breakable_device_creation'], cwd=ROOT, check=True)
