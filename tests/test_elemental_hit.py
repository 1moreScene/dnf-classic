"""隔离执行原版命中分派，独立复核包，再驱动同版本客户端的离屏战斗测试。"""
from pathlib import Path
from hashlib import sha256
import io
import json
import struct
import subprocess
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_EBX,
                              UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP)
from reference_npk import filename_key, read_index, parse_img
from version_manifest import load_sources
from elemental_hit_evidence import collect, REPORT, EXE, DEST, SOURCE, OUTPUT, ROOT, load_pe


class ElementalHit(unittest.TestCase):
    """独立验证位组合、无属性魔法、特殊命中类型和每次附加的顺序。"""

    def test_native(self):
        """替代红黑树迭代、宽串格式化与动画分配，运行两个完整元素分支。"""
        data = collect()
        self.assertEqual(data, json.loads(REPORT.read_text('utf8')))
        raw, _, _, off = load_pe(EXE)
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        for start, end in [(0x400000, 0x403000), (0x4a0000, 0x4a2000),
                           (0x4fb000, 0x4fc000), (0xa6c000, 0xa6d000)]:
            cpu.mem_map(start, end-start)
            if start != 0x400000:
                cpu.mem_write(start, raw[off(start):off(end)])
        cpu.mem_map(0x200000, 0x10000)
        atk, head, frame = 0x200000, 0x201000, 0x20c000
        def put(at, value):
            """写入夹具的原始小端字段。"""
            cpu.mem_write(at, struct.pack('<I', value))
        def get(at):
            """读取帧和参数中的原始四字节。"""
            return int.from_bytes(cpu.mem_read(at, 4), 'little')
        paths = []
        by_call = {int(row['push'], 16): row['path'] for row in data['layers']}
        def call(uc, address, size, _):
            """仅替代分支以外的调用，保留比较、跳转、参数和栈平衡。"""
            sp = uc.reg_read(UC_X86_REG_ESP)
            ret = get(sp)
            if address == 0xa6ca90:
                put(frame-8, get(get(frame-8)))
            elif address == 0x401cd0:
                paths.append(by_call[ret-22])
            else:
                self.assertEqual(get(sp+8), 0x3f800000)
                sp += 8
            uc.reg_write(UC_X86_REG_ESP, sp+4)
            uc.reg_write(UC_X86_REG_EIP, ret)
        for addr in (0xa6ca90, 0x401cd0, 0x4a0e90):
            cpu.hook_add(UC_HOOK_CODE, call, begin=addr, end=addr)
        for mask in range(16):
            for magic, kind in [(0, 1), (1, 0), (1, 3)]:
                ids = [i for i in range(4) if mask & (1 << i)]
                put(atk+0x40, head)
                put(atk+0x44, len(ids))
                put(atk+0x18, magic)
                put(atk+0x178, kind)
                prev = head
                for i in ids:
                    cur = head + 32*(i+1)
                    put(prev, cur)
                    put(cur+12, i)
                    prev = cur
                put(prev, head)
                cpu.reg_write(UC_X86_REG_EBP, frame)
                cpu.reg_write(UC_X86_REG_ESP, frame-0x300)
                cpu.reg_write(UC_X86_REG_EBX, atk)
                cpu.reg_write(UC_X86_REG_ESI, 2)
                put(frame+8, 2)
                cpu.emu_start(0x4fbf3a, 0x4fbfa4, count=500)
                flags = get(frame+8)
                neutral = not mask and magic and kind != 3
                self.assertEqual(flags, 2 | (mask << 5) | (0x200 if neutral else 0))
                paths.clear()
                put(frame+0x14, flags)
                cpu.reg_write(UC_X86_REG_EAX, flags)
                cpu.emu_start(0x4a0fce, 0x4a1216, count=600)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x4a1216)
                expected = [row['path'] for row in data['layers']
                            if any('/'+name+'_' in row['path'] and flags & (0x20 << n)
                                   for n, name in enumerate(('fire', 'water', 'dark', 'light', 'none')))]
                self.assertEqual(paths, expected)

    def test_map_boundary(self):
        """执行原物件默认字段初始化及 4905E0 的地图中心、空足迹分支。"""
        raw, _, _, off = load_pe(EXE)
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        for address in (0x43a000, 0x438000, 0x43d000, 0x43e000, 0x490000):
            cpu.mem_map(address, 0x1000)
            cpu.mem_write(address, raw[off(address):off(address + 0x1000)])
        cpu.mem_map(0x200000, 0x10000)
        actor, table, world, stack = 0x200000, 0x202000, 0x203000, 0x20f000
        def put(at, value):
            """写入模拟对象及地图布局。"""
            cpu.mem_write(at, struct.pack('<I', value))
        put(actor, table)
        put(world + 0x218, 0x204000)
        put(world + 0x21c, 0x204000 + 8*36)
        cpu.reg_write(UC_X86_REG_EBP, stack)
        cpu.reg_write(UC_X86_REG_EBX, 0)
        cpu.reg_write(UC_X86_REG_ESI, actor + 0x51c)
        put(actor + 0x538, 0xffffffff)
        cpu.emu_start(0x43d87a, 0x43d89e, count=32)
        self.assertEqual(cpu.mem_read(actor + 0x538, 2), bytes([1, 0]))
        # +35C 使用 CNShootingStar 虚表的原函数，其余调用只提供夹具坐标和尺寸。
        put(table + 0x35c, 0x43ed10)
        for slot in (0x2c, 0x98, 0x9c, 0x208, 0x20c):
            put(table + slot, 0x206000 + slot)
        def getter(uc, address, size, _):
            """模拟被动物件类型 21、世界坐标、零宽深及地图行数。"""
            sp = uc.reg_read(UC_X86_REG_ESP)
            ret, arg = struct.unpack('<II', uc.mem_read(sp, 8))
            values = {0x20602c: int(arg == 0x21), 0x206098: x, 0x20609c: 168, 0x438a80: 4}
            uc.reg_write(UC_X86_REG_EAX, values.get(address, 0) & 0xffffffff)
            uc.reg_write(UC_X86_REG_ESP, sp + (8 if address == 0x20602c else 4))
            uc.reg_write(UC_X86_REG_EIP, ret)
        for begin, end in [(0x206000, 0x206300), (0x438a80, 0x438a80), (0x43a220, 0x43a220)]:
            cpu.hook_add(UC_HOOK_CODE, getter, begin=begin, end=end)
        for bounded in (0, 1):
            cpu.mem_write(actor + 0x539, bytes([bounded]))
            for x in (-64, 0, 436, 8*224-1, 8*224):
                put(stack, 0x207000)
                put(stack+4, actor)
                cpu.reg_write(UC_X86_REG_ECX, world)
                cpu.reg_write(UC_X86_REG_ESP, stack)
                cpu.emu_start(0x4905e0, 0x207000, count=256)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x207000)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EAX) & 255, not bounded or 0 <= x < 8*224)

    def test_assets(self):
        """用独立目录读取器逐帧检查源包与新包的 IMG 正文。"""
        key = filename_key(EXE)
        def images(path):
            """以实际目录偏移读出每份图像。"""
            raw = path.read_bytes()
            return {i['path'].lower(): raw[i['offset']:i['offset']+i['bytes']]
                    for i in read_index(io.BytesIO(raw), len(raw), key)}
        source = images(load_sources()['client']/SOURCE)
        packed = images(DEST/OUTPUT)
        self.assertEqual(set(packed), {r['image'] for r in collect()['layers']})
        for name, content in packed.items():
            self.assertEqual(sha256(content).digest(), sha256(source[name]).digest())
            parse_img(content)

    def test_runtime(self):
        """执行分层像素对照、群怪测试和实际装备产生的陨石测试。"""
        result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client',
                                 '--lib', 'elemental_hit', '--', '--nocapture', '--test-threads=1'], cwd=ROOT,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        log = result.stdout.decode('utf8', 'replace')
        print(log)
        self.assertEqual(result.returncode, 0, log[-1500:])
        for name in ('elemental_hit_meteor', 'elemental_hit_layers', 'elemental_hit_contact',
                     'elemental_hit_raster_matches_sprite'):
            self.assertIn('::'+name+' ...', log)
        self.assertIn('4 passed', log)


if __name__ == '__main__':
    unittest.main()
