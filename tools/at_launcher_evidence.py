"""核对 97 直接引用和 22270 工厂，隔离执行原计时器及连按通知。"""
import json
from pathlib import Path
import struct
import re
from collections import Counter
from zipfile import ZipFile
from gunner_common_evidence import ROOT, Archive, OriginalGameWindows, original_pvf, load_pe, sha, registry, decode
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ECX
from common_skill_resources import parse

RANGES = {
    'enable': (0x702C07, 0x702C34), 'start':(0x72828b,0x728523),
    'state':(0x715db7,0x7160d4), 'end':(0x70cdce,0x70ce6d),
    'position':(0x4fa8f0,0x4faa32), 'factory':(0x603f70,0x603fff),
    'clock':(0xb2fa40,0xb2fb10), 'charge':(0x65b7d0,0x65b853),
    'release':(0x4a6770,0x4a6821),'view':(0x65baf0,0x65bbff),'commander':(0x6ff8a7,0x6ff90a),
    'camera':(0x65b860,0x65b900), 'render':(0x65bd10,0x65c194),
    'full':(0x65c3a0,0x65c906), 'dragon_and_pull':(0x65c950,0x65cb2e),
    'advance':(0x65cb30,0x65d3d4), 'init':(0x65d3e0,0x65d6e0),
    'transition':(0x65d6e0,0x65e0d8), 'packet':(0x65e0e0,0x65e4fc),
    'notice':(0x65e500,0x65e9ea),'udp':(0x4f8e50,0x4f8ec0),
    'sub_body':(0xdbe638,0xdbe6b8),'vtable':(0xd867b4,0xd86b2c),
}

def sample():
    """原连按次数到档位、实际发包参数与周期检查；仅替换对象标识和外部发包。"""
    game = OriginalGameWindows()
    obj = game.manager + 0x1000
    game.write(obj,game.manager)
    for slot in (0x40,0x44):
        game.write(game.manager+slot,game.stop+slot)
        game.cpu.mem_write(game.stop+slot,bytes.fromhex('31c0c3'))
    game.write(obj+0x7f4,5)
    notices=[]
    taps=0
    def notify(cpu,pc,size,context):
        """取 4F8E50 原调用栈中的类型和附加区长度。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        notices.append([taps,game.read(sp+16),game.read(sp+24)])
        cpu.reg_write(UC_X86_REG_EIP, game.read(sp))
        cpu.reg_write(UC_X86_REG_ESP,sp+4)
    game.cpu.hook_add(UC_HOOK_CODE,notify,begin=0x4f8e50,end=0x4f8e50)
    rows=[]
    for duration,count,limit in [(4000,16,20),(1897,7,9),(1320,1,5)]:
        notices.clear()
        game.write(obj+0x8a4,limit)
        game.write(obj+0x8a8,0)
        for taps in range(1,limit+3):
            game.call(0x65b7d0,obj)
        timer=obj+0x87c
        game.call(0xb2fa40,timer,duration//count,count-1,0,0)
        game.call(0xb2fa60,timer)
        times=[t for t in range(400,400+duration+200,10) if game.call(0xb2faa0,timer,t)&255]
        rows.append(dict(inputs=[duration,count,limit],effects=notices.copy(),reset=times,
                        final=game.read(timer+12)+200))
    return rows

def camera_sample():
    """65B860 只替换虚表的物件坐标、朝向和计时器读数，插值和阶段判断执行原指令。"""
    game=OriginalGameWindows()
    obj=game.manager+0x1000
    game.write(obj,game.manager)
    game.write(obj+0x8b0,1000)
    def clock(cpu,pc,size,context):
        """提供物件自己的经过时间，保留 65B890 减法。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        cpu.reg_write(UC_X86_REG_EAX,1000+age)
        cpu.reg_write(UC_X86_REG_EIP,game.read(sp))
        cpu.reg_write(UC_X86_REG_ESP,sp+4)
    game.cpu.hook_add(UC_HOOK_CODE,clock,begin=0xbc3b90,end=0xbc3b90)
    rows=[]
    for right in (0,1):
        for slot,value in ((0xcc,right),(0x98,1024)):
            code=game.stop+slot+right*32
            game.write(game.manager+slot,code)
            game.cpu.mem_write(code,b'\xb8'+struct.pack('<I',value)+b'\xc3')
        for phase,age,charged in ((2,0,False),(3,0,False),(3,150,False),(3,310,False),
                                  (4,0,False),(5,0,False),(5,1800,True),(6,0,True)):
            game.write(obj+0x7f4,phase)
            game.write(obj+0x8cc,5 if charged else -1)
            rows.append([right,phase,age,charged,game.call(0x65b860,obj)-1024])
    return rows


