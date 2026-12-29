"""在隔离的原 CPU 指令中验证六处隐匿切割入口、技能读取、创建实参和 CNVeiledCut 状态槽选择。"""
from __future__ import annotations
import json
import re
import struct
import zipfile
from pathlib import Path
from gunner_common_evidence import Archive, ROOT, OriginalGameWindows, load_pe, original_pvf, registry, sha
from gunner_skill_resources import filename_key, read_index
from item_script_research import decode
from reference_gunner_melee_exe import skill_data
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_EIP

RECORD = ROOT / "docs/pvf-script/evidence/at_ranger_cut.json"
RANGES = [
    (0x70DB35, 0x70DB8E), (0x70D4EC, 0x70D50E), (0x70EA96, 0x70EAB8),
    (0x70DDCA, 0x70DDEE), (0x71CD62, 0x71CD7E), (0x712CB3, 0x712CD5),
    (0x70D92C, 0x70D975), (0x7010A0, 0x70127F), (0x4FA8F0, 0x4FAA3E),
    (0x4FA3A0, 0x4FA600), (0x603B00, 0x603DA2), (0x5EBEF0, 0x5EBF6E),
    (0x944CEE, 0x94504C), (0xADBF73, 0xADBFE2),
]


def run():
    """保留原入口跳转、伤害扣减和 4FA8F0 朝向计算，外部技能管理器、场景和坐标由用例提供。"""
    m = OriginalGameWindows()
    table, actor, buf, skl = (m.manager + n for n in (0, 0x1000, 0x6000, 0x7000))
    m.write(actor, table)
    m.write(0xFC5CAC, 512, buf, 0)
    m.write(table + 0x2CC, 0x4FA8F0)
    for slot, n in ((0x670,1), (0x6A0,1), (0x1DC,0), (0xCC,0), (0x98,0),
                    (0x9C,0), (0xA0,0), (0x68,0), (0x174,0)):
        m.write(table + slot, m.stop + slot)
        m.cpu.mem_write(m.stop + slot, struct.pack('<BH',0xC2,n*4))
    for address, count in ((0x4A8E70,0), (0x562690,8), (0x562760,6), (0x4A9D80,2)):
        m.cpu.mem_write(address,struct.pack('<BH',0xC2,count*4))
    calls = []
    reads = []
    pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
    width, levels, _ = skill_data(pvf, "skill/atgunner/veiledcut.skl")
    assert width == 10
    rank, controlled, right = 1, True, True
    entries = [(0x70DB35, 0x70DB8E), (0x70D4EC, 0x70D50E), (0x70EA96, 0x7160D4),
               (0x71CD62, 0x720F07), (0x712CB3, 0x7160D4), (0x70DB74, 0x70DB8E)]

    def record(cpu, pc, size, user):
        """按外部查询实参返回实际 SKL 数值，并保留原 4FA3A0 被调用时的完整参数。"""
        esp = cpu.reg_read(UC_X86_REG_ESP)
        slot = pc - m.stop
        if pc == 0x4FA3A0:
            args = list(struct.unpack("<12I", cpu.mem_read(esp+4,48)))
            assert args[0] == args[7] == actor and args[8:] == [14,buf,0,0]
            calls.append(dict(object=args[1], bonus=struct.unpack("<i",cpu.mem_read(esp+12,4))[0],
                              xyz=args[3:6], direction=args[6], bytes=cpu.mem_read(buf,14).hex(),
                              columns=reads.copy()))
            cpu.emu_stop()
            return
        if pc == 0x4A8E70:
            value = int(controlled)
        elif slot in (0x670,0x6A0):
            assert m.read(esp+4) == 94
            value = rank if slot == 0x670 else skl
        elif slot in (0xCC,0x98,0x9C,0xA0,0x68,0x174,0x1DC):
            value = {0xCC:int(right),0x98:313,0x9C:213,0xA0:19,0x68:1,0x174:0,0x1DC:60}[slot]
        elif pc in (0x562690,0x562760):
            column, level, owner = struct.unpack("<III",cpu.mem_read(esp+4,12))
            assert owner == actor and rank == level and m.read(esp+24) == 13
            reads.append(column)
            value = levels[width*(level-1)+column]
        elif pc in (0x603BF3,0x603D7E):
            cpu.emu_stop()
            return
        else:
            return
        cpu.reg_write(UC_X86_REG_EAX, value)

    m.cpu.hook_add(UC_HOOK_CODE, record)
    result, gates = [], 0
    for old in (0,8,11,19):
        for controlled, rank in ((False,1), (True,0), (True,1), (True,6)):
            for right in (False,True):
                for entry, end in entries:
                    for reg, value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_ESP,m.stack),
                                       (UC_X86_REG_EBP,m.stack+1024)):
                        m.cpu.reg_write(reg,value)
                    m.write(m.stack+1024-0x2C,old)
                    if entry == 0x71CD62:
                        m.cpu.emu_start(0x70DDCA,0x7160D4,count=20)
                        assert m.cpu.mem_read(actor + 0x357C,1)[0] == int(old not in (0,11))
                    calls.clear()
                    reads.clear()
                    m.cpu.emu_start(entry,end,count=400)
                    assert m.cpu.reg_read(UC_X86_REG_EIP) in (end,0x4FA3A0)
                    assert len(calls) == int(old not in (0,11) and controlled and rank > 0)
                    gates += 1
                    if calls:
                        result.append(dict(start=f'{entry:X}',old=old,rank=rank,**calls[0]))
    # 603BE0 的槽搜索保留在原映像中，停在写槽前或已满的跳转目标。
    choices = []
    for values in ([18,18,18], [3,18,18], [3,9,18], [3,9,2]):
        m.write(actor+0x620,*values)
        m.call(0x603B60,actor,buf,14)
        slot = m.cpu.reg_read(UC_X86_REG_EAX) if m.cpu.reg_read(UC_X86_REG_EIP)==0x603BF3 else None
        choices.append(slot)
    return dict(cases=gates, create=result, slot=choices)


