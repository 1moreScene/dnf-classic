"""同版脚本、量子爆弹 ETC 缩放和刺弹炮分离。原逻辑在隔离的本机 x86 CPU 运行。"""
import os
from pathlib import Path
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                              UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                              UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_physics_exe import OriginalPhysics
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
ORIGINAL = Path(os.environ.get('CITRIS60', Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60'))


def values(text, tag):
    """读取整数标签，保留字段和单位原值。"""
    return list(map(int, text.split(f'[{tag}]')[1].split(f'[/{tag}]')[0].split()))


def path_for(pvf, table, key):
    """按编号查实际 LST，避免把职业和脚本路径写成同一份假设。"""
    entries = pvf.read(table).decode('cp949').lower().split()
    return table.split('/')[0] + '/' + dict(zip(entries[::2], entries[1::2]))[str(key)].strip('`')


def split_window(m, low, high, time, release):
    """执行 683B7C…683BA9，只替换角色 6FFA00 的发动键查询返回值。"""
    cpu = m.cpu
    m.write(m.manager + 0x884, low, high)
    cpu.reg_write(UC_X86_REG_ESI, m.manager)
    cpu.reg_write(UC_X86_REG_EDI, time)
    cpu.reg_write(UC_X86_REG_ESP, m.stack)
    m.write(m.manager + 0x1000, int(release))
    cpu.mem_write(0x6FFA00, struct.pack("<BIB", 0xA0, m.manager + 0x1000, 0xC3))

    def stop_before_return(cpu, address, size, user):
        """未到分离窗口时在原函数返回前停止，不执行调用者栈恢复。"""
        cpu.emu_stop()

    hook = cpu.hook_add(UC_HOOK_CODE, stop_before_return, begin=0x683FD7, end=0x683FD7)
    try:
        cpu.emu_start(0x683B7C, 0x683BA9, count=30)
    finally:
        cpu.hook_del(hook)
    return cpu.reg_read(UC_X86_REG_EIP) == 0x683BA9


def sub_angles(m, count, gravity):
    """在 683F2F 捕获每个实际 PTL。仅绕开发包调用，保留主循环加减、除法和取整。"""
    cpu = m.cpu
    obj = m.manager
    ptl = obj + 0x2000
    samples = []

    def capture(cpu, address, size, user):
        """读出母弹写入的角度与重力，跳过场景对象工厂和发包。"""
        samples.append((m.read(ptl + 0x4C), m.read(ptl + 0x48)))
        cpu.reg_write(UC_X86_REG_EIP, 0x683F5B)

    m.write(obj + 0x87C, 0, count)
    cpu.reg_write(UC_X86_REG_ESI, obj)
    cpu.reg_write(UC_X86_REG_EDI, ptl)
    cpu.reg_write(UC_X86_REG_ECX, gravity)
    cpu.reg_write(UC_X86_REG_EBP, m.stack)
    cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
    hook = cpu.hook_add(UC_HOOK_CODE, capture, begin=0x683F2F, end=0x683F2F)
    try:
        cpu.emu_start(0x683E90, 0x683F88, count=500)
    finally:
        cpu.hook_del(hook)
    return samples


class LauncherBomb(unittest.TestCase):
    """对照原客户端与项目脚本，在不同技能等级、技能列和发射数量下验证。"""

    @classmethod
    def setUpClass(cls):
        """加载实际 Archive 和固定哈希的原代码。"""
        cls.pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.exe = OriginalGameWindows()

    def test_assets(self):
        """核对施放和命中使用的 SKL、OBJ、PTL、ATK、ANI 与来源一致。"""
        if not (ORIGINAL / 'Script.pvf').exists():
            self.skipTest('请设置 CITRIS60 指向原版 Citris-60')
        original = Archive.open(ORIGINAL / 'Script.pvf')
        paths = {'character/gunner/particle/subweapon/stinger.ptl',
                 'passiveobject/character/gunner/particle/stingersub.ptl',
                 'passiveobject/character/gunner/particle/stingerdisjoint.ptl'}
        for key in (45, 75):
            path = path_for(self.pvf, 'skill/gunnerskill.lst', key)
            paths.add(path)
            skl = self.pvf.read(path).decode('cp949')
            self.assertEqual(int(skl.split('[growtype maximum level]')[1].split()[2]), 20)
            self.assertEqual(values(skl, 'skill fitness growtype'), [2])
            self.assertEqual(values(skl, 'consume item'), [3037, 1, 1])
            dungeon, pvp = skl.split('[dungeon]')[1].split('[pvp]')
            width = 7 if key == 45 else 3
            for data in (dungeon, pvp):
                head, *cells = values(data, 'level info')
                self.assertEqual((head, len(cells)), (width, width * 30))
            self.assertEqual('[static data]' in pvp, key == 45)
        for key in (48012, 22206, 22240, 22241):
            path = path_for(self.pvf, 'passiveobject/passiveobject.lst', key)
            paths.add(path)
            obj = self.pvf.read(path).decode('cp949').lower()
            paths.update(path.rsplit('/', 1)[0] + '/' + rel
                         for rel in re.findall(r'`([^`]+\.(?:ani|atk))`', obj))
        for path in sorted(paths):
            self.assertEqual(self.pvf.read(path), original.read(path), path)

    def test_stinger_packet_origin(self):
        """执行原 75 枪口、15 的 XYZ 序列化与接收落位，接收的本地运动向量预填不同值。"""
        m = OriginalPhysics()
        stack = m.stop + 0x5000
        ptl, wire, size, peer = [m.vector + i for i in (0x200, 0x300, 0x340, 0x400)]
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.obj + 8, m.table)
        m.write_i(peer, m.owner_table)
        for i, offset in enumerate([0x98, 0x9c, 0xa0, 0xcc]):
            addr = m.code + 0x400 + i * 16
            m.write_i(m.owner_table + offset, addr)
            m.cpu.mem_write(addr, b'\xa1' + struct.pack('<I', m.owner + 4 + i * 4) + b'\xc3')
        # 只替换虚表的字节流拷贝与向量存储。读取宽度、次数、顺序及坐标转换均执行原代码。
        m.write_i(0x108c6e8, m.owner)
        m.write_i(m.owner_table + 0x64, m.code + 0x500)
        m.write_i(m.owner_table + 0x10, m.code + 0x540)
        m.cpu.mem_write(m.code + 0x540, bytes.fromhex('8d4104c3'))
        m.cpu.mem_write(m.code + 0x500, bytes.fromhex('c20800'))
        reads = []

        def read_bytes(cpu, address, length, user):
            """代替封包缓冲区，将指定字节复制到原 93CDBB 所选位置。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            dest, count = m.read_i(sp + 4), m.read_i(sp + 8)
            cpu.mem_write(dest, bytes(cpu.mem_read(wire + sum(reads), count)))
            reads.append(count)

        m.cpu.hook_add(UC_HOOK_CODE, read_bytes, begin=m.code + 0x500, end=m.code + 0x500)
        for right in (0, 1):
            m.cpu.mem_write(m.owner + 4, struct.pack('<4i', 100, 270, 7, right))
            m.write_i(stack - 0x1c, 0)
            m.write_i(stack - 0x18, 0)
            m.cpu.reg_write(UC_X86_REG_EBP, stack)
            m.cpu.reg_write(UC_X86_REG_ESP, stack - 0x100)
            m.cpu.reg_write(UC_X86_REG_ESI, m.owner)
            m.cpu.reg_write(UC_X86_REG_EAX, ptl)
            m.cpu.emu_start(0x70fb8b, 0x70fc1d, count=100)
            self.assertEqual(m.read_i(m.cpu.reg_read(UC_X86_REG_ESP) + 12), ptl)
            expected = (221 if right else -21, 269, 170)
            self.assertEqual(struct.unpack('<3i', m.cpu.mem_read(ptl, 12)), expected)
            m.write_i(size, 0)
            m.cpu.reg_write(UC_X86_REG_EDI, ptl)
            m.cpu.reg_write(UC_X86_REG_ESI, wire)
            m.cpu.reg_write(UC_X86_REG_EDX, size)
            m.cpu.emu_start(0x93d012, 0x93d02b, count=30)
            self.assertEqual(m.read_i(size), 12)
            reads.clear()
            m.cpu.reg_write(UC_X86_REG_EBX, peer)
            m.cpu.emu_start(0x93cdbb, 0x93cdd7, count=100)
            self.assertEqual(reads, [4, 4, 4])
            m.cpu.mem_write(m.vector, struct.pack('<3f', 245, 241, 6))
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EDI, peer)
            m.cpu.emu_start(0x521ff4, 0x522028, count=100)
            self.assertEqual(struct.unpack('<3f', m.cpu.mem_read(m.vector, 12)), expected)

    def test_uranium(self):
        """用真实等级列和一个改动值执行原 68684B…686863，检查交给 ADDAC0 的浮点参数。"""
        m = self.exe
        skl = self.pvf.read('skill/gunner/uraniumbomb.skl').decode('cp949')
        for mode in ('dungeon', 'pvp'):
            info = values(skl.split(f'[{mode}]')[1], 'level info')
            for radius in [*info[6::info[0]], 417]:
                m.cpu.reg_write(UC_X86_REG_EBX, radius)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EDI, 0)
                m.cpu.emu_start(0x68684B, 0x686863, count=16)
                scale = struct.unpack('<f', m.cpu.mem_read(m.stack - 4, 4))[0]
                self.assertAlmostEqual(scale, radius * 0.0025, places=6)

    def test_stinger(self):
        """按原 PTL 的初始重力、SKL 的分离窗口执行两种松键分支，并改变时长和数量。"""
        skl = self.pvf.read('skill/gunner/stinger.skl').decode('cp949')
        _, _, low, high, count = values(skl, 'static data')
        ptl = self.pvf.read('passiveobject/character/gunner/particle/stingersub.ptl')
        gravity = int(ptl.decode('cp949').split('[gravity]')[1].split()[0])
        for start, stop, n in [(low, high, count), (135, 520, 3)]:
            for released in (False, True):
                for t in [start - 1, start, stop - 1, stop]:
                    self.assertEqual(split_window(self.exe, start, stop, t, released),
                                     t >= (start if released else stop))
            step = 360 // n
            self.assertEqual(sub_angles(self.exe, n, gravity),
                             [(90 + step // 3 + step * i, gravity - 150 * i) for i in range(n)])


if __name__ == '__main__':
    unittest.main()
