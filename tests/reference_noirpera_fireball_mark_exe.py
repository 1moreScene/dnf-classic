"""执行原6C11D0，核对30502地面标记的批次、图像、坐标和绘制接口。"""
import json
from pathlib import Path
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_physics_exe import OriginalPhysics

ROOT = Path(__file__).resolve().parents[1]


class FireballMark(unittest.TestCase):
    """固定外部图形接口，保留原函数和空的基类绘制。"""

    def test_original_callback(self):
        """两批次、双朝向和多组屏幕坐标均执行原函数到真实返回点。"""
        m = OriginalPhysics()
        cpu = m.cpu
        calls = []
        rows = []
        hooks = {0xba9e40: 2, 0xbac6e0: 1, 0x54a6c0: 10, 0xba9eb0: 1}

        def record(cpu, address, size, data):
            """记录固定桩收到的真实栈参数，IMG查询保留其加载实例。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            if address == 0xbac6e0:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), m.owner)
            calls.append((address, tuple(m.read_i(stack + 4 * (n + 1)) for n in range(hooks[address]))))

        m.write_i(0x10a2ab0, m.owner)
        self.assertEqual(m.read_i(0xd91a5c + 0x190), 0x6c11d0)
        for address in hooks:
            cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
            # 每个执行桩只安装一次，后续场景不修改被翻译的机器码。
            cpu.mem_write(address, (b'\xb8' + struct.pack('<I', m.vector) + b'\xc2\x04\0')
                          if address == 0xbac6e0 else b'\xc3')
        for x, y in [(0, 0), (639, 479), (300, 340), (-32, 150)]:
            for after in (0, 1):
                for right in (0, 1):
                    calls.clear()
                    stack = m.vector - 0x400
                    cpu.mem_write(stack, struct.pack('<5i', m.stop, after, x, y, right))
                    cpu.reg_write(UC_X86_REG_ECX, m.obj)
                    cpu.reg_write(UC_X86_REG_ESP, stack)
                    cpu.emu_start(0x6c11d0, m.stop, count=100)
                    self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
                    expected = [(0xba9e40, (2, 0)), (0xbac6e0, (0,)),
                                (0x54a6c0, (x - 252, y - 260, m.vector, 0x3f800000, 0x3f800000, 0, -1, 0, 0, 0)),
                                (0xba9eb0, (2,))]
                    self.assertEqual(calls, expected if after else [])
                    rows.append(dict(screen=[x, y], after=after, right=right, calls=calls.copy()))
        self.assertEqual(sum(bool(row['calls']) for row in rows), 8)
        out = ROOT / 'docs/pvf-script/evidence/noirpera-fireball-mark.json'
        out.write_text(json.dumps(dict(exe_sha256='93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a',
                                      entry='006c11d0', external_interfaces=[hex(a) for a in hooks], cases=rows), indent=2) + '\n')


if __name__ == '__main__':
    unittest.main()
