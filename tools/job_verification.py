"""从工作区同版本 EXE、PVF 和重打包产物复核职业、被动对象与动作。"""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import json
import re
import struct
import subprocess
import sys
from exe_disasm import ROOT, export, load_pe
from version_manifest import load_sources

OUTPUT = ROOT/'artifacts/jobs'
EXE = ROOT/'raw-exe/DNF.exe'
HASH = '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
RANGES = [
    # 8513 与 814 的工厂路径、状态基数、基础动作、额外动作表和独立末动作。
    (0x610BCD,0x610C0B),(0x610DC5,0x610DE4),(0x6111A0,0x6111C2),(0x61244E,0x6124A2),
    (0x6125F0,0x612614),(0x5EDFF0,0x5EE041),(0x60C660,0x60C6C0),(0x4AC22D,0x4AC26E),
    (0x4AC9B8,0x4ACBBA),(0x4AD2EE,0x4AD310),(0x4AAB70,0x4AAD53),(0x4B0D20,0x4B0E64),
    # 原帧更新及攻击成功入口经 WHICH、ZPOS、DO BEHAVIOR 分派到具体行为。
    (0xAF3D04,0xAF3D1A),(0xAF3E64,0xAF3E6C),(0x58C7A0,0x58C800),(0xAE7840,0xAE78F7),
    (0xAE4FA0,0xAE5318),(0x4F952D,0x4F9576),(0xAE5820,0xAE5B6E),(0xAFDFE0,0xAFE05F),
    (0xAFED70,0xAFEEDF),(0xAFDB50,0xAFDBF2),(0xAFDF32,0xAFDFDF),(0xAFD5A0,0xAFD72D),
    (0x946928,0x946A79),(0x4A9F10,0x4A9F8D),(0xAEB670,0xAEB6FB),
    # SET ACTION 的指令读取、立即与结束请求、控制权、SET_STATE 发送和接收。
    (0xAF6A04,0xAF6A7B),(0xAF6D0A,0xAF6DD7),(0xAED4F0,0xAED5C4),(0xAEDA34,0xAEDB07),
    (0xAE3400,0xAE34A0),(0xAE6C30,0xAE6C70),(0xAE8AA6,0xAE8AC5),(0xAE78F7,0xAE7A6F),
    (0x4A8E70,0x4A8EB0),(0x4FC5B0,0x4FC6B7),(0x4FD040,0x4FD180),(0x942C54,0x942DC4),
    (0x4AA9E0,0x4AAB61),(0x43EEC0,0x43EF20),(0x4F9970,0x4F99C7),(0x4A6B90,0x4A6C22),
    # 当前 ACT 的主体、附加动画和命中回调，场景移除及末动作自身的回收。
    (0x4A8B33,0x4A8B52),(0x4A7D6F,0x4A7F41),(0x4A8550,0x4A859F),(0xAE5320,0xAE5440),
    (0x4A5DD0,0x4A5E5B),(0x9459A1,0x9459FC),(0x51DAA0,0x51DB2B),(0x51EB60,0x51EB91),
    (0x4ADA00,0x4ADB77),(0x4B0C20,0x4B0C91),(0x4ABC70,0x4ABD31),(0x4AA250,0x4AA289),
    # 技能使用通知先应用冷却，再按通知末位清除本次指令优惠。
    (0x945BA6,0x945CE7),(0x56BA90,0x56BADB),
    # 鬼斩与前踢的输入、额外动作、附加动画、攻击参数和退出。
    (0x78C38D,0x78C466),(0x788180,0x7882BC),(0x792FF8,0x79309F),(0x793E16,0x793E4C),
    (0x79447E,0x79464D),(0x794C6C,0x794E05),(0x6D8B80,0x6D8BF8),(0x6EACA8,0x6EAD12),
    (0x6ECAAC,0x6ECAC2),(0x6EDC27,0x6EDC3A),(0x6F256F,0x6F27EC),
    # 男女浮空弹复用普通射击，原动作表和发射器区间见下方普通攻击记录。
    (0x6FD721,0x6FD77D),(0x721FE4,0x72207E),(0x70CE6D,0x70CE99),(0x716FF1,0x717008),
    (0x7171AC,0x717267),(0x71BA2E,0x71BB17),(0x67990F,0x679964),
    # 公共施法、瞄准、投射物创建收发与工厂、攻击属性、拖尾渲染。
    (0x562520,0x562570),(0x7406FA,0x740854),(0x740B43,0x740CC9),(0x4E8AED,0x4E8EE1),
    (0x4ED45F,0x4ED78F),(0x4EA690,0x4EA798),(0x735300,0x73566F),(0x74E2E8,0x74EB54),
    (0x4E43F0,0x4E460B),(0x4FA3A0,0x4FAA32),(0x944CEE,0x9450BE),(0x93C890,0x93D493),(0x4DCC00,0x4DCDD7),
    (0x87E660,0x87E7B7),(0x87EDC0,0x87EF26),(0x455A80,0x455AA8),(0x93F750,0x93F783),
    (0x614A71,0x614A87),(0x614BBD,0x614BFC),(0x5F4610,0x5F4660),(0x69D010,0x69D47C),
    # 抓取的资格、阶段、目标位置、解除、伤害及身体碰撞对象。
    (0x4A61A0,0x4A61B7),(0x4A646A,0x4A65EA),(0x4A6770,0x4A6821),
    (0x75C821,0x75C839),(0x4E82D2,0x4E82F0),(0x408890,0x4088B0),(0x7A7E40,0x7A7E6C),
    (0x768020,0x768278),(0x76B754,0x76B7C8),(0x76D9DB,0x76E28F),(0x7624AA,0x76254D),
    (0x75E7C0,0x75E8AE),(0x4BC280,0x4BC360),(0x4CB93A,0x4CBBE4),(0x77AD40,0x77AD90),
    (0x5E1B30,0x5E1E41),(0x5E2A50,0x5E2C28),(0x75DB50,0x75DE90),(0x61592D,0x615943),
    (0x615FA1,0x615FE0),(0x5F12C0,0x5F1380),(0x6B5C70,0x6B6B50),
    # 角色动作声音、武器声音与公共受击链。
    (0x4A5F60,0x4A6010),(0x4498C0,0x449907),(0x4E3E70,0x4E4139),(0x7A6E60,0x7A6F55),
    (0x7A7ED0,0x7A7F40),(0x4CB76E,0x4CB816),(0x4C1E2B,0x4C1E82),(0x784331,0x784427),
    (0x793E4C,0x793EC0),(0x79CFAE,0x79D0B0),(0x79D2AE,0x79D310),(0x79D9D1,0x79DA37),
    (0x6DCFE5,0x6DD11A),(0x6F5E3D,0x6F5F92),(0x6F640D,0x6F6437),(0x707E9D,0x707FC5),
    (0x71BCBC,0x71BD1A),(0x71BE0E,0x71BEA5),(0x735DA3,0x735E9F),(0x73AFC2,0x73B112),
    (0x74D3A1,0x74D40E),(0x75D8B6,0x75D9AC),(0x774D48,0x774EEE),(0x762310,0x762485),
    (0x7790BB,0x779110),(0x762FEB,0x763050),
    # 普通弹构造、物理碰撞、第一次接触记录、销毁回调。
    (0x5F3690,0x5F3710),(0x49C040,0x49C137),(0x4AC130,0x4AC153),(0x6761D0,0x6762F0),
    (0x4A5CA0,0x4A5CB7),(0x523228,0x5232AA),(0x4F81E0,0x4F8310),(0x43E410,0x43E421),
    (0x675F10,0x675F74),(0x6791A0,0x679416),
    # 状态十二的入口前后、速度修正、两次起尘与轴方向门。
    (0x44C276,0x44C330),(0x70BC0D,0x70BC26),(0x70D1F9,0x70D2B3),(0x7160D4,0x716103),
    (0x7178A0,0x717931),(0x71ACD1,0x71ACF3),(0x71C620,0x71C9EA),(0x4C9040,0x4C9100),
    (0x4DAFB0,0x4DB120),(0x4EDB8E,0x4EDBB4),(0x4EE007,0x4EE038),(0x4E9116,0x4E91ED),
    (0x7842ED,0x784317),(0x74482D,0x744846),(0x7495A8,0x749627),(0x74D24B,0x74D262),
    (0x731510,0x731588),(0x7583E0,0x758424),(0x76C6F2,0x76C7F1),(0x774D00,0x774D17),
    (0x4DE8E0,0x4DE94B),(0x4D16D0,0x4D1740),(0x4E969A,0x4E975C),(0x4E9909,0x4E9912),
    (0x6DCDA0,0x6DD0A1),(0x707CB0,0x707F40),(0x735B50,0x735E26),(0x75D640,0x75D933),
    (0x6E93BA,0x6E946E),(0x72167C,0x721739),(0x741AF0,0x741BDC),(0x76771A,0x7677B2),
    (0x6F0210,0x6F0450),(0x70D8B0,0x70DBD8),(0x7473D0,0x7476B7),(0x76C7E0,0x76CA69),
    (0x73B016,0x73B0E2),(0x74D6AA,0x74D6C8),(0x7365D4,0x736854),(0x744846,0x7448E3),
    (0x73EC17,0x73EC48),(0x705710,0x705AED),(0x702E90,0x703160),(0x71611D,0x716A80),
    (0x717352,0x71773C),(0x71AEAE,0x71B12C),(0x71BF6D,0x71C650),(0x720FEB,0x72139C),
    (0x6FD950,0x6FDAB5),(0x6FE330,0x6FE6E9),(0x613B24,0x613C2D),(0x6797D0,0x679B20),
    (0x678310,0x678F2F),(0x6774F0,0x678140),(0x679B30,0x67A026),(0x900679,0x901847),
    (0x7A6DF0,0x7A6DFB),(0x7A6E10,0x7A6E1B),(0x7A9AE0,0x7A9AEB),(0x40FF90,0x40FFED),
    (0x676170,0x6761A6),(0x6FED00,0x6FED28),
    (0x4AA360,0x4AA442),(0x4AA6D0,0x4AA78C),(0x4AAE90,0x4AAF05),(0x4F97C0,0x4F9874),
    (0x6E833C,0x6E83B6),(0x71EAFB,0x71EB61),(0x73C534,0x73C5F1),(0x761C69,0x76225D),
    (0x705E50,0x7060A4),(0x728EE0,0x728F42),(0x71BB17,0x71BCBC),(0x521B70,0x521C05),
    (0x6FDE50,0x6FDF40),(0x67716A,0x6771D0),(0x4FB830,0x4FC060),(0x4A0F60,0x4A1750),
    (0x4CA65E,0x4CADCD),(0x522130,0x5221C0),(0x4BAC8E,0x4BAD30),(0x44ED03,0x44ED7D),(0x4CC623,0x4CCC39),
    (0xAD5DED,0xAD5EA7),(0x54A6E2,0x54A720),(0xB96144,0xB96180),
    (0x912CEB,0x913545),(0xAF438C,0xAF6033),(0xAF754E,0xAF7610),(0xAFA524,0xAFB0A0)
]


