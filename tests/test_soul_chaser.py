"""隔离复核灵魂猎者的两个原回调，再用正式客户端离屏测试核对扣料、状态和提示。"""
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills
from exe_disasm import ROOT


class SoulChaser(unittest.TestCase):
    """只替代角色、库存、系统时钟和外部提交接口，保留攻击与到期分支。"""

    def test_callbacks(self):
        """单独运行 +1E4 不得扣料，+D0 在无材料、控制权不足或已激活时均不挂接。"""
        vm = OriginalSkills()
        item, status = vm.allocate(0x954), vm.allocate(0xd8)
        vm.write_i(item, 0xd3df74)
        vm.write_i(item + 0x950, status)
        vm.write_i(status, 0xd20144)
        vm.protect(item + 0x944, 0)
        vm.write_i(item + 0x808, 1000)
        attack, tick = vm.read_i(0xd3df74 + 0xd0), 0x459df0
        log = []

        def record(cpu, address, size, data):
            """记录原调用顺序与输入。计时器由既有夹具提供经过毫秒。"""
            arg = vm.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
            if address == 0xbc3bf0:
                vm.protect(item + 0x944, arg)
            log.append((address, arg))

        # 外部接口按各自的参数字节数返回，原 4712A0 仍亲自关闭 CNChangeStatus。
        for address, size in [(0xbc3c70, 0), (0xbc3bf0, 8), (0x5b5fc0, 28),
                              (0x4070c0, 4), (0x487d50, 8), (0x557bf0, 0), (0x58e3f0, 20)]:
            vm.cpu.mem_write(address, b'\xc2' + struct.pack('<H', size))
            vm.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
        vm.cpu.mem_write(0x20c7100, b'\xb8' + struct.pack('<I', vm.actor) + b'\xc3')
        vm.write_i(0xd3df74 + 0x128, 0x20c7100)
        vm.write_i(vm.actor_table + 0x16c, 0x20c7100)
        for address, source in [(0x4862a0, 0x20c7110), (0x486370, 0x20c7114)]:
            vm.cpu.mem_write(address, b'\xa1' + struct.pack('<I', source) + b'\xc2\x04\x00')
            vm.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)

        for owner, count, slot in [(0, 2, 73), (vm.actor, 0, -1), (vm.actor, 1, -1)]:
            vm.write_i(0x10dc134, owner)
            vm.write_i(0x20c7110, count)
            vm.write_i(0x20c7114, slot & 0xffffffff)
            vm.call(attack, [0]*5, item)
            self.assertEqual([a for a, _ in log], ([0x4862a0, 0x486370] if owner else []) + [0x58e3f0])
            log.clear()
        vm.write_i(0x20c7114, 73)
        vm.call(attack, [0]*5, item)
        self.assertEqual(log[:2], [(0x4862a0, 3187), (0x486370, 3187)])
        self.assertIn((0xbc3bf0, 60000), log)
        self.assertEqual([a for a, _ in log[-5:]], [0x5b5fc0, 0x4070c0, 0x487d50, 0x557bf0, 0x58e3f0])
        vm.call(0x4712a0, [1], status)
        log.clear()
        vm.call(attack, [0]*5, item)
        self.assertEqual([a for a, _ in log], [0x58e3f0])
        log.clear()
        for now, enabled in [(59000, 1), (59999, 1), (60000, 0), (120000, 0)]:
            vm.write_i(0x20c7020, now)
            vm.call(tick, [], item)
            self.assertEqual(vm.call(0x4712b0, [], status) & 255, enabled)
            self.assertEqual(log, [])
        vm.call(attack, [0]*5, item)
        self.assertIn((0xbc3bf0, 60000), log)

    def test_client(self):
        """真实 PVF、聊天排版、属性、频道回执与换装回归，禁止空筛选通过。"""
        result = subprocess.run(
            ['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
             'dungeon::equipment::tests::soul_chaser', '--', '--test-threads=1', '--nocapture'],
            cwd=ROOT, stdout=subprocess.PIPE, encoding='utf8', timeout=900)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn('2 passed', result.stdout)


if __name__ == '__main__':
    unittest.main()