def resource(path, kind, client):
    """分别从原版和已选择重打包的目标中读回实际条目，核对正文。"""
    manifest = json.loads((ROOT/f'dnf-client/at_ranger_sonic-{kind}.json').read_bytes())
    for p in manifest['packages']:
        for item in p['entries']:
            name = item if isinstance(item,str) else item['path']
            if name != path:
                continue
            output = p.get('output',p.get('path'))
            source = ('ImagePacks2/'+item['source'] if kind=='resources' else
                      'SoundPacks/'+Path(output).name.removeprefix('at_ranger_sonic_'))
            bodies = []
            for file in [client/source, ROOT/'dnf-client'/output]:
                with file.open("rb") as fp:
                    row, = (e for e in read_index(fp,file.stat().st_size,filename_key(ROOT/'raw-exe/DNF.exe'))
                            if e['path'].lower() == path)
                    fp.seek(row['offset'])
                    bodies.append(fp.read(row['bytes']))
            assert bodies[0] == bodies[1]
            return dict(path=path,source=source,output=output,sha256=sha(bodies[0]))
    raise ValueError(path)


def collect():
    """对照原表、注册对象、脚本、IMG 与声效，记录有效代码范围及定点创建实参。"""
    client = Path.home()/'Downloads/Citris60-1.1.0-full/Citris-60'
    s, dst = original_pvf(), Archive.open(ROOT/"dnf-client/Script.pvf")
    raw, _, _, offset = load_pe(ROOT/"raw-exe/DNF.exe")
    table = {row['id']:row['path'] for row in registry(s,"skill/atgunnerskill.lst")}
    assert table[94]=='skill/atgunner/veiledcut.skl'
    samples = run()
    indices = {row["object"] for row in samples["create"]}
    object_list = "passiveobject/passiveobject.lst"
    objects = [entry for entry in registry(s,object_list) if entry['id'] in indices]
    assert objects == [entry for entry in registry(dst,object_list) if entry['id'] in indices]
    assert len(objects) == len(indices) == 6
    paths = {table[94], "skill/atgunnerskill.lst", "character/gunner/atgunner.chr"}
    for row in objects:
        path = row["path"]
        paths.add(path)
        _, body = decode(s.read(path))
        for tag in ("basic motion","etc motion","attack info"):
            name = re.search(r"\[" + tag + r"\]\s*`([^`]+)`", body)[1]
            row[tag] = path.rsplit('/', 1)[0] + '/' + name.lower().replace('\\','/')
            paths.add(row[tag])
    files = {}
    for path in sorted(paths):
        data = s.read(path)
        assert dst.read(path) == data
        files[path] = sha(data)
    resources = [resource('sprite/character/gunner/effect/veiledcut/veiledcut.img','resources',client),
                 resource('sounds/char/priest/weapon/scythe_master.wav','audio',client)]
    with zipfile.ZipFile(Path.home()/'Downloads/源码/Citris60-Server-src-20261206.zip') as z:
        relay = z.read("Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs")
    assert raw[offset(0xFE4620):].split(b'\0',1)[0]==b'.?AVCNVeiledCut@@'
    return dict(exe=sha(raw),pvf=sha(s.data),runtime_pvf=sha(dst.data),relay=sha(relay),files=files,
                resources=resources, ranges={f'{i:X}..{j:X}':sha(raw[offset(i):offset(j)]) for i,j in RANGES},
                objects=objects, samples=samples)


if __name__ == "__main__":
    RECORD.write_text(json.dumps(collect(),ensure_ascii=False,indent=2)+'\n',encoding='utf8')