def write(path, data):
    """保持可复核的稳定格式。"""
    path.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8',newline='\n')


def static_evidence():
    """边界为同一 PE 的静态指令，不用执行游戏或操作用户桌面。"""
    raw,_,_,offset=load_pe(EXE)
    assert sha256(raw).hexdigest()==HASH
    export(EXE,RANGES,OUTPUT/'native.json')
    tables={}
    # 工厂的字节分发表区分同名水滴，接收分支和虚调用独立核对。
    for address, index, table, target in ((0x61a998,8513-0x2098,0x61a980,0x610bcd),
                                           (0x61a30c,814-800,0x61a2a0,0x6111a0)):
        slot = raw[offset(address+index)]
        assert struct.unpack_from('<I',raw,offset(table+slot*4))[0] == target
    assert struct.unpack_from('<I',raw,offset(0x946af4+5*4))[0] == 0x942c54
    assert struct.unpack_from('<I',raw,offset(0x946af4+0x17*4))[0] == 0x9459a1
    assert struct.unpack_from('<I',raw,offset(0x946af4+0x33*4))[0] == 0x946928
    assert struct.unpack_from('<I',raw,offset(0x58c800+4*4))[0] == 0x58c7e2
    for table in (0xd11ad4,0xd4cb04,0xd23c2c):
        tables[hex(table)]={hex(i):hex(struct.unpack_from('<I',raw,offset(table+i))[0])
                            for i in (0x20,0x64,0x100,0x10c,0x168,0x184,0x188,0x238,0x2a0,0x2a4,0x36c,0x370)}
    for table in [0xdf1844,0xdf2044,0xdf2844,0xdf304c,0xdf389c]:
        tables[hex(table)]={hex(i):hex(struct.unpack_from('<I',raw,offset(table+i))[0])
                            for i in [0x104,0x194,0x238,0x23c,0x330,0x490,0x4dc,0x4f8,0x644,0x670,0x698,0x69c,0x798,0x7fc]}
    # 分别核对状态减八、状态减十九、改写后的普攻，以及普通弹读取的父对象技能。
    dispatch = {hex(address): hex(struct.unpack_from('<I',raw,offset(address))[0])
                for address in (0x79fb64+(20-8)*4,0x6f8890+(48-19)*4,0x71a3e8+8*4,0xdf2844+0x7fc)}
    assert list(dispatch.values()) == ['0x79447e','0x6f256f','0x71611d','0x7a9ae0']
    assert struct.unpack_from('<ii',raw,offset(0xdcec58+8*8)) == (46,47)
    # 施法、虎袭及两个被动对象的状态入口、工厂分支和虚调用。
    for address, expected in (
        (0x4e9a74+(10-5)*4,0x4e8aed),(0x77946c+19*4,0x76d9db),
        (0x61acf8+5*4,0x614bbd),(0xd63634+0x374,0x69d0e0),(0xd63634+0x18c,0x69d040),
        (0x61adfc+29*4,0x615fa1),(0xd58c44+0x374,0x6b5c70),(0xd58c44+0x194,0x6b62f0),
    ):
        actual = struct.unpack_from('<I',raw,offset(address))[0]
        assert actual == expected, (hex(address),hex(actual),hex(expected))
        dispatch[hex(address)] = hex(actual)
    tables['initial_skills'] = dispatch
    tables['0xd60034']={hex(i):hex(struct.unpack_from('<I',raw,offset(0xd60034+i))[0])
                        for i in (0x2c,0xb4,0xb8,0x168,0x194,0x268,0x288,0x330,0x364)}
    # 三个分发表分别按状态减六、状态号、状态映射字节取址。
    slot = raw[offset(0x728700+12)]
    slide = {hex(k):hex(struct.unpack_from('<I',raw,offset(k))[0])
             for k in (0x71a28c+(12-6)*4,0x71a3e8+12*4,0x72868c+slot*4)}
    assert list(slide.values())==['0x70d1f9','0x7178a0','0x71c620']
    slide['0xdda914']=struct.unpack_from('<f',raw,offset(0xdda914))[0]
    points={hex(i):struct.unpack_from('<iii',raw,offset(i))
            for i in [0xdd4864,0xdd4870,0xdd4918,0xdd4b68,0xdd4b74,0xdd4c20,0xdd4888,0xdd48d0,0xdd487c,0xdd4b90,0xdd4bd8,0xdd4b80]}
    extras={hex(i):struct.unpack_from('<iiiiii',raw,offset(i)) for i in [0xdd4960,0xdd4c68]}
    write(OUTPUT/'tables.json',dict(sha256=HASH,vtables=tables,gunner_dash_attack=slide,positions=points,offsets=extras))


