"""在隔离映像上读取 500DD0 的条件回调对选敌参数、攻击开关和概率的操作。"""
from collections import defaultdict
import json
import re
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows, ROOT


def active_statuses():
    """读取 FECD90 顺序的 Rust 枚举名称，防止重新生成选敌条件时写回裸槽号。"""
    path = ROOT / 'crates/pvf/src/active_status.rs'
    names = re.findall(r'^\s+(\w+) => \("[^"]+", \d+\),', path.read_text(), re.MULTILINE)
    assert len(names) == len(set(names)) == 18
    return names


STATUS_NAMES = active_statuses()


class Conditions(OriginalGameWindows):
    """对象管理器、属性刷新、声音和附加创建与选敌分开，保留条件分支及攻击表槽偏移。"""

    def __init__(self):
        """按 60h 步长提供攻击表，外部调用仅记录其参数。"""
        super().__init__()
        self.obj, self.table, self.kinds = self.manager + 0x1000, self.manager, self.manager + 0x6000
        self.write(self.obj, self.table)
        self.write(self.obj + 0x2610, self.kinds, self.kinds + 0x60 * 18)
        self.write(0x1298bc8, self.manager + 0x8000, 0)
        self.banks = (self.manager + 0x9000, self.manager + 0xa000)
        self.write(self.manager + 0x8044, *self.banks)
        for slot in range(18):
            self.write(self.kinds + slot * 0x60 + 4, slot)
        for slot, size in [(0x368,4),(0x36c,4),(0x56c,8),(0x1d8,4)]:
            p = self.stop + slot * 4
            self.write(self.table + slot, p)
            self.cpu.mem_write(p, b'\xb8' + struct.pack('<I',self.manager + 0xc000 if slot==0x368 else 0) + b'\xc2'+struct.pack('<H',size))
        for a in (0x4ae1f0,0x5151a0):
            self.cpu.hook_add(UC_HOOK_CODE, self.probability, begin=a, end=a)
        for a in (0x4ae1f0,0x5151a0,0x46f2f0,0x46f410):
            self.cpu.mem_write(a, bytes.fromhex('8bc1c20400'))
        # 仅隔离附加、音效、额外属性和渲染。克拉赫两槽的乘法在 83A397 以后。
        for a,b in [(0x83a2c2,0x83a35f),(0x834d39,0x834ded),(0x833509,0x8335a6),
                    (0x84fb9d,0x84fcd7),(0x84d891,0x84d92e)]:
            self.cpu.mem_write(a,b'\xe9'+struct.pack('<i',b-a-5))
        self.cpu.mem_write(0x808930,b'\xc3')

    def probability(self,cpu,address,size,user):
        """记录原槽、概率列、乘除方向、原始浮点位模式和调用位置。"""
        offset=cpu.reg_read(UC_X86_REG_ECX)-self.kinds
        stack=cpu.reg_read(UC_X86_REG_ESP)
        slot, column=divmod(offset,0x60)
        assert 0<=slot<18 and column in (8,16,24),(hex(address),hex(offset))
        self.ops.append((slot,column//8-1,'*' if address==0x4ae1f0 else '/',self.read(self.read(stack+4)),self.read(stack)-5))

    def execute(self,address,hp,allies,fill=0):
        """入口传同伴数量、生命条件。哨兵区分保持原参数和显式清空。"""
        self.ops=[]
        self.write(self.obj+0x3010, 11 if fill == 0 else 18)
        self.cpu.mem_write(self.obj+0x2572,bytes([fill])*0x46)
        for bank in self.banks:
            for slot in range(18):
                pos=bank+4*slot
                self.write(pos,pos ^ 0x55)
        try:
            self.call(address,self.obj,allies,hp)
            assert self.cpu.reg_read(UC_X86_REG_EIP)==self.stop
        except Exception as e:
            raise ValueError(hex(address),hp,allies,hex(self.cpu.reg_read(UC_X86_REG_EIP))) from e
        fields=bytes(self.cpu.mem_read(self.obj+0x2572,0x46))
        switches=[]
        for i in range(18):
            a,b=[self.read(p+i*4)^(p+i*4) for p in self.banks]
            assert a==b and a in (0,1,0x55)
            if a!=0x55:switches.append((i,a))
        return fields,self.ops,switches,self.read(self.obj+0x3010)


def operations(machine, entry, hp, allies):
    """以两种初值验证保持、清除、局部写入，按 502080 真实读取宽度导出。"""
    a, ops, switches, first = machine.execute(entry,hp,allies)
    b, ops2, switches2, second = machine.execute(entry,hp,allies,127)
    assert (ops,switches)==(ops2,switches2)
    fields = [(0x2575,'Speed'), (0x258d,'Appendage'), (0x258e,'Downed')]
    fields += [(0x2576+i, f'Element({i}, ') for i in range(4)]
    fields += [(0x257a+i, f'Status({i}, ') for i in range(len(STATUS_NAMES))]
    fields += [(0x2594+i*4, f'Extreme({i}, ') for i in range(3)]
    fields += [(0x25a0+i*4, f'Primary({i}, ') for i in range(4)]
    result = []
    clear = all(a[k-0x2572]==b[k-0x2572] for k,_ in fields)
    if clear:
        result.append('Clear')
    for address,name in fields:
        j=address-0x2572
        width=4 if address>=0x2594 else 1
        x,y=a[j:j+width],b[j:j+width]
        if x!=y:
            assert x==bytes(width) and y==bytes([127])*width
            continue
        value=int.from_bytes(x,'little')
        if clear and not value:
            continue
        assert value in range(3 if width==4 else 2)
        value=str(value) if width==4 else str(bool(value)).lower()
        result.append(f'{name}{value})' if '(' in name else f'{name}({value})')
    if a[66:70]==b[66:70]:
        result.append(f'Warlike({int.from_bytes(a[66:70],"little",signed=True)})')
    else:
        assert a[66:70]==bytes(4) and b[66:70]==bytes([127])*4
    if (first,second)!=(11,18):
        assert (entry,first,second) in [(0x81f140,5,9),(0x81f1e0,22,36)]
        result.append('HalveLotus' if first==5 else 'DoubleLotus')
    for slot,col,op,bits,site in ops:
        assert col==0
        factor=struct.unpack('<f',struct.pack('<I',bits))[0]
        assert struct.pack('<f',round(factor,3))==struct.pack('<I',bits)
        action='Multiply' if op=='*' else 'Divide'
        result.append(f'{action}({slot}, {round(factor,3)})')
    for slot,value in switches:
        result.append(f'Enable({slot}, {str(bool(value)).lower()})')
    return tuple(result)


def generate(report):
    """逐个读取原虚表。一个回调按实际攻击表长度执行，未变条件为 -2，首次旧值为 -1。"""
    from audit_monster_behavior import declarations, registry, Archive, table
    m=Conditions()
    pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
    paths=registry(pvf,'monster')
    groups=defaultdict(list)
    for i,row in report['monsters'].items():
        v=int(row['vtable'],16)
        assert m.read(v+0x638)==0x500dd0
        for offset in (0x6e0,0x6e4):
            entry=m.read(v+offset)
            if entry==0x5f0cd0:
                continue
            doc=declarations(pvf.read(paths[int(i)]))
            size=(len(doc.get('[attack kind]', [[]])[-1])+11)//12
            groups[offset,entry,size].append(int(i))
    out=['//! tools/monster_condition_callbacks.py 根据原版 500DD0 的前后回调生成。',
         'use super::Change::{self, *};', 'use super::ActiveStatus;', '']
    evidence=[]
    for offset,fn in [(0x6e0,'leave'),(0x6e4,'enter')]:
        mapping=defaultdict(list)
        for (s,entry,size),ids in sorted(groups.items()):
            if s!=offset:
                continue
            m.write(m.obj+0x2614,m.kinds+size*0x60)
            rows=defaultdict(list)
            values=[(h,n) for h in (-2,0,2) for n in (-2,0,1,2) if (h,n)!=(-2,-2)]
            if fn=='leave':
                values.append((-1,-1))
            for hp,allies in values:
                ops=operations(m,entry,hp,allies)
                if ops:
                    rows[ops].append((hp,allies))
            mapping[entry,tuple((ops,tuple(pairs)) for ops,pairs in rows.items())]+=ids
        out += [f'/// +{offset:X} 只写此次回调实际覆盖的选敌参数与攻击原槽。', '#[rustfmt::skip]',
                f"pub(super) fn {fn}(mob: u16, hp: i32, allies: i32) -> &'static [Change] {{", '    match mob {']
        for (entry,rows),ids in sorted(mapping.items()):
            choices=' | '.join(map(str,sorted(ids)))
            if not rows:
                evidence.append((f'+{offset:X}',f'{entry:X}',choices,'-','-'))
                continue
            out.append(f'        {choices} => match (hp, allies) {{ // {entry:X}')
            for ops,pairs in rows:
                pattern=' | '.join(map(str,pairs))
                code=', '.join(ops)
                out.append(f'            {pattern} => &[{code}],')
                evidence.append((f'+{offset:X}',f'{entry:X}',choices,pattern,code))
            out+=['            _ => &[],','        },']
        out+=['        _ => &[],','    }','}','']
    # 证据表保留 EXE 的原槽号。只将写入 Rust 的部分转换为具名变体。
    code = '\n'.join(out)
    for i, name in enumerate(STATUS_NAMES):
        code = code.replace(f'Status({i}, ', f'Status(ActiveStatus::{name}, ')
    return code,table(('槽','原版回调','MOB','生命与队伍条件差值','选敌及攻击表操作'),evidence)


def main():
    """生成 Rust 静态分派和独立复核表，运行时无需 EXE 或审计表。"""
    docs=ROOT/'docs/pvf-script/evidence'
    code, evidence=generate(json.loads((docs/'monster-native-types.json').read_text()))
    path=ROOT/'crates/game/src/dungeon/battle/condition/callbacks.rs'
    path.parent.mkdir(exist_ok=True)
    path.write_text(code)
    (docs/'monster-conditions.tsv').write_text(evidence)


if __name__=='__main__':
    main()
