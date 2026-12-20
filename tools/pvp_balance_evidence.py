"""复核普通决斗场等级平衡所用原指令、数据表和客户端脚本路径。"""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import json
import re
import struct
import sys

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import load_pe

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_ani import parse
from reference_pvf import Archive

VERSION = '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
RANGES = [
    (0x91D200, 0x91D449, '技能区段选择'),
    (0x56450C, 0x56499F, '转职及二次转职可学等级上限'),
    (0x4D9B00, 0x4D9B40, '角色等级参数转发'),
    (0x562690, 0x562990, '等级列和伤害列两条入口'),
    (0x44C490, 0x44C576, '普通频道每行十三个倍率和基准等级'),
    (0x44C7C4, 0x44C855, '从属对象、技能伤害及冷却声明'),
    (0xB19D60, 0xB19E18, '规则表及基准等级选择'),
    (0xB1AF30, 0xB1B13F, '登记等级和列寻址'),
    (0x44A0D0, 0x44A17C, '按等级分派'),
    (0x44AB70, 0x44AC88, '按基准等级与对象分派'),
    (0x451B60, 0x451BB4, '房内对象查表'),
    (0x56C54B, 0x56C602, '本人进房登记既有角色'),
    (0x56BE73, 0x56BEB0, '新增角色登记'),
    (0xB1B390, 0xB1B5D0, '登记对象等级及从属对象分支'),
    (0xB1B9C0, 0xB1BB49, '读取角色等级后重算'),
    (0x4DB0E0, 0x4DB0F0, '启动角色天平状态'),
    (0x4EC9B0, 0x4ECD50, '主动画、粒子、声音、停止与聊天'),
    (0x4DE3C0, 0x4DE766, '体力、基础 HP、属性与当前资源'),
    (0x4BDF40, 0x4BE05D, '装备之前应用四维倍率'),
    (0x4DE204, 0x4DE258, '入场记录的重量由十分位还原'),
    (0x4BFD60, 0x4BFFAE, '重算时按顺序复制各组属性'),
    (0x4C56E1, 0x4C5777, '复制重量基值与倍率'),
    (0x7A6880, 0x7A6897, '按组号选取角色属性'),
    (0x4CD380, 0x4CD3B3, '受击者的有效重量'),
    (0x4C8BB0, 0x4C8BE7, '浮空力、重量与速度换算'),
    (0x4CA6DA, 0x4CA89B, '受击时读取结算重量并按固定重力求距离'),
    (0x4C9260, 0x4C94AC, '地图重力、浮空累计与重设加速度'),
    (0x4CAB97, 0x4CAC84, '浮空距离取样与写入竖直运动'),
    (0x45B7C0, 0x45B864, '装备固定 HP'),
    (0x45E925, 0x45E9A6, '固定属性追加'),
    (0x5B0E8E, 0x5B0FE6, '附加状态 HP 和 MP'),
    (0x4BCCC0, 0x4BCE2A, '角色攻击力'),
    (0x9366A0, 0x9367A0, '伤害攻击端'),
    (0x936960, 0x936AC0, '伤害防御端'),
    (0x9373F0, 0x937816, '攻防合并及无视防御'),
    (0xB1C7D8, 0xB1C910, '交战切换'),
    (0x434E80, 0x434EE0, '复活回调'),
    (0x4E0950, 0x4E0B60, '遍历生效技能启动开场冷却'),
]
CALLS = {
    0x4DB0E0: (0x56C590, 0x56BE9F),
    0xB1B9C0: (0x56C585,),
    0xB1B390: (0xB1BB24,),
    0x4E0950: (0xB1C906, 0x434EB5),
    0x44A0D0: (0x4DE456, 0x56291A, 0x562929),
    0x44AB70: (0x45B7EE, 0x45E94E, 0x5B0EBC, 0x5B0F97, 0x78EA2A, 0x79F568, 0x79F5BF),
    0x44ABC0: (0x4BDF94, 0x4BDFCB, 0x4BE002, 0x4BE039, 0x4BCE02,
               0x936772, 0x936A5D, 0x937724, 0x9377AC, 0x9377E6),
    0x449F70: (0x5628E7, 0x562978),
    0x4BFF90: (0x4CF6DA,),
    0x4BDF40: (0x4BFF9B,),
    0x4BFD60: (0x4BFFA3,),
    0x4C4AA0: (0x4BDF5E, 0x4BFE06, 0x4BFE68),
    0x4CD380: (0x4CA6E2,),
    0x4C8BB0: (0x4CA841, 0x4CA867),
    0x4C9260: (0x4CA87A, 0x4C9395, 0x4C93A5),
    0x4C9380: (0x4C94A1, 0x4CAC4C),
    0x522C00: (0x4C93B8,),
    0x522B60: (0x4CAC7F,),
    0x562690: (0x562786, 0x56282D, 0x562863, 0x56287C, 0x56289C, 0x5628B5),
}
SKILL_SITES = """
79D168 79D19B 6F02FB 6F0328 70D9A5 70D9D2 74741F 747452 76C8AC 76C8D9
7945E6 794616 6F271E 6F274B 677826 677859 74E9D0 74E9EC 74EA35 74EA51
76DECD 76DEFF 76E1C7 76E1F9 75DD41 75DD62 4E23F6 5F21F3 5F2255
794F0F 795150 795187 79576C 795805 79596D 79AAE8 79AB1A 79AF63 79CB53
79CC02 798171 7986A7 79A85D 79A88F 79A935 79A967 79AA34 79AA66 797855
7891B5 789211 789231 79643A 78ADF8 78AE2D 795FD5 78AB6A 78887D 79C9D4
790BBB 798F4F 78A05C 78A078 78944D 7894FF 78951A 789DC0 789E60 79217A
7925AD 78340D 783429 799F85 7898F0 789913 78BF29 78BF42 78BF76 78BF8F
79B252 79B26B 78BAE5 78BB16 79BB19 787D4D 79E8FB 79E01A 79E0B3 785EBF
"""