def verify_assets():
    """核对来源与重包的每个 IMG 哈希、脚本摘要及引用数量。"""
    sys.path.insert(0,str(ROOT/'tests'))
    from reference_pvf import Archive
    client=load_sources()['client']
    dest=ROOT/'dnf-client'
    manifest=json.loads((dest/'job-resources.json').read_text(encoding='utf-8'))
    archive=Archive((dest/'Script.pvf').read_bytes())
    actual=set()
    for package in manifest['packages']:
        assert sha256((client/package['source']).read_bytes()).hexdigest()==package['source_sha256']
        data=(dest/package['output']).read_bytes()
        assert sha256(data).hexdigest()==package['sha256']
        for item in package['entries']:
            at=item['offset']
            digest=sha256(data[at:at+item['bytes']]).hexdigest()
            assert digest==item['sha256']
            assert digest in [v['sha256'] for v in manifest['image_candidates'][item['path']]]
            actual.add(item['path'])
    assert actual==set(manifest['image_candidates'])
    for script in manifest['scripts']:
        assert sha256(archive.read(script['path'])).hexdigest()==script['sha256']
    return dict(images=len(actual),packages=len(manifest['packages']),scripts=len(manifest['scripts']))


def probe(package,name,output):
    """通过实际 Rust 解析器和执行器产生逐文件结果。"""
    result=subprocess.run(['cargo','run','--locked','-p',package,'--example',name],
                          cwd=ROOT,stdout=subprocess.PIPE,check=True)
    data=json.loads(result.stdout)
    write(OUTPUT/output,data)
    return data


