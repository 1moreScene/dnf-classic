"""离屏验证两个波动阵的本地原版指令、素材与角色流程。"""
import hashlib
import json
import struct
import subprocess
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EDX,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_physics_exe import OriginalPhysics, ROOT
from reference_pvf import Archive


class WaveArea(unittest.TestCase):
    """复用本地 Citris-60 映像和测试提供的独立 PVF 读取器。"""

    def test_resources(self):
        """按 ANI 清单与重封包散列核查资源，不联网获取任何文件。"""
        client = ROOT / 'dnf-client'
        data = json.loads((client / 'wavearea-resources.json').read_bytes())
        self.assertEqual(data['exe_sha256'], hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest())
        pvf = Archive.open(client / 'Script.pvf')
        self.assertEqual(len(data['packages']), 2)
        self.assertEqual(sum(len(p['entries']) for p in data['packages']), 16)
        for pack in data['packages']:
            self.assertEqual(hashlib.sha256((client / pack['output']).read_bytes()).hexdigest(), pack['sha256'])
        for script in data['scripts']:
            self.assertEqual(hashlib.sha256(pvf.read(script['path'])).hexdigest(), script['sha256'])

    def test_empty_shock_area(self):
        """78398E 的空表直接跳到清理，非空时才进入遍历并准备 20021 的创建数据。"""
        m = OriginalPhysics()
        m.cpu.reg_write(UC_X86_REG_EBP, m.vector)
        m.write_i(m.vector - 0x40, m.table)
        for first, address in [(m.table, 0x783c27), (m.obj, 0x7839a4)]:
            m.write_i(m.table, first)
            m.cpu.emu_start(0x78398e, address, count=6)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), address)

    def test_target_body_height(self):
        """保留原 +F0 取值和三处计算，只替换坐标读取与传入对象。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0xf0, m.read_i(0xdf1844 + 0xf0))
        self.assertEqual(m.read_i(m.owner_table + 0xf0), 0x4086e0)
        for axis, value in enumerate((475, 205, 12)):
            addr = m.code + 0x400 + 16 * axis
            m.write_i(m.owner_table + 0x98 + 4 * axis, addr)
            cpu.mem_write(addr, b'\xb8' + struct.pack('<i', value) + b'\xc3')
            m.write_i(m.vector + 8 + 4 * axis, m.vector + 0x100 + 4 * axis)
        stack = m.stop + 0x5000
        cpu.reg_write(UC_X86_REG_EBP, m.vector)
        m.write_i(m.obj + 4, m.owner)
        m.write_i(m.obj + 0xac, 130)
        for height in (0, 95, 104, 200):
            m.write_i(m.owner + 0x15c, height)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_ESI, m.owner)
            cpu.emu_start(0x64b96b, 0x64b9ac, count=50)
            target = (475, 205, 12 + height // 2)
            self.assertEqual(struct.unpack('<3i', cpu.mem_read(m.vector + 0x100, 12)), target)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_EAX, m.owner)
            cpu.emu_start(0x647ef9, 0x647f36, count=50)
            self.assertEqual(struct.unpack('<3i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP), 12)), target)
            cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.write_i(m.vector - 8, m.owner)
            cpu.emu_start(0x5c5758, 0x5c577a, count=50)
            self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), 130 - height // 2)

    def test_damage_area(self):
        """只替换主动画与发射器存储，执行 5AF5C6 的高度、左右边距取大和倍乘。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj + 4, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0xf0, 0x4086e0)
        m.write_i(m.owner + 0x15c, 95)
        m.write_i(m.owner_table + 0x394, m.code + 0x400)
        cpu.mem_write(m.code + 0x400, b'\xa1' + struct.pack('<I', m.vector + 80) + b'\xc3')
        emitter = m.obj + 0x1000
        m.write_i(emitter, m.table)
        m.write_i(m.table + 0x24, m.code + 0x410)
        cpu.mem_write(m.code + 0x410, b'\xb8' + struct.pack('<I', m.vector) + b'\xc3')
        cpu.mem_write(0x4a0170, bytes.fromhex('b8 01000000 c3'))
        cpu.mem_write(0xad8030, bytes.fromhex('8bc1 c20400'))
        # AD61F0 的方向来自原调用参数，以该方向从测试帧读两侧边距。
        cpu.mem_write(0xad61f0, bytes.fromhex('8b442404 8b542408 8b0490 c3'))
        for has_frame, left, right in [(True, 37, 12), (True, 12, 37), (True, 17, 17), (False, 32, 24)]:
            m.write_i(m.vector + 80, m.vector + 64 if has_frame else 0)
            cpu.mem_write(m.vector + 64, struct.pack('<ii', left, right))
            cpu.mem_write(m.vector + 16, struct.pack('<3i', 20, 17, 50))
            cpu.reg_write(UC_X86_REG_EBP, m.stop + 0x4000)
            cpu.reg_write(UC_X86_REG_ESP, m.stop + 0x3000)
            cpu.reg_write(UC_X86_REG_ESI, m.obj)
            cpu.reg_write(UC_X86_REG_EAX, emitter)
            cpu.emu_start(0x5af5b2, 0x5af658, count=150)
            expected = 2 * max(left, right) if has_frame else 20
            self.assertEqual(struct.unpack('<3i', cpu.mem_read(m.vector + 16, 12)), (expected, 17, 95))

    def test_shock_binding(self):
        """隔离执行 20021 创建、绑定、三轴跟随和解绑，只替换目标坐标读取与向量存储。"""
        m = OriginalPhysics()
        stack = m.stop + 0x5000
        m.write_i(m.obj + 8, m.table)
        m.write_i(m.owner, m.owner_table)
        for axis in range(3):
            addr = m.code + 0x400 + axis * 16
            m.write_i(m.owner_table + 0x98 + axis * 4, addr)
            m.cpu.mem_write(addr, b'\xa1' + struct.pack('<I', m.owner + 4 + axis * 4) + b'\xc3')
        m.cpu.mem_write(m.owner + 4, struct.pack('<3i', 475, 200, 0))
        m.cpu.reg_write(UC_X86_REG_ESP, stack)
        m.cpu.reg_write(UC_X86_REG_ESI, m.owner)
        m.cpu.reg_write(UC_X86_REG_EBP, m.vector)
        m.cpu.reg_write(UC_X86_REG_EDX, m.owner_table)
        m.cpu.emu_start(0x783be3, 0x783c0b, count=60)
        sp = m.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(m.read_i(sp + 4), 20021)
        xyz = struct.unpack('<3i', m.cpu.mem_read(sp + 12, 12))
        self.assertEqual(xyz, (475, 201, 0))
        m.cpu.mem_write(m.vector, struct.pack('<3f', *xyz))
        for parent, moved in [(m.owner, (468, 206, 12)), (0, (700, 196, 0))]:
            m.cpu.mem_write(stack, struct.pack('<II', m.stop, parent))
            m.cpu.reg_write(UC_X86_REG_ESP, stack)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.emu_start(0x521b70, m.stop, count=500)
            self.assertEqual(m.read_i(m.obj + 0x90), parent)
            m.cpu.mem_write(m.owner + 4, struct.pack('<3i', *moved))
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.emu_start(0x522d96, 0x522dfa, count=300)
            self.assertEqual(struct.unpack('<3f', m.cpu.mem_read(m.vector, 12)), (468, 207, 12))

    def test_shock_scale(self):
        """7839B6 直接调用原 BC7400 和 C5C294，保留上下限及非整除时的截断。"""
        m = OriginalPhysics()
        for height, scale in [(20, 60), (70, 60), (100, 80), (123, 95), (250, 180), (400, 180)]:
            m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
            m.write_i(m.vector, 180)
            m.cpu.reg_write(UC_X86_REG_EAX, height)
            m.cpu.emu_start(0x7839b6, 0x7839d1, count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), scale)

    def test_spin_protection(self):
        """78873B 每帧先开霸体，793321 先撤销再判断是否进入终结动作。"""
        m = OriginalPhysics()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(m.obj, m.table)
        m.write_i(m.table + 0x2fc, 0x4f8d60)
        m.write_i(m.obj + 0x2cfc, 74)
        # +3864 表示焰珠已创建。两次运行分别停在第一次检查焰珠和已创建的公共返回点。
        for style, phase, emitted in ((1, 1, 1), (0, 0, 1), (0, 1, 0), (0, 1, 1)):
            for off, value in ((0x2cf8, style), (0x2cf0, phase), (0x3864, emitted),
                               (0x49e, 0), (0x4a0, 0)):
                m.write_i(m.obj + off, value)
            for reg, value in ((UC_X86_REG_ESI, m.obj), (UC_X86_REG_EDI, 0),
                               (UC_X86_REG_ESP, m.vector)):
                m.cpu.reg_write(reg, value)
            end = 0x78c221 if emitted else 0x7887cd
            m.cpu.emu_start(0x78873b, end, count=120)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            expected = int(style == 0 and phase == 1)
            self.assertEqual((m.cpu.mem_read(m.obj + 0x49e, 1)[0], m.read_i(m.obj + 0x4a0)),
                             (expected, expected))
        # 4BE4A3 的防御响应固定为普通，保留实际类别读取和 ATK +194 覆盖判断。
        m.write_i(m.table + 0x32c, m.code + 0x500)
        m.cpu.mem_write(m.code + 0x500, bytes.fromhex('31c0 c20800'))
        for ignore in (0, 1):
            m.cpu.reg_write(UC_X86_REG_EBP, m.owner)
            m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
            m.write_i(m.owner - 8, m.owner_table)
            m.write_i(m.owner_table + 0x194, ignore)
            m.cpu.emu_start(0x4be4a3, 0x4be507, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), 1 - ignore)
        for next_state, end in ((41, 0x793e16), (4, 0x793338), (0, 0x793338)):
            m.write_i(m.obj + 0x49e, 1)
            m.write_i(m.obj + 0x4a0, 1)
            m.cpu.reg_write(UC_X86_REG_EBX, m.obj + 0x2cfc)
            m.cpu.reg_write(UC_X86_REG_EDI, next_state)
            m.cpu.emu_start(0x7932e4, end, count=120)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual((m.cpu.mem_read(m.obj + 0x49e, 1)[0], m.read_i(m.obj + 0x4a0)), (0, 0))

    def test_suspension_release(self):
        """运行 7A1120 构造与 5C5850 移除。替换外部地图、对象字段读写、容器和状态通知。"""
        from unicorn import UC_HOOK_CODE
        m = OriginalPhysics()
        cpu = m.cpu
        stack = m.stop + 0x4000

        def invoke(address, *args):
            """运行完整的 thiscall 并要求正常返回。"""
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.mem_write(stack, struct.pack('<' + 'I' * (len(args) + 1), m.stop, *args))
            cpu.emu_start(address, m.stop, count=800)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)

        def slot(offset, value=0, pop=0):
            """把目标虚表中的单个外部访问改为定值并保持原栈平衡。"""
            address = m.code + 0x400 + offset * 2
            m.write_i(m.owner_table + offset, address)
            cpu.mem_write(address, b'\xb8' + struct.pack('<I', value) + b'\xc2' + struct.pack('<H', pop))
            cpu.ctl_remove_cache(address, address + 8)
            return address

        cpu.mem_write(0x4725a0, b'\xc3')
        invoke(0x7a1120, 120, 130, 500)
        self.assertEqual(m.read_i(m.obj), 0xdeaccc)
        self.assertEqual(m.read_i(0xdeaccc + 0x20), 0x5c5850)
        self.assertEqual(tuple(cpu.mem_read(m.obj + 0x70, 3)), (1, 1, 1))
        self.assertEqual(struct.unpack('<3i', cpu.mem_read(m.obj + 0x78, 12)), (300, 300, 4))
        m.write_i(m.obj + 4, m.owner)
        m.write_i(m.owner, m.owner_table)
        cpu.mem_write(m.obj + 0xb8, struct.pack('<3i', 150, 80, 0))
        slot(0x98, 240)
        slot(0x9c, 75)
        slot(0x39c, 1)
        slot(0x2fc, 0, 8)
        slot(0x16c, 17)
        move = slot(0xc0, 0, 36)
        enable = slot(0x52c, 0, 4)
        request = slot(0x2a0, 0, 20)
        notify = slot(0x2a4)
        cpu.mem_write(0x407070, bytes.fromhex('c20400'))
        cpu.mem_write(0x557bf0, b'\xc3')
        events, args = [], []

        def capture(uc, addr, _size, _data):
            """读取原版真实发出的地图回退与状态请求参数。"""
            sp = uc.reg_read(UC_X86_REG_ESP)
            if addr == 0x407070:
                args.append(m.read_i(m.read_i(sp + 4)))
            elif addr == enable:
                events.append(('enable', m.read_i(sp + 4)))
            elif addr == move:
                events.append(('move', *struct.unpack('<9i', uc.mem_read(sp + 4, 36))))
            elif addr == request:
                events.append(('request', m.read_i(sp + 4), m.read_i(sp + 12)))
            elif addr == notify:
                events.append(('notify',))

        cpu.hook_add(UC_HOOK_CODE, capture)
        for local, state, height in [(True, 9, 75), (True, 9, 0), (True, 4, 80), (False, 9, 75)]:
            slot(0xa0, height)
            slot(0x23c, state)
            m.write_i(0x10dc134, 17 if local else 18)
            events.clear()
            args.clear()
            invoke(0x5c5850, 0)
            expect = [('enable', 1)]
            if local:
                expect.append(('move', 240, 75, height, 150, 80, 0, 200, -1, 3))
                if state == 9:
                    expect.extend([('request', 4, 3), ('notify',)])
            self.assertEqual(events, expect)
            self.assertEqual(args, [4, 0, 1, 300, 300] if local and state == 9 else [])

    def test_spin_speed(self):
        """7869D6 先平均旧新倍率，64CDDA 再读取帧间隔和周期推进角度。"""
        m = OriginalPhysics()
        for reg, value in [(UC_X86_REG_EDI, m.obj), (UC_X86_REG_ESI, m.obj),
                           (UC_X86_REG_EBP, m.vector), (UC_X86_REG_ESP, m.vector - 256)]:
            m.cpu.reg_write(reg, value)
        m.cpu.mem_write(m.obj + 0x884, struct.pack('<f', 1.0))
        m.cpu.mem_write(m.vector + 12, struct.pack('<f', 1.5))
        m.cpu.emu_start(0x7869d6, 0x7869eb, count=16)
        self.assertEqual(struct.unpack('<f', m.cpu.mem_read(m.obj + 0x884, 4)), (1.25,))
        for angle in [0., 90., 180., 240.]:
            m.cpu.mem_write(m.obj + 0x88c, struct.pack('<f', angle))
            m.write_i(m.obj + 0x880, 1000)
            m.write_i(m.vector - 16, 100)
            m.cpu.emu_start(0x64cdda, 0x64ce00, count=100)
            self.assertEqual(struct.unpack('<f', m.cpu.mem_read(m.obj + 0x88c, 4)), (angle + 45.,))

    def test_runtime(self):
        """检查每个目标用例均有执行，命令筛选器不能空跑。"""
        result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game',
                                 '-p', 'dnf-client', '--lib', 'wave_area'],
                                cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True, encoding='utf8')
        for name in ('requires_wave_mark', 'wave_target_height', 'shock_wave_area', 'wave_spin_area', 'wave_spin_area_hit', 'wave_area_battle',
                     'wave_area_character_release', 'wave_area_render'):
            self.assertIn(f'::{name} ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