def executable():
    """校验地址处的直接调用、天平参数及每段指令的摘要。"""
    raw, base, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    assert sha256(raw).hexdigest() == VERSION and base == 0x400000
    def target(site):
        """解析 x86 相对调用。"""
        pos = offset(site)
        assert raw[pos] == 0xe8, hex(site)
        return site + 5 + struct.unpack_from('<i', raw, pos + 1)[0]
    calls = {}
    for dest, sites in CALLS.items():
        for site in sites:
            assert target(site) == dest, hex(site)
            calls[f'{site:08X}'] = f'{dest:08X}'
    for key in SKILL_SITES.split():
        site = int(key, 16)
        dest = target(site)
        assert dest in (0x4D9B00, 0x562760), (key, hex(dest))
        calls[f'{site:08X}'] = f'{dest:08X}'
    cs = Cs(CS_ARCH_X86, CS_MODE_32)
    timings = {}
    for addr in (0x4ECA91, 0x4ECB6A, 0x4ECBD0, 0x4ECBFA, 0x4ECC2D):
        pos = offset(addr)
        ins = next(cs.disasm(raw[pos:pos+8], addr))
        value = int(ins.op_str.split(', ')[-1], 16)
        if ins.mnemonic == 'push':
            value = raw[offset(value):offset(value)+180].decode('utf-16le', 'replace').split(chr(0))[0]
        timings[f'{addr:08X}'] = value
    ranges = [dict(start=f'{a:08X}', end_exclusive=f'{b:08X}', meaning=label,
                   sha256=sha256(raw[offset(a):offset(b)]).hexdigest()) for a,b,label in RANGES]
    return dict(sha256=VERSION, base=hex(base), ranges=ranges, calls=calls, libra=timings)


def scripts():
    """按整个 PVF 路径表清点 ANI，按文件和区段分别统计职业技能。"""
    path = ROOT/'dnf-client/Script.pvf'
    pvf = Archive.open(path)
    files = sorted(k for k in pvf.by_path if k.startswith('skill/') and k.endswith('.skl'))
    sections = [(k, block.strip()) for k in files for block in re.findall(
        r'\[pvp\](.*?)\[/pvp\]', pvf.read(k).decode('cp949'), re.S)]
    tags = Counter(tag for _,s in sections for tag in re.findall(r'\[[^/\]]+\]', s))
    repeated = [k for k,n in Counter(k for k,_ in sections).items() if n>1]
    ani = sorted(k for k in pvf.by_path if k.endswith('.ani') and 'pvp' in k.casefold())
    obj = 'passiveobject/actionobject/breakableobject/'
    assert b'action/pvp_totem.act' in pvf.read(obj+'pvp_totem.obj').lower()
    assert b'../animation/pvp_totem.ani' in pvf.read(obj+'action/pvp_totem.act').lower()
    frames = parse(pvf.read('common/etc/animation/levelnormalizelibra.ani'))['frames']
    delay = sum(p['value']['value'] for f in frames for p in f['parameters'] if p['tag']=='[DELAY]')
    text = pvf.read('etc/etcparameter.etc').decode('cp949')
    values = text.split('[PVP equalization]')[1].split('[/PVP equalization]')[0]
    values = list(map(float,values.split()))
    assert len(values)%13 == 0
    rate = float(text.split('[PVP skill damage equalization rate]')[1].split()[0])
    return dict(sha256=sha256(path.read_bytes()).hexdigest(), skill_files=len(files),
                with_pvp=len(set(k for k,_ in sections)), sections=len(sections),
                repeated=repeated, nonempty=sum(bool(s) for _,s in sections), tags=tags,
                pvp_ani=ani, libra_frames=len(frames), duration_ms=delay, rows=len(values)//13,
                reference_levels=[i+1 for i,v in enumerate(values[::13]) if v==1], damage_rate=rate)


if __name__ == '__main__':
    output = ROOT/'docs/pvf-script/evidence/pvp-balance-exe.json'
    output.write_text(json.dumps(dict(exe=executable(),pvf=scripts()),indent=2,ensure_ascii=False)+'\n','utf8')
