"""原 4C0150 预处理和 4BC280 抓取资格。只替换外部角色查询与移除通知。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP
from reference_attack_info_exe import OriginalAttackInfo


class OriginalStatusHit(OriginalAttackInfo):
    """ATK 属性集合通过原解析器安装，查询仍执行 472480。"""

    def __init__(self):
        """原虚表的状态查询读取给定槽，动作、帧、防御和生命取普通可受击样本。"""
        super().__init__()
        self.flags = self.actor + 0x4000
        self.removed = []
        self.stop_at_slots = False
        self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=0x4c020d, end=0x4c020d)
        self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=self.code+0x5100, end=self.code+0x5100)
        for offset, slot, code in (
            (0x5100, 0x428, bytes.fromhex('c21c00')),
            (0x5120, 0x434, bytes.fromhex('8b442404 0fb680') + struct.pack('<I', self.flags) + bytes.fromhex('c20400')),
            (0x5140, 0x1a8, b'\xb8' + struct.pack('<I', self.attack) + b'\xc3'),
            (0x5160, 0x23c, bytes.fromhex('a1') + struct.pack('<I', self.flags+32) + b'\xc3'),
            (0x5180, 0x32c, bytes.fromhex('31c0 c20800')),
            (0x51a0, 0x398, bytes.fromhex('b801000000 c20400')),
            (0x51c0, 0x39c, bytes.fromhex('b801000000 c3')),
        ):
            self.write_i(self.actor_table+slot, self.code+offset)
            self.cpu.mem_write(self.code+offset, code)

    def observe(self, cpu, address, size, data):
        """在三项附加判定前截止，记录此前由原程序发出的解除请求。"""
        if address == 0x4c020d:
            self.stop_at_slots = True
            cpu.emu_stop()
        else:
            self.removed.append(self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4))

    def elements(self, mask):
        """原 8A19D0 处理从无属性到四种属性同时存在的所有组合。"""
        tokens = []
        for i, name in enumerate(('fire', 'water', 'dark', 'light')):
            if mask & (1 << i):
                tokens.extend(['[elemental property]', '[' + name + ' element]'])
        self.install(tokens)
        self.protect(self.actor+0x1f58, 1)
        self.cpu.mem_write(self.actor+0x49e, bytes([1]))
        self.cpu.mem_write(self.actor+0x480, bytes([1]))

    def check(self, kind, state=0, phase=0, reaction=1):
        """执行一次指定状态的公共预处理和抓取，返回原移除请求及 AL。"""
        self.cpu.mem_write(self.flags, bytes(int(i == kind) for i in range(18)))
        self.write_i(self.flags+32, state)
        self.protect(self.actor+0x1fd4, phase)
        self.write_i(self.attack+0xec, reaction)
        self.removed.clear()
        self.stop_at_slots = False
        self.call(0x4c0150, [self.actor], receiver=self.actor)
        if not self.stop_at_slots:
            raise AssertionError('未到达三个 ATK 槽')
        grab = self.call(0x4bc280, [self.actor, 1], receiver=self.actor)
        return list(self.removed), bool(grab & 255)