def registered_failures(problems):
    """将逐文件诊断按当前 LST 反查。多个编号可共用同一 OBJ，不能用路径去重后再计数。"""
    from item_script_research import registry
    from reference_pvf import Archive
    archive = Archive.open(ROOT/'dnf-client/Script.pvf')
    entries = registry(archive, 'passiveobject/passiveobject.lst')
    registered = {str(row['id']): row['path'].lower() for row in entries}
    return dict(registered_failures={i:p for i,p in registered.items() if p in problems},
                missing_registered_paths={i:p for i,p in registered.items() if p not in archive.by_path})


def reason(message):
    """按第一个阻塞位置归类，保留原始消息供逐文件追溯。"""
    message=re.sub(r'^.*?\.act: (?:\d+: )?', '',message)
    if message.startswith('missing PVF') or 'not found' in message:
        return '引用路径不存在'
    if message.startswith('ANI ') or '.ani: ANI ' in message:
        return 'ANI 结构诊断'
    return message


def verify():
    """分别记录词法遍历、动作编译和实例运行，避免把空主体当成完整支持。"""
    OUTPUT.mkdir(parents=True,exist_ok=True)
    static_evidence()
    assets=verify_assets()
    inventory=probe('dnf-tools','object_inventory','inventory.json')
    runtime=probe('dnf-game','object_runtime','runtime.json')
    problems={p:v for p,v in runtime['errors'].items() if p.endswith('.obj')}
    counts=Counter(map(reason,problems.values()))
    no_motion=runtime['no_basic_motion']
    assert len(problems)+runtime['advanced']==inventory['files']['obj']
    assert runtime['timer']==[1,0] and runtime['survivors']==[[8752,[250,0,0]]]
    assert runtime['spawned'] and runtime['animated']
    summary=dict(assets=assets,files=inventory['files'],tags={k:len(v) for k,v in inventory['tags'].items()},
                 diagnostics=len(inventory['diagnostics']),programs=runtime['programs'],
                 definitions=runtime['definitions'],advanced=runtime['advanced'],
                 no_basic_motion=len(no_motion),first_errors=dict(counts.most_common()))
    write(OUTPUT/'verification.json',summary)
    if '--docs' in sys.argv:
        lines=['# 当前归档的 OBJ、PTL、ACT 原始标签','',
               '由 tools/job_verification.py --docs 重新生成。次数指脚本词法声明，运行范围见 [对象脚本](objects.md)。']
        for ext in ('obj','ptl','act'):
            lines+=['','## '+ext.upper(),'','| 原拼写 | 次数 |','|---|---:|']
            for key,count in inventory['tags'][ext].items():
                lines.append('| '+chr(96)+(key or '无标签正文').replace('|','\\|')+chr(96)+f' | {count} |')
        dest=ROOT/'docs/pvf-script'
        (dest/'object-tags.md').write_text('\n'.join(lines)+'\n',encoding='utf-8',newline='\n')
        write(dest/'generated/object-gaps.json',dict(summary=summary,diagnostics=inventory['diagnostics'],
              no_basic_motion=no_motion,first_error=problems,**registered_failures(problems),
              missing_effects=runtime['missing_effects'],strict_act_errors=runtime['strict_references']))
    print(json.dumps({k:v for k,v in summary.items() if k!='first_errors'},ensure_ascii=False))


if __name__=='__main__':
    verify()
