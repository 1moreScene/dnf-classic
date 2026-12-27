"""在隔离 CPU 验证 CNFighter 出手门、两种创建参数和抛沙攻击，再验证实际 Rust 角色。"""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP
from reference_fighter_skills_exe import dungeon_data
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "docs/pvf-script/evidence/fighter-projectiles.json"


class Original:
    """只替换外部读取、对象接口和安全字段，原始 x86 负责帧门、换算和附加字节写入。"""

    def __init__(self):
        """为原虚表和临时动态数组提供独立内存。"""
        self.m = m = OriginalGameWindows()
        self.table, self.actor, self.body, self.ptl, self.payload, self.obj, self.buffers = (
            m.manager + i for i in (0, 0x1000, 0x6000, 0x7000, 0x8000, 0x9000, 0xb000))
        m.write(self.actor, self.table)
        m.write(self.obj, self.table)
        m.write(self.actor + 0xd8, self.body)
        m.write(self.actor + 0x3534, self.body)
        m.write(0xfc5cac, 512, self.payload)
        m.write(0x1298bc8, self.buffers, 0)
        m.write(self.buffers + 0x44, self.buffers + 0x100, self.buffers + 0x200)
        for slot, pop in [(0x2d4, 4), (0x670, 4), (0x6a0, 4), (0x1dc, 0), (0x2cc, 52)]:
            stub = m.stop + slot
            m.write(self.table + slot, stub)
            m.cpu.mem_write(stub, b"\xc2" + struct.pack("<H", pop))
        for target, size in [(0x402180, 0), (0x4a8e70, 0), (0x562690, 32), (0x562570, 8),
                             (0x562760, 20), (0x4aa360, 4), (0xc5ba03, 0), (0x5658e0, 0),
                             (0x43a310, 0), (0x402320, 4), (0x476490, 4), (0x4020f0, 0)]:
            m.cpu.mem_write(target, b"\xc2" + struct.pack("<H", size))
        m.cpu.hook_add(UC_HOOK_CODE, self.hook)

    def hook(self, cpu, address, size, ignored):
        """用同一份地下城 SKL 回答 getter，直接取得 +2CC 的栈参数。"""
        m = self.m
        sp, receiver = cpu.reg_read(UC_X86_REG_ESP), cpu.reg_read(UC_X86_REG_ECX)
        first = m.read(sp + 4)
        if address == 0x402180:
            value = self.field(0x5ec) if receiver == self.obj + 0x5e8 else m.read(receiver)
        elif address == 0x4a8e70:
            value = int(self.controls)
        elif address == m.stop + 0x670:
            value = self.rank if first == self.id else 0
        elif address == m.stop + 0x6a0:
            value = first
        elif address == m.stop + 0x2d4:
            value = self.ptl
        elif address == m.stop + 0x1dc:
            value = 0
        elif address == m.stop + 0x2cc:
            args = [m.read(sp + 4 + i * 4) for i in range(13)]
            self.spawn.append(dict(obj=args[0], parameter=args[1], position=args[4:7],
                                   bytes=list(cpu.mem_read(args[10],args[9]))))
            return
        elif address == 0x562570:
            value = self.static[first] if receiver == self.id else 0
        elif address in (0x562690, 0x562760):
            value = self.row[first] if receiver == self.id else 0
        elif address == 0xc5ba03:
            value = self.actor
        elif address == 0x5658e0:
            value = self.id
        elif address == 0x402320:
            m.write(receiver, m.read(first))
            return
        elif address == 0x476490:
            self.params.append(m.read(first))
            return
        else:
            return
        cpu.reg_write(UC_X86_REG_EAX, value)

    def field(self, offset, kind='I'):
        """两个安全值副本必须一致，去掉测试实例中的地址标记后取原位模式。"""
        m = self.m
        i = m.read(self.obj + offset)
        a, b = [m.read(p) ^ p for p in (self.buffers + 0x100 + 4*i, self.buffers + 0x200 + 4*i)]
        assert a == b
        return struct.unpack('<'+kind, struct.pack('<I',a))[0]

    def sand(self):
        """执行 656DB0 的实际来源安装及固定值整除。"""
        self.params = []
        m = self.m
        m.write(self.obj + 0x53c, self.rank)
        m.write(self.obj + 0x87c, 0)
        for index,offset in enumerate((0x630, 0x648, 0x678, 0x5ec, 0x5dc)):
            m.write(self.obj + offset, index)
        m.call(0x656db0, self.obj, self.actor)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        return dict(probability=self.field(0x630,'f'), level=self.field(0x648), duration=self.field(0x678),
                    parameters=self.params, bonus=self.field(0x5ec), fixed=self.field(0x5dc,'f'))

    def advance(self, frame, controls=True, sent=False):
        """执行完整两条更新分支，出手调用原 6D9650，包括数值插值、整除、原始字节流。"""
        self.spawn = []
        self.controls = controls
        m = self.m
        m.write(self.actor + 0x2cfc, self.id)
        m.write(self.actor + 0x2cf0, 1)
        m.write(self.actor + 0x3538, int(sent), 0)
        m.write(self.actor + 0x352c, int(sent))
        m.write(self.body + 0xf8, frame)
        for reg,val in [(UC_X86_REG_EBX,self.actor),(UC_X86_REG_EAX,0),(UC_X86_REG_ESP,m.stack)]:
            m.cpu.reg_write(reg,val)
        m.cpu.emu_start(0x6e2e4f, 0x6e8df0, count=5000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x6e8df0
        if self.id==12 and self.spawn:
            self.spawn[0].update(life=m.read(self.ptl+0x59), speed=[m.read(self.ptl+0x12),m.read(self.ptl+0x16)])
        return self.spawn


def evidence():
    """每级验证首帧、重复帧及非控制者，再记录正常出手的原创建实参。"""
    p = Archive.open(ROOT/'dnf-client/Script.pvf')
    x = Original()
    out = []
    for sid,name,frame in [(12,'energyball',2),(13,'throwsand',1)]:
        x.id = sid
        width,values,x.static = dungeon_data(p,'skill/fighter/'+name+'.skl')
        for i in range(0,len(values),width):
            x.rank = i//width+1
            x.row = values[i:i+width]
            assert not x.advance(frame-1)
            assert not x.advance(frame,False)
            assert not x.advance(frame,True,True)
            row, = x.advance(frame)
            row.update(skill=sid,rank=x.rank)
            if sid==13:
                row['attack']=x.sand()
            out.append(row)
    return dict(exe=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(), rows=out)


class FighterProjectiles(unittest.TestCase):
    """同时检查原指令证据与实际生产入口。"""

    def test_original(self):
        """原版创建、阶段及攻击证据应能离线重复生成。"""
        self.assertEqual(evidence(), json.loads(REPORT.read_text(encoding='utf-8')))

    def test_runtime(self):
        """运行角色出手、网络与对象回收用例。"""
        subprocess.run(['cargo','test','--offline','--locked','-p','dnf-game','--lib','fighter_projectiles'],check=True,cwd=ROOT)


if __name__=='__main__':
    unittest.main()
