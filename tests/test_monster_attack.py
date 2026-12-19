"""核对原版的飞扑落地、投掷帧、冲刺定时器和攻击图集。"""
import hashlib
import json
import subprocess
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_npk import filename_key, read_index, sha256
from test_dungeon import Archive, EXT, PVF, ROOT, TOOL
from test_monster_control import OriginalMaster
from version_manifest import load_sources


class MonsterAttack(unittest.TestCase):
    """在隔离映像中执行指令，外部对象和受保护字段读取沿用控制者夹具。"""

    def setUp(self):
        """设置原成员对象、局部变量和栈顶。"""
        self.u = OriginalMaster()
        for reg, value in ((UC_X86_REG_ESI, self.u.obj), (UC_X86_REG_EDI, self.u.arr),
                           (UC_X86_REG_EBP, self.u.stack), (UC_X86_REG_ESP, self.u.stack - 0x500)):
            self.u.cpu.reg_write(reg, value)

    def test_landing(self):
        """执行各派生类落地分支，记录送往 4C9620 的定位帧。"""
        u = self.u
        for start, stop, frames in ((0x85bff6, 0x85c02f, [9, 9, 5]),
                                    (0x853cd6, 0x853d0f, [9, 9, 5]),
                                    (0x85d557, 0x85d59c, [9, 9, 5, 5])):
            for slot, frame in enumerate(frames, 1):
                u.write(u.arr, slot)
                u.cpu.emu_start(start, stop, count=64)
                self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), stop)
                self.assertEqual(u.read(u.cpu.reg_read(UC_X86_REG_ESP)), frame)

    def test_eye_frame(self):
        """只在等于六且尚未发射时进入取粒子分支。"""
        u = self.u
        for frame, used in ((5, 0), (6, 0), (6, 1), (7, 0)):
            u.write(u.arr + 0xf8, frame)
            u.write(u.obj + 0x301a, used)
            u.cpu.reg_write(UC_X86_REG_EAX, u.arr)
            stop = 0x83833f if frame == 6 and not used else 0x83835d
            u.cpu.emu_start(0x83832c, stop, count=9)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), stop)

    def test_dash_timer(self):
        """保留原除法、余数和定时器实参，替换随机入口。"""
        u = self.u
        u.write(u.obj + 0x10, 3000)
        for roll in (0, 299, 300, 1534):
            u.cpu.reg_write(UC_X86_REG_EAX, roll)
            u.cpu.reg_write(UC_X86_REG_ESP, u.stack - 0x500)
            u.cpu.emu_start(0x7aff57, 0x7aff71, count=20)
            sp = u.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual([u.read(sp + 4*i) for i in range(4)], [12, 0, 0, 3000 + roll % 300])

    def test_eye_package(self):
        """逐项核对脚本摘要、Rust 读取目录和来源 NPK 中的 IMG 原文。"""
        manifest = json.loads((PVF.parent / 'dungeon-monster-attacks-resources.json').read_bytes())
        pvf = Archive.open(PVF)
        for name, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(pvf.read(name)).hexdigest(), digest)
        package, = manifest['packages']
        entry, = package['entries']
        path = PVF.parent / package['output']
        self.assertEqual(sha256(path), package['sha256'])
        rust = json.loads(subprocess.check_output([TOOL.with_name('npk-tool' + EXT), 'list', path]))
        self.assertEqual([r['path'] for r in rust], ['sprite/monster/zombie/zeyeball.img'])
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for file in (path, load_sources()['client'] / 'ImagePacks2' / entry['source']):
            with file.open('rb') as stream:
                rows = read_index(stream, file.stat().st_size, key)
                row, = [r for r in rows if r['path'] == entry['path']]
                stream.seek(row['offset'])
                self.assertEqual(hashlib.sha256(stream.read(row['bytes'])).hexdigest(), entry['sha256'])

