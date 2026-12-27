"""在固定 PE32 指令中核对炫纹倍率、原坐标、循环摆幅和物件索引，保留范围哈希。"""
from pathlib import Path
import argparse
import hashlib
import json
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows, ROOT, load_pe
from reference_mage_exe import static_columns
from reference_pvf import Archive

OUTPUT = ROOT / 'docs/pvf-script/evidence/battle-mage-chaser-exe.json'
RANGES = {
    '角色初始化':(0x72C4C0,0x72C528), '原角色公共初始化入口':(0x4EC6B0,0x4EC788),
    '自动周期初始化':(0x737DD5,0x737EE8), '属性计数的独立函数':(0x7543B0,0x75450A),
    '生成倍率': (0x72C010, 0x72C0E6), '生成和自动创建': (0x733D30,0x733FF0),
    '增益': (0x734060,0x7341F0), '发射及强压排序': (0x734AE0,0x7350B0),
    '直接命中': (0x7364E7,0x737120), '自动周期': (0x73AB35,0x73ABB4),
    '发射输入': (0x741146,0x741250), '强压输入': (0x741817,0x741B00),
    '强压动作': (0x74923A,0x7495A4), '强压升降及物件创建': (0x73C960,0x73CAC6),
    '强压效果': (0x739C8A,0x739DF0), '23030': (0x5FBA9B,0x5FBC40),
    '炫纹位置及运动': (0x68A340,0x68ABFC), '附加字段和攻击':(0x68AC00,0x68B260),
    '命中和爆炸':(0x68B270,0x68B609), '生命周期':(0x68B610,0x68BBB0),
    '换动作': (0x68BBB0,0x68C4E8),'变身开始':(0x745A26,0x745B19),
    '变身汇聚':(0x745DB0,0x745E47),'变身消耗':(0x746C2E,0x746CA6),
    '动作中断':(0x743B2B,0x743BA9),
    '原属性编号':(0x72B950,0x72B9A4),'AI 查询':(0x7358E0,0x73593C),
    '按属性查待机':(0x734220,0x7342A9),'增益选列':(0x730100,0x7302B4),
    '增益时长':(0x72C0F0,0x72C1A4),'待机摆动':(0x4A2510,0x4A2566),
    '被动封印':(0x561320,0x56139C),'封印功能图标':(0x560FD5,0x56101B),
    '图标绘制':(0x561D3F,0x561D74),'技能栏点击':(0xA46AD5,0xA46C46),
    '技能列表点击':(0x98C9DD,0x98CA3B),'读取功能封印':(0xB2C680,0xB2C6E2),
    '保存功能封印':(0xB2DE30,0xB2DE9F),
}

def positions(m):
    """只提供三角表分配结果，执行 BD2FA4 建表、68A340 和 C5C294 的真实浮点指令。"""
    for i in range(6):
        m.write(0x1291AF0 + i * 4, m.manager + 0x1000 * (i+1))
    m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
    m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
    m.cpu.emu_start(0xBD2FA4,0xBD3060,count=20000)
    rows=[]
    for transformed in [False,True]:
        for i in range(7):
            m.call(0x68A340,0,m.manager,m.manager+4,m.manager+8,i,int(transformed))
            xyz=list(struct.unpack('<3i',m.cpu.mem_read(m.manager,12)))
            rows.append(dict(bellatrix=transformed,order=i,offset=xyz))
    return rows

def ratios(m,pvf):
    """固定技能、背击、连击查询和 SKL 数据边界；分支比较、加一及倍率运算全在原函数完成。"""
    actor=m.manager
    skill=actor+0x7000
    m.write(actor+0xD4,actor+0x8000)
    m.write(actor+0x8114,actor+0x9000)
    for address,code in [(0x72BF90,'c20400'),(0x4F9880,'c3'),(0x549790,'c20400'),(0x562570,'c20800')]:
        m.cpu.mem_write(address,bytes.fromhex(code))
    def read(cpu,address,size,user):
        """按原调用约定提供四项输入。"""
        if address==0x72BF90:
            cpu.reg_write(UC_X86_REG_EAX,skill)
        elif address==0x4F9880:
            cpu.reg_write(UC_X86_REG_EAX,int(back))
        elif address==0x549790:
            cpu.reg_write(UC_X86_REG_EAX,combo)
        elif address==0x562570:
            col=m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
            cpu.reg_write(UC_X86_REG_EAX,static[col])
    m.cpu.hook_add(UC_HOOK_CODE,read)
    rows=[]
    for group,name in enumerate(['fire','water','dark','light','default']):
        static=static_columns(pvf,f'skill/mage/chaser{name}.skl')
        for back in (False,True):
            for combo in (0,18,19,20,48,49,50,51):
                value=m.call(0x72C010,actor,group,actor+0xA000)
                rows.append(dict(group=group,back=back,combo=combo,ratio=value))
    return rows

def auto_group(m, image, offset):
    """从两条原 mov 取初值，按 733FCE 传给 72B950 的跳转表，确认默认值是技能号。"""
    first, second = [struct.unpack_from('<i', image, offset(a)+6)[0] for a in (0x72C4F9,0x72F0DF)]
    assert first == second
    return {'initial_skill':first, 'group':m.call(0x72B950,m.manager,first),
            'groups':[m.call(0x72B950,m.manager,i) for i in range(5,10)]}


def evidence():
    """输入版本和每个关键区间均有独立哈希；执行窗口与只读反汇编窗口分开标明。"""
    path=ROOT/'dnf-client/Script.pvf'
    pvf=Archive.open(path)
    image,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    digest=hashlib.sha256(path.read_bytes()).hexdigest()
    assert digest=='a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697'
    m=OriginalGameWindows()
    return dict(exe=hashlib.sha256(image).hexdigest(),pvf=digest,version=pvf.version,
                ranges={name:dict(begin=hex(a),end_exclusive=hex(b),sha256=hashlib.sha256(image[offset(a):offset(a)+b-a]).hexdigest()) for name,(a,b) in RANGES.items()},
                indices=list(struct.unpack_from('<5i',image,offset(0xDDBCFC))),
                skills=list(struct.unpack_from('<5i',image,offset(0xDDBF74))),
                automatic=auto_group(m,image,offset),positions=positions(m),ratios=ratios(m,pvf),
                seals=[image[offset(a):offset(a)+100].decode('utf-16-le',errors='ignore').split(chr(0))[0]
                       for a in [*struct.unpack_from('<2I',image,offset(0x1076C78)),0xD31F90]],
                offsets=[dict(time=ms,x=signed(m.call(0x4A2510,0,-3,3,ms,400)),z=signed(m.call(0x4A2510,0,-5,5,ms,70)))
                         for ms in [0,1,69,70,71,139,140,200,399,400,401,799,800]])

def signed(value):
    """EAX 返回的有符号坐标不能按无符号数写入证据。"""
    return struct.unpack('<i',struct.pack('<I',value))[0]

def main():
    """默认校验既有证据，显式传入 --write 才重建。"""
    parser=argparse.ArgumentParser()
    parser.add_argument('--write',action='store_true')
    args=parser.parse_args()
    data=evidence()
    if args.write:
        OUTPUT.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    assert json.loads(OUTPUT.read_text(encoding='utf-8'))==data
    print('核对通过',len(data['ranges']),'个区间，',len(data['ratios']),'组倍率，',len(data['positions']),'组坐标')

if __name__=='__main__':
    main()
