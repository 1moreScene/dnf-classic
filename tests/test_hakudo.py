"""核对犬人哈多的原版状态入口、PVF、两席和绘制回放。"""
import struct
import subprocess
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive
from version_manifest import load_sources


class Hakudo(unittest.TestCase):
    """对原版分支记录调用参数，不运行真实客户端。"""

    def test_original(self):
        """保留 879450 的槽位、控制权与次数判断以及变身参数构造。"""
        m = OriginalGameWindows()
        obj, table = m.manager, m.manager + 0x4000
        m.write(obj, table)
        for off in (0xd4, 0x114, 0x94, 0x30c0, 0x30c4):
            m.write(obj + off, obj)
        m.write(obj + 0xb8, 52)
        m.write(obj + 0x30cc, 1073, 1)
        m.write(obj + 0x3114, 150, 100, 200, 500)
        calls = []

        def capture(cpu, address, size, count):
            """在调用边界记录栈参数，状态向量另记每次插入值。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            values = [m.read(sp + 4 + 4*i) for i in range(count)]
            if address == 0x476490:
                values = [m.read(values[0])]
            calls.append((address, values))

        def boundary(address, value=0, pop=0, count=0):
            """外部虚接口返回受控值，原入口内部的比较和参数装配保持原样。"""
            m.cpu.mem_write(address, b'\xb8' + struct.pack('<I', value) + b'\xc2' + struct.pack('<H', pop))
            if count:
                m.cpu.hook_add(UC_HOOK_CODE, capture, count, begin=address, end=address)

        for off, value in [(0x98, 244), (0x9c, 357), (0xcc, 1), (0x388, 0)]:
            addr = table + 0x800 + 4 * off
            m.write(table + off, addr)
            boundary(addr, value)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('8b41 04 c3'))
        boundary(0x87a5e0, pop=16)
        boundary(0x4498c0, count=4)
        boundary(0x7b1700, pop=48, count=12)
        boundary(0x7b29b0, pop=4, count=1)
        boundary(0xbc3c70)
        boundary(0xbc3bf0, pop=8)
        m.write(obj + 0x20dc, 3)
        for controller in (0, 1):
            m.write(obj + 4, controller)
            for attempt in range(4):
                calls.clear()
                m.call(0x879450, obj, 8, 0, 0, 0)
                expected = [(0x4498c0, [0xe7e7fc, 0xffffffff, 0, 0])]
                if controller and attempt < 3:
                    expected.append((0x7b1700, [1, 1, 244, 357, 0, 0, 1, 1073, 52, 0, 0, 0]))
                self.assertEqual(calls, expected + [(0x7b29b0, [50])])
        m.write(obj + 4, 0)
        m.write(obj + 0x20dc, 4)
        m.write(obj + 0x3110, 1)
        m.write(table + 0x42c, table + 0x600)
        boundary(table + 0x600, pop=28, count=7)
        boundary(0x878fb0)
        m.cpu.mem_write(0x402320, bytes.fromhex('8b442404 8b00 8901 c20400'))
        boundary(0x476490, pop=4, count=1)
        boundary(0x4020f0)
        calls.clear()
        m.call(0x879450, obj, 8, 0, 0, 0)
        self.assertEqual([v[0] for a, v in calls if a == 0x476490], [0, 200, 0, 500])
        self.assertEqual(calls[-2][1][:5], [9, 30, obj, 1, 3000])
        self.assertEqual(calls[-1][1][0], 0xd4c990)
        self.assertEqual(m.read(obj + 0x3085) & 255, 1)

    def test_resources(self):
        """本地宽屏归档与原版逐文件核对，变犬和瞬移不以其他素材代替。"""
        a = Archive.open(load_sources()['client'] / 'Script.pvf')
        b = Archive.open(ROOT / 'dnf-client/Script.pvf')
        for path in ['monster/dog/dog.mob', 'monster/thief/hakudo.mob', 'monster/thief/tower_hakudo.mob',
                     'monster/thief/commonani/changeeffect.ani', 'monster/thief/attackinfo/attack_on_warp.atk',
                     *('monster/thief/hakudoanimation/' + f + '.ani' for f in
                       ['dogstay', 'dogmove', 'warpcloud', 'attack1', 'attack2', 'stay', 'move', 'holdreadymotion', 'holdmotion'])]:
            self.assertEqual(a.read(path), b.read(path), path)

    def test_replay(self):
        """两席结算、实际选招、到期、受击与原有抓取和法阵共用入口。"""
        cargo = ['cargo']
        for package in ('dnf-game', 'dnf-client'):
            for setting in ['opt-level=0', 'debug=0']:
                cargo.extend(['--config', f'profile.test.package.{package}.{setting}'])
        subprocess.run([*cargo, 'test', '--locked', '--offline', '-p', 'dnf-game', '-p', 'dnf-client',
                        '--lib', '--', 'hakudo', 'native_behavior_hold', 'native_behavior_counter_and_jump',
                        'native_behavior_warp', 'rebirth_zealot_summons'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
