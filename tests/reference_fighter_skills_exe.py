"""固定 Citris-60 EXE 的 CNFighter 参数消费者；仅为外部资源及安全字段提供边界。"""
import hashlib
import json
import re
import struct
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
)
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive
from reference_change_status_exe import change_status_30, attack_hit_pause, attribute_358_reset, equipment_hit_pause

ROOT = Path(__file__).resolve().parents[1]


def dungeon_data(pvf, path):
    """保留同版地下城 SKL 的列宽，不把 PVP 行混入参数输入。"""
    text = pvf.read(path).decode('cp949')
    body = re.search(r'\[dungeon\](.*?)\[/dungeon\]', text, re.S)[1]
    match = re.search(r'\[level info\](.*?)\[/level info\]', body, re.S)
    values = list(map(int, match[1].split()))
    static = re.search(r'\[static data\](.*?)\[/static data\]', body, re.S)
    return values[0], values[1:], [] if static is None else list(map(int, static[1].split()))


class FighterEntryOracle:
    """执行 6F0022/6F27EC 的主体入口；不把外部绘制替身称为真实渲染。"""

    def __init__(self):
        """分别记录虚表接口参数，所有百分比、f32 写回及阶段字段仍执行原机器码。"""
        self.m = m = OriginalGameWindows()
        self.table, self.actor, self.skill, self.animation = (
            m.manager + n for n in (0, 0x1000, 0x6000, 0x7000))
        m.write(self.actor, self.table)
        m.write(self.actor + 0xD8, self.animation)
        self.calls = []
        self.columns = []
        self.values = []
        self.level = 1
        self.speed = 1000
        self.controls = True
        self.inputs = [4, 4]
        self.facing = 1
        self.static = [750, -10000]
        self.virtual = {}
        for slot, count in [(0x118, 4), (0x4B0, 6), (0x4C4, 3), (0x3B0, 1),
                (0xFC, 1), (0x1A4, 1), (0x6A0, 1), (0x670, 1), (0x1DC, 1),
                (0x368, 1), (0x4BC, 6), (0x104, 10), (0x668, 1), (0xCC, 0)]:
            stub = m.stop + 0x100 + slot
            self.virtual[stub] = (slot, count)
            m.write(self.table + slot, stub)
            m.cpu.mem_write(stub, b'\xc2' + struct.pack('<H', count * 4))
        for address, code in [(0x537A00, '8b442404c20400'),
                (0x404540, '8b4424048b108911c20400'),
                (0x562690, 'c22000'), (0x4D9B00, 'c21000'),
                (0x438B60, 'd901c3'), (0x4C4570, 'c3'),
                (0x4562D0, 'c3'), (0xAD9BC0, 'c20400'),
                (0x4A8E70, 'c3'), (0x562570, 'c20800'), (0x522130, 'c20800'),
                (0x5609F0, 'c20800')]:
            m.cpu.mem_write(address, bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE, self.record)

    def record(self, cpu, address, size, user):
        """仅模拟资源查询和属性访问，列号、运算及接口次序由原指令决定。"""
        m = self.m
        sp = cpu.reg_read(UC_X86_REG_ESP)
        first = m.read(sp + 4)
        if address in self.virtual:
            slot, count = self.virtual[address]
            args = [m.read(sp + 4 + 4 * i) for i in range(count)]
            self.calls.append([f'{slot:X}', args])
            if slot == 0x670:
                cpu.reg_write(UC_X86_REG_EAX, self.level)
            elif slot == 0x6A0:
                cpu.reg_write(UC_X86_REG_EAX, self.skill)
            elif slot == 0x3B0:
                cpu.reg_write(UC_X86_REG_EAX, self.animation)
            elif slot == 0x368:
                cpu.reg_write(UC_X86_REG_EAX, self.actor)
            elif slot == 0x668:
                cpu.reg_write(UC_X86_REG_EAX, self.inputs[first])
            elif slot == 0xCC:
                cpu.reg_write(UC_X86_REG_EAX, self.facing)
            elif slot == 0x1A4:
                m.cpu.mem_write(self.actor + 0x3BC, struct.pack('<f', 1.))
            else:
                cpu.reg_write(UC_X86_REG_EAX, 0)
        elif address in (0x562690, 0x4D9B00):
            self.columns.append([f'{address:X}', first])
            cpu.reg_write(UC_X86_REG_EAX, self.values[first])
        elif address == 0x4C4570:
            cpu.reg_write(UC_X86_REG_EAX, self.speed)
        elif address == 0x4A8E70:
            cpu.reg_write(UC_X86_REG_EAX, int(self.controls))
        elif address == 0x562570:
            self.columns.append(['562570', first])
            cpu.reg_write(UC_X86_REG_EAX, self.static[first] & 0xFFFFFFFF)
        elif address == 0x522130:
            self.calls.append(['522130', [m.read(sp + 4), m.read(sp + 8)]])

    def enter(self, state, skill, level, values, speed):
        """从原 switch 选中的基本块执行到共同收尾，已建立的附层缓存不重建资源。"""
        m = self.m
        for field in (0x35B8, 0x36E8, 0x36EC, 0x36F0):
            m.write(self.actor + field, self.animation)
        self.values, self.level, self.speed = values, level, speed
        self.calls.clear()
        self.columns.clear()
        for register, value in [(UC_X86_REG_ESI, self.actor),
                (UC_X86_REG_EDI, 0), (UC_X86_REG_EBX, 0),
                (UC_X86_REG_EBP, m.stack + 0x400), (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(register, value)
        entry = {29: 0x6F0022, 51: 0x6F27EC}[state]
        m.cpu.emu_start(entry, 0x6F5D64, count=5000)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==0x6F5D64
        assert any(slot == 'FC' for slot, _ in self.calls)
        assert any(slot == '1A4' for slot, _ in self.calls)
        assert sum(slot == '104' for slot, _ in self.calls) == (1 if state == 29 else 2)
        signed = lambda at: struct.unpack('<i', m.cpu.mem_read(self.actor + at, 4))[0]
        number = lambda at: struct.unpack('<f', m.cpu.mem_read(self.actor + at, 4))[0]
        return dict(state=state, skill=skill, level=level, speed=speed,
            values=values, columns=list(self.columns), calls=list(self.calls),
            percent=100 + signed(0x244), hit_scale=number(0x3BC))

    def dash_movement(self, controls, facing, inputs, frame, moved):
        """执行原首帧方向门及三轴请求，固定 stub 从数据状态返回控制权与按键。"""
        m = self.m
        self.controls, self.facing, self.inputs = controls, facing, inputs
        m.write(self.animation + 0xF8, frame)
        m.cpu.mem_write(self.actor + 0x36F5, bytes([moved]))
        self.calls.clear()
        self.columns.clear()
        for register, value in [(UC_X86_REG_EBX, self.actor),
                (UC_X86_REG_EBP, m.stack + 0x400), (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(register, value)
        m.cpu.emu_start(0x6E3FC3, 0x6E8DF0, count=3000)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==0x6E8DF0
        return dict(controls=controls, facing=facing, inputs=inputs, frame=frame, moved=moved,
            result=m.cpu.mem_read(self.actor + 0x36F5, 1)[0], calls=list(self.calls), columns=list(self.columns))

    def dash_hit(self, stuck, contacted):
        """执行原首个命中门；已经命中过或 STUCK 均不重挂动画、不请求技能磨损。"""
        m=self.m
        m.cpu.mem_write(self.actor+0x36F4,bytes([contacted]))
        m.write(self.actor+0x36EC,self.animation)
        m.write(m.stack+0x410,int(stuck))
        self.calls.clear()
        for register,value in [(UC_X86_REG_ESI,self.actor),(UC_X86_REG_EBX,0),
                (UC_X86_REG_EAX,51),(UC_X86_REG_EBP,m.stack+0x400),(UC_X86_REG_ESP,m.stack)]:
            m.cpu.reg_write(register,value)
        m.cpu.emu_start(0x6DF64F,0x6DF69E,count=1000)
        return dict(stuck=stuck,contacted=contacted,result=m.cpu.mem_read(self.actor+0x36F4,1)[0],calls=list(self.calls))


def entries():
    """三十个等级与三种动作速率覆盖原两项近战入口，而非只测 APC 当前等级。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    oracle = FighterEntryOracle()
    rows = []
    for state, skill, filename in [(29, 19, 'closepunch'), (51, 80, 'dashpunch')]:
        width, values, _ = dungeon_data(pvf, f'skill/fighter/{filename}.skl')
        for level in range(1, 31):
            row = values[(level - 1) * width:level * width]
            for speed in (500, 1000, 1500):
                rows.append(oracle.enter(state, skill, level, row, speed))
    return rows


def collect():
    """保存来源摘要和清晰的替身范围，不将参数执行对照冒充完整技能验收。"""
    return dict(exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        pvf_sha256=hashlib.sha256((ROOT / 'dnf-client/Script.pvf').read_bytes()).hexdigest(),
        scope='原近战入口参数执行；资源、技能查询及安全字段为边界，渲染/命中/网络另行验收。',
        entries=entries(), dash_movement=movement(), dash_hits=hits(),
        attribute_358_reset=attribute_358_reset(),change_status_30=change_status_30(),
        attack_hit_pause=attack_hit_pause(),equipment_hit_pause=equipment_hit_pause())


def movement():
    """含未起手、已推进、非控制端和正反向输入，防止只比较没有执行的空输出。"""
    oracle=FighterEntryOracle()
    _, values, static=dungeon_data(Archive.open(ROOT/'dnf-client/Script.pvf'),'skill/fighter/dashpunch.skl')
    oracle.values=values[19*7:20*7];oracle.level=20;oracle.static=static
    rows=[oracle.dash_movement(controls,facing,[horizontal,vertical],frame,moved)
        for controls in (False,True) for facing in (0,1)
        for horizontal in (0,1,4) for vertical in (2,3,4)
        for frame in (0,1,2) for moved in (False,True)]
    assert any(any(call[0]=='522130' for call in row['calls']) for row in rows)
    assert any(any(call[0]=='4B0' and call[1][1]==2000 for call in row['calls']) for row in rows)
    return rows


def hits():
    """每个场景连续调用两次，原实例标志负责门控，不依赖测试预先删除重复调用。"""
    oracle=FighterEntryOracle()
    rows=[oracle.dash_hit(stuck,contacted) for stuck in (False,True) for contacted in (False,True)]
    assert sum(any(call[0]=='104' for call in row['calls']) for row in rows)==1
    return rows


if __name__ == '__main__':
    print(json.dumps(collect(), ensure_ascii=False, indent=2))
