"""本地 Citris-60 原指令回归。职业状态使用真实 SKL，资源装载与外部接口在边界取样。"""
from pathlib import Path
import hashlib
import json
import re
import struct
import subprocess
import unittest

from unicorn.x86_const import (
    UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBX, UC_X86_REG_ESP,
    UC_X86_REG_EBP, UC_X86_REG_EIP,
)

from reference_fighter_skills_exe import FighterEntryOracle, dungeon_data
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "docs/pvf-script/evidence/fighter-strikes.json"


class StrikeOracle(FighterEntryOracle):
    """执行下段踢、鹰踏和疾风追击缓存分支，以及金刚碎原九字节打包器。"""

    def __init__(self):
        """保留原 BYTE、FLOAT、WORD 的缓冲写入。外部技能、装备、资源和安全数值容器由原公共夹具提供。"""
        super().__init__()
        m = self.m
        self.arguments = m.manager + 0x9000
        self.packets = []
        for slot, count in [(0x6B8, 1), (0x2CC, 13)]:
            stub = m.stop + 0x100 + slot
            m.write(self.table + slot, stub)
            self.virtual[stub] = (slot, count)
            m.cpu.mem_write(stub, b'\xc2' + struct.pack('<H', count * 4))
        for address, code in [
            (0x402180, '8b01c3'), (0x40e9d0, '8b4104c20400'),
            (0x4461b0, '8b4424048901c20400'), (0x40ecb0, 'c20400'),
            (0x4c9380, 'c20800'),
        ]:
            m.cpu.mem_write(address, bytes.fromhex(code))
        m.write(0xfc5cac, 128, m.manager + 0xA000, 0)

    def record(self, cpu, address, size, user):
        """在 +2CC 当次调用复制数据，避免第二次清空缓冲覆盖第一份记录。"""
        super().record(cpu, address, size, user)
        if address in self.virtual and self.virtual[address][0] == 0x2CC:
            args = self.calls[-1][1]
            self.packets.append(dict(args=args[:10], data=bytes(cpu.mem_read(args[10], args[9])).hex()))

    def run(self, entry, end, skill, stage=0, previous=0):
        """输入原状态向量和已有缓存，不执行资源分配；百分数、固定伤害归一化与分支仍由 x86 决定。"""
        m = self.m
        self.calls.clear()
        self.packets.clear()
        self.columns.clear()
        arg = self.arguments
        m.write(arg + 4, arg + 0x20, arg + 0x24, arg + 0x24)
        m.write(arg + 0x20, stage if skill == 84 else skill)
        frame = m.stack + 0x400
        m.write(frame + 12, arg)
        m.write(frame - 0x30, previous)
        m.write(self.actor + 0x244, 0)
        m.write(self.actor + 0x234, 0)
        m.write(self.actor + 0x3610, stage, self.values[1], self.animation, self.animation + 4)
        m.write(self.actor + 0x3770, *(self.animation + i*4 for i in range(4)))
        for reg, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EDI, 0),
                           (UC_X86_REG_EBX, self.actor if skill == 86 else 0),
                           (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, frame)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(entry, end, count=2000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end
        if skill == 86:
            assert [p['args'][0] for p in self.packets] == [21031, 21032]
            return list(self.packets)
        assert any(k == '1A4' for k, _ in self.calls)
        motion, = [v[0] for k, v in self.calls if k == '3B0']
        layer = [v[1] - self.animation for k, v in self.calls if k == '104']
        return dict(motion=motion, columns=list(self.columns),
                    weapon_wav=[v[0] for k, v in self.calls if k == '6B8'],
                    percent=100 + struct.unpack('<i', m.cpu.mem_read(self.actor + 0x244, 4))[0],
                    fixed=struct.unpack('<f', m.cpu.mem_read(self.actor + 0x234, 4))[0],
                    layer=layer, movement=[v for k, v in self.calls if k == '4B0' and v[0] == 0][-1],
                    rate=[v for k, v in self.calls if k == '4BC'][0])


def weapon_rows(pvf):
    """独立按 EQU、CHR、LAY 取武器、攻击修正与同号动作双层帧数，空手对应 4DABF0 的默认装备。"""
    def source(path):
        """本次只用标签、数字、资源名，去掉旧脚本重复的回车符。"""
        return pvf.read(path).decode('cp949', 'replace').replace('\r', '')

    chr_text = source('character/fighter/fighter.chr')
    wav = re.findall(r'\[weapon wav\](.*?)\[/weapon wav\]', chr_text, re.S)
    hits = chr_text.split('[weapon hit info]\n')[1].split('[/weapon hit info]')[0].splitlines()
    lst = source('equipment/equipment.lst')
    rows = []
    for weapon in (29000, 29001, 29300, 29600, 30200, 29900):
        path = re.search(r'^' + str(weapon) + r'\s+`([^`]+)`', lst, re.M)[1]
        equ = source('equipment/' + path)
        kind = int(re.search(r'\[sub type\]\n(\d+)', equ)[1])
        speed = re.search(r'\[attack speed\]\n(-?\d+)', equ)
        layers = re.findall(r'\[layer variation\]\n\d+\n`([^`]+)`\n<include> `([^`]+)`', equ)
        assert len(layers) == 2
        counts = {}
        for folder, lay in layers:
            motions = re.findall(r'`%s/([^/`]+\.ani)`', source(lay).split('[etc motion]')[1], re.I)
            counts[folder] = []
            for index in (3, 11, 62, 63, 64, 65, 66):
                name = motions[index].lower()
                ani = 'equipment/' + path.rsplit('/', 1)[0] + '/' + folder + '/' + name
                body = pvf.read('character/fighter/animation/' + name)
                assert pvf.read(ani)[:2] == body[:2]
                counts[folder].append(struct.unpack_from('<H', body)[0])
        rows.append(dict(id=weapon, kind=kind, speed=int(speed[1]) if speed else 0,
                         pause=int(hits[6 * kind + 2]), scale=float(hits[6 * kind + 3]),
                         wav=re.findall(r'`([^`]+)`', wav[kind])[3], layers=counts))
    return rows


def collect():
    """取未转职技能表两端，对中间级另取首次三连鹰踏；技能 85 对后两段的门另由 Rust 实测。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    o = StrikeOracle()
    result = dict(exe=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                  pvf=hashlib.sha256((ROOT / 'dnf-client/Script.pvf').read_bytes()).hexdigest(),
                  weapons=weapon_rows(pvf))
    for skill, path, entry in ((6, 'damagelowkick', 0x6ede72), (17, 'stomp', 0x6efd94),
                               (84, 'dashafterdash', 0x6f3a15), (86, 'earthbreak', 0x6e48ed)):
        width, values, o.static = dungeon_data(pvf, f'skill/fighter/{path}.skl')
        table = result[str(skill)] = {}
        for level in (1, 5, 20):
            o.level = level
            o.values = values[(level-1)*width:level*width]
            o.inputs = [1, 4]
            if skill == 86:
                table[str(level)] = o.run(entry, 0x6e4a85, skill)
            else:
                stages = {6: [0, 8], 17: [0, o.values[1]-1], 84: range(4)}[skill]
                table[str(level)] = [o.run(entry, 0x6f5d64, skill, i, i if skill == 6 else 0) for i in stages]
    return result


class FighterStrikes(unittest.TestCase):
    """分别验证原始指令与正式 Rust 角色的技能、接收、碰撞和清理。"""

    def test_original(self):
        """执行本地原代码并逐项核对保存的输入输出。"""
        self.assertEqual(collect(), json.loads(REPORT.read_text(encoding="utf-8")))

    def test_runtime(self):
        """运行实际 PlayerCharacter、技能指令、物理、对象、网络及清理回归。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib',
                        'jobs::fighter::strikes::tests::'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