def arm_sample():
    """65D4D7…65D59D 对八个槽和全部展开帧运行原指令，仅替换 AD8030 的帧地址查询。"""
    game=OriginalGameWindows()
    frame=game.manager+0x1500
    def locate(cpu,pc,size,context):
        """每次返回同一个虚拟帧，累加偏移来自被执行程序。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        cpu.reg_write(UC_X86_REG_EAX,frame)
        cpu.reg_write(UC_X86_REG_EIP,game.read(sp))
        cpu.reg_write(UC_X86_REG_ESP,sp+8)
    game.cpu.hook_add(UC_HOOK_CODE,locate,begin=0xad8030,end=0xad8030)
    rows=[]
    for tube in range(8):
        game.write(game.stack-0x10,tube)
        for index in range(7,16):
            game.write(frame+8,0,0)
            game.cpu.reg_write(UC_X86_REG_ESP,game.stack-0x100)
            game.cpu.reg_write(UC_X86_REG_EBP,game.stack)
            game.cpu.reg_write(UC_X86_REG_ESI,index)
            game.cpu.emu_start(0x65d4d7,0x65d59d,count=500)
            assert game.cpu.reg_read(UC_X86_REG_EIP)==0x65d59d
            rows.append([tube,index,*struct.unpack('<2i',game.cpu.mem_read(frame+8,8))])
    return rows


def dragon_sample():
    """验证 65C950 和 65C9A0 仅为主炮命中的龙族调用同一倍率的乘除操作。"""
    game=OriginalGameWindows()
    obj=game.manager+0x1000
    monster=game.manager+0x2000
    array=game.manager+0x3000
    notices=[]
    def scale(cpu,pc,size,context):
        """记录两次外部运算的目的字段和倍率源，运算本身不在该样本范围。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        notices.append([hex(pc),hex(cpu.reg_read(UC_X86_REG_ECX)-obj),hex(game.read(sp+4)-obj)])
        cpu.reg_write(UC_X86_REG_EIP,game.read(sp))
        cpu.reg_write(UC_X86_REG_ESP,sp+8)
    for a in (0x4ae1f0,0x5151a0):
        game.cpu.hook_add(UC_HOOK_CODE,scale,begin=a,end=a)
    rows=[]
    for stage in (3,4,5,6):
        game.write(obj+0x7f4,stage)
        for categories in ([],[10],[1,10,24],[1,24]):
            notices.clear()
            game.write(monster+0x1f8,array,array+4*len(categories))
            if categories:
                game.write(array,*categories)
            for address in (0x65c950,0x65c9a0):
                game.call(address,obj,monster,0,0)
            rows.append([stage,categories,notices.copy()])
    return rows


def collect():
    """按当前原档、脚本、虚表和中继正文记录可比对摘要。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    pvf=original_pvf()
    local=Archive.open(ROOT/'dnf-client/Script.pvf')
    with ZipFile(next((Path.home()/'Downloads/源码').glob('Citris60-Server-src-*.zip'))) as archive:
        relay=archive.read(next(f for f in archive.namelist() if f.endswith('/PeerRelayServer.cs')))
    assert b'forwarded = frame[..length].ToArray()' in relay
    inputs={}
    for path in sorted(pvf.by_path):
        if path in ('character/gunner/atgunner.chr','data/skill/gunner.sd','skill/atgunnerskill.lst') or (
            'ancienttrigger' in path and not path.startswith('equipment/')):
            body=pvf.read(path)
            assert body==local.read(path),path
            inputs[path]=sha(body)
    jobs=Counter()
    apcs=[]
    profile=[]
    for row in registry(pvf,'aicharacter/aicharacter.lst'):
        path=row['path']
        raw_profile=pvf.read(path)
        doc=' '.join(decode(raw_profile)[1].split())
        match=re.search(r'\[minimum info\] \S+ (\d+) (\d+) ',doc)
        assert match is not None,path
        job,growth=map(int,match.groups())
        jobs[job]+=1
        profile.append([row['id'],path,sha(raw_profile)])
        if job==5 or re.search(r'(?<!\d)22270(?!\d)',doc):
            learned={}
            for tag,values in re.findall(r'\[(quick skill|skill)\] ([^\[]*)',doc):
                numbers=list(map(int,values.split()))
                assert not len(numbers)%2
                learned[tag]=list(zip(numbers[::2],numbers[1::2]))
            apcs.append([row['id'],path,job,growth,learned])
    aic=dict(jobs=dict(jobs),matches=apcs,profile_sha256=sha(json.dumps(profile).encode('ascii')))
    boxes={}
    for stage in ('appear','sub','main'):
        doc=parse(pvf.read(f'passiveobject/character/gunner/animation/ancienttrigger/hit{stage}.ani'))
        boxes[stage]=[[v['value']['value'] for v in f['boxes']] for f in doc['frames']]
    classes=json.loads((ROOT/'docs/pvf-script/evidence/passive-lifecycle-exe.json').read_bytes())
    assert classes['exe_sha256']==sha(raw) and 22270 in classes['allocated_constructors']['0x603f70']
    return dict(exe=sha(raw),pvf=sha(pvf.data),relay=sha(relay),files=inputs,
                ranges={k:[hex(a),hex(b),sha(raw[offset(a):offset(b)])] for k,(a,b) in RANGES.items()},
                body_offsets=struct.unpack_from('<32i',raw,offset(0xdbe638)),
                aic=aic, boxes=boxes, samples=sample(), camera=camera_sample(),
                arms=arm_sample(),dragon=dragon_sample())

if __name__=='__main__':
    (ROOT/'docs/pvf-script/evidence/at_launcher.json').write_text(
        json.dumps(collect(),indent=2,ensure_ascii=False)+'\n',encoding='utf8')
