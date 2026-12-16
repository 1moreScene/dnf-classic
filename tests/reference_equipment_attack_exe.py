"""隔离执行原 EQU 元素枚举和 463730；保护数值、元素树及单精度运算仍运行原指令。"""
import struct

from reference_attack_info_exe import OriginalAttackInfo
from exe_disasm import ROOT, load_pe


class OriginalEquipmentAttack(OriginalAttackInfo):
    """复用原 ATK 词元与分配边界，不在 Python 重写元素追加或命中修正公式。"""

    def __init__(self):
        """恢复父夹具替换过的保护浮点 getter，读取和相加都核对原双副本。"""
        super().__init__()
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438b60, raw[offset(0x438b60):offset(0x438bcc)])

    def element(self, text):
        """直接执行 ATK 和 EQU 共用的 899A30 原比较链，字符串只是受控输入。"""
        address = 0x20a0000
        self.cpu.mem_write(address, (text + '\0').encode('utf-16le'))
        return self.call(0x899a30, [address])

    def evaluate(self, tokens, sources):
        """每次从原 ATK 装载副本开始，再顺序执行各部位的原完整公共追加函数。"""
        self.install(tokens)
        for source in sources:
            instance = self.allocate(0x800)
            ability = self.allocate(0x340)
            self.write_i(instance + 0x124, source['slot'])
            element = source.get('elemental_property')
            self.write_i(ability + 0x200, 4 if element is None else element)
            self.write_i(ability + 0x204, 18)
            for offset in (0x2ec, 0x2f4, 0x2fc, 0x308, 0x310, 0x318):
                value = source['stuck'] if offset == 0x2fc else 0.
                bits, = struct.unpack('<I', struct.pack('<f', value))
                self.protect(ability + offset, bits)
            self.call(0x463730, [ability, self.attack], receiver=instance)
        return self.snapshot()
