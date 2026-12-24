"""原 4C6F50/4C7230 与 4DBE80/4DC060 的临时装备双列表；资源缓存与列表容器为边界。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


class TemporaryEquipmentOracle:
    """保留原默认显示门、隐藏层判定、主体/攻击记录地址以及先移除再安装的次序。"""

    def __init__(self):
        """固定 ABI 替身只安装一次；循环改变数据与接口返回，避免指令翻译缓存污染。"""
        self.m=m=OriginalGameWindows()
        self.actor=m.manager+0x1000
        self.item=m.manager+0x7000
        self.table=m.manager
        self.item_table=m.manager+0x6000
        self.container=m.manager+0xC000
        self.records=m.manager+0xA000
        self.kind=m.manager+0xE000
        m.write(self.actor,self.table);m.write(self.item,self.item_table)
        m.write(self.kind,3)
        m.write(self.container,0,self.records,self.records+0x118,self.records+0x118)
        m.write(self.records,100);m.write(self.records+0x8C,200)
        m.write(self.item+0x7CC,-1)
        m.cpu.mem_write(self.item+0x7C8,b'\x01\x00')
        self.hidden=set();self.calls=[];self.main=set();self.attack=set();self.virtual={}
        for i,(table,slot,count) in enumerate([(self.table,0x370,0),(self.item_table,0x164,1),
                (self.item_table,0x154,0),(self.item_table,0xF8,0),(self.table,0x54C,1),
                (self.table,0x3E0,3),(self.table,0x3E4,2),(self.table,0x620,3),(self.table,0x624,2)]):
            stub=m.stop+0x100+0x20*i
            m.write(table+slot,stub)
            m.cpu.mem_write(stub,b'\xC2'+(count*4).to_bytes(2,'little'))
            self.virtual[stub]=(slot,count)
        m.cpu.mem_write(0x440210,b'\x31\xC0\xC3')
        m.cpu.hook_add(UC_HOOK_CODE,self.record)

    def record(self,cpu,address,size,user):
        """只提供外部资源记录及列表接口，所有调用门和遍历仍由原函数执行。"""
        if address not in self.virtual:
            return
        slot,count=self.virtual[address];m=self.m
        sp=cpu.reg_read(UC_X86_REG_ESP)
        args=[m.read(sp+4+i*4) for i in range(count)]
        if slot==0x370:result=1
        elif slot==0x164:result=1
        elif slot==0x154:result=self.container
        elif slot==0xF8:result=self.kind
        elif slot==0x54C:result=int(args[0] in self.hidden)
        else:
            self.calls.append([hex(slot),args[0] if slot in (0x3E0,0x620) else (args[1]-self.records)//0x8C])
            target=self.main if slot in (0x3E0,0x3E4) else self.attack
            if slot in (0x3E0,0x620):target.add(args[0])
            else:
                offset=4 if slot==0x3E4 else 0x58
                index=(args[1]-self.records-offset)//0x8C
                target.discard(m.read(self.records+index*0x8C))
            result=0
        cpu.reg_write(UC_X86_REG_EAX,result)

    def run(self,hidden):
        """同一缓存执行初次挂接、替换重挂和最终撤销，不能靠测试删除源数据避免重复。"""
        self.hidden=set(hidden);self.calls.clear();self.main.clear();self.attack.clear()
        snapshots=[]
        for entry in (0x4C7230,0x4DC060,0x4C6F50,0x4DBE80,0x4C7230,0x4DC060,0x4C6F50,0x4DBE80,0x4C7230,0x4DC060):
            self.m.call(entry,self.actor,self.item)
            snapshots.append(dict(entry=hex(entry),main=sorted(self.main),attack=sorted(self.attack)))
        assert snapshots[3]['main']==snapshots[3]['attack']
        assert snapshots[3]['main']==sorted({100,200}-self.hidden)
        assert snapshots[7]['main']==snapshots[3]['main']
        assert snapshots[-1]['main']==snapshots[-1]['attack']==[]
        return dict(hidden=sorted(self.hidden),calls=list(self.calls),snapshots=snapshots)


def collect():
    """包括两个层各自隐藏及全部隐藏；列表操作必须真实出现，空输出不能视作一致。"""
    oracle=TemporaryEquipmentOracle()
    rows=[oracle.run(hidden) for hidden in ((),(100,),(200,),(100,200))]
    assert any(call[0]=='0x620' for call in rows[0]['calls'])
    return rows


def paired_delays():
    """直接执行 4DBD90 与真实 AD8030，仅声明帧延迟输入，检验按较短帧数复制的边界。"""
    m=OriginalGameWindows();main=m.manager;layer=m.manager+0x1000
    main_frames=m.manager+0x2000;layer_frames=m.manager+0x5000
    rows=[]
    for main_count in (0,1,3):
        for layer_count in (0,1,2,4):
            m.write(main+0x60,main_frames,main_frames+main_count*0x8C)
            m.write(layer+0x60,layer_frames,layer_frames+layer_count*0x8C)
            expected=[]
            for i in range(4):
                a=main_frames+i*0x8C+0x2C;b=layer_frames+i*0x8C+0x2C
                m.write(a,a+80+i*10);m.write(b,b+20+i)
                if i<layer_count:expected.append(80+i*10 if i<main_count else 20+i)
            m.call(0x4DBD90,0,main,layer)
            actual=[m.read(layer_frames+i*0x8C+0x2C)-(layer_frames+i*0x8C+0x2C) for i in range(layer_count)]
            assert actual==expected
            rows.append(dict(main_count=main_count,layer_count=layer_count,delays=actual))
    return rows



def hidden_layers():
    """直接执行4C7E30，十一号位以后的记录不进入该运行时隐藏查询。"""
    m=OriginalGameWindows();actor=m.manager;item=m.manager+0x4000;data=m.manager+0x5000
    rows=[]
    for slot in (0,10,11,18):
        m.cpu.mem_write(actor+0x1DB0,bytes(19*4));m.write(actor+0x1DB0+slot*4,item)
        m.write(item+0x108,data,data+8);m.write(data,100,200)
        for layer in (0,100,200,300):
            result=bool(m.call(0x4C7E30,actor,layer)&255)
            assert result==(slot<=10 and layer in (100,200))
            rows.append(dict(slot=slot,layer=layer,result=result))
    return rows

def evidence():
    """保存原映像摘要及明确的替身范围，不把列表边界执行称为实际装备绘制验收。"""
    import hashlib
    from pathlib import Path
    root=Path(__file__).resolve().parents[1]
    return dict(exe_sha256=hashlib.sha256((root/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        scope='原主体/攻击双列表生命周期与帧配对；资源缓存和列表存储为边界，实际EQU绘制另验。',
        lifecycle=collect(),paired_delays=paired_delays(),hidden_layers=hidden_layers())


if __name__=='__main__':
    import json
    print(json.dumps(evidence(),ensure_ascii=False,indent=2))
