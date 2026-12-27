"""从 Citris-60 的战斗法师动作、技能预载及原指令取资源，按实际依赖重组增量包。"""
import json
import re
import struct
from capstone import Cs, CS_ARCH_X86, CS_MODE_32, CS_OP_IMM, CS_OP_MEM

from audio_resources import build as build_audio, npk
from dungeon_resources import collect_maps
from exe_disasm import load_pe
from item_script_research import wide_string
from noirpera_apc_audit import Archive, ROOT, collect_apcs, item_registry, registry, section
from noirpera_apc_resources import mounted_images as room_images
from pvf_paths import relative
from version_manifest import load_sources

GROUP = 'battle-mage'
ROOT_DIR = ROOT / 'dnf-client'
EVIDENCE = ROOT / 'docs/pvf-script/evidence/battle-mage-resources.json'
CHARACTER = 'character/mage/mage.chr'
MOTIONS = (0, 1, 2, 3, 4, *range(6, 21))
ATTACKS = (0, 1, 2, 3, *range(7, 23))
OBJECTS = (*range(23002, 23007), 23024, *range(23028, 23033), 23037)
SKILLS = (1, *range(5, 11), 13, 33, 35, 36, 39, 40, 60, *range(65, 73), 83, 84, 185)

# 每一项为指令起始 VA。只取当前 EXE 的直接读取项，不按图集名反推其他脚本。
DIRECT = (
    # 560FDB、560FF9 先压入封印控件的两种帧号，再取同一 IMG。
    0x560FE4, 0x561002,
    # 炫纹属性附加、追击、爆炸及炫纹强压。
    0x5B5C4D, 0x5B5C54, 0x5B5C5B, 0x5B5C62, 0x5B5C69, 0x68BDD0, 0x68BE8D,
    0x68A71B, 0x72CAAA, 0x734BFC, 0x68BA96, 0x75367F, 0x75368A,
    0x739D98, 0x7492FF, 0x74934D, 0x74940C, 0x749516, 0x749581, 0x749596,
    0x73AB50, 0x5ECC95, 0x5FBB74,
    # 普攻、龙牙、天击、圆舞棍、碎霸、流星闪影击。
    0x735F3D, 0x735F9B, 0x74D3BB, 0x74D3CA, 0x74D281, 0x74DC7A, 0x744D29, 0x744D77,
    0x744F00, 0x73C2DC, 0x747656, 0x7475DF, 0x7475F4, 0x73C5BC, 0x73C5E4,
    0x748756, 0x748AEB, 0x748BE0, 0x74890A, 0x748CF4, 0x73C73B, 0x73C8AB, 0x73C8E8,
    0x73C349, 0x73C35E, 0x73C396, 0x747907, 0x73CBC4, 0x73CD0B, 0x7491E1,
    0x748DCC, 0x748FDE, 0x73CB8F, 0x73CCD6, 0x7370DA, 0x7370FD,
    # 强袭流星打及煌龙偃月。
    0x747DCD, 0x747E11, 0x747E55, 0x747E99, 0x747EDD, 0x747F21, 0x747F65,
    0x747F9F, 0x74808F, 0x7480A4, 0x7480D3, 0x7480E8, 0x748113, 0x748354,
    0x748467, 0x748576, 0x73C065, 0x73C124, 0x74533B, 0x74534E, 0x73CDE9,
    0x73CDFE, 0x745823, 0x73D0F6, 0x7458C8,
    # 变身前中后、双层动作、独立效果、直接索引的界面和变身后的声音组。
    0x7459E8, 0x745B25, 0x745B3A, 0x745BCF, 0x745C13, 0x745C54, 0x745C95,
    0x745CD6, 0x745D17, 0x745EF1, 0x745F35, 0x745F89, 0x745FCD, 0x746021,
    0x746065, 0x7460B9, 0x7460FD, 0x746151, 0x746195, 0x7461E9, 0x74622D,
    0x746281, 0x7462C5, 0x746319, 0x74635D, 0x7463B1, 0x746582, 0x7465CF,
    0x74662C, 0x746679, 0x7466C6, 0x746723, 0x746770, 0x73D5DD, 0x746BBD,
    0x746BDA, 0x746CAF, 0x746CC4, 0x746EF1, 0x746F92, 0x74713B, 0x7471A1,
    0x7471B6, 0x7472D9, 0x747327, 0x7473A9, 0x7473BE, 0x5B95B4, 0x7372C6,
    0x738A46, 0x74D332, 0x74D341, 0x74D35B, 0x74D379, 0x74D39A, 0x7AA504,
    0x7AA6A4, 0x752019, 0x753532, 0x75356C, 0x753592, 0x7535FE, 0x753629, 0x753654,
)
TEMPLATES = {0x745132: 3, 0x7451AF: 3, 0x74522D: 2, 0x745498: 2, 0x73D45E: 2,
             0x746431: 3, 0x746495: 3, 0x746506: 3, 0x7467E5: 3}


def mounted_images(root, exclude):
    """房间图集之外，派生指令在 GameUi 的技能槽绘制，共用其已挂载的魔法师 SkillIcon。"""
    result = room_images(root, exclude)
    manifest = json.loads((root / 'skill-quickslot-resources.json').read_bytes())
    result.update(row['path'] for pack in manifest['packages'] for row in pack['entries'])
    return result


def flip_references():
    """列出所查范围内直接调用 4BA080 的指令，保留间接调用与范围外代码的验证边界。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if npk.digest(raw) != npk.EXE_SHA256:
        raise ValueError('原指令与已核对的 Citris-60 版本不符')
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    engine.skipdata = True
    ranges = [(0x72BAF0, 0x754000), (0x68A000, 0x68CBE0), (0x5B5BF0, 0x5B6010),
              (0x5B9280, 0x5B9890), (0x5FBA40, 0x5FBE50)]
    return [dict(start=hex(a), end=hex(b),
                 calls=[hex(pc) for pc, _, opcode, target in engine.disasm_lite(raw[offset(a):offset(b)], a)
                        if opcode == 'call' and target == '0x4ba080']) for a, b in ranges]


def native():
    """校验原指令的操作数，读取字符串和五种炫纹的指针表与粒子数量。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if npk.digest(raw) != npk.EXE_SHA256:
        raise ValueError('原指令与已核对的 Citris-60 版本不符')
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    engine.detail = True

    def operand(va):
        """提取已核对指令中的地址立即数或索引表地址。"""
        ins = next(engine.disasm(raw[offset(va):offset(va)+15], va, count=1))
        last = ins.operands[-1]
        if ins.mnemonic == 'mov' and last.type == CS_OP_MEM:
            return last.mem.disp
        if ins.mnemonic in ('push', 'mov') and last.type == CS_OP_IMM:
            return last.imm
        raise ValueError(hex(va))

    def table(va):
        """按 EXE 的火、水、暗、光、无属性顺序保留五行原值。"""
        return struct.unpack_from('<5I', raw, offset(operand(va)))

    rows = []
    for va in sorted((*DIRECT, *TEMPLATES)):
        ptr = operand(va)
        name = wide_string(raw, offset, ptr)
        if not name:
            raise ValueError(hex(va))
        for i in range(1, TEMPLATES.get(va, 1) + 1):
            rows.append(dict(entry=hex(va), pointer=hex(ptr), name=name % i if va in TEMPLATES else name))
    for va in (0x68AE2D, 0x68B383, 0x68BFE4, 0x734C13):
        for index, ptr in enumerate(table(va)):
            rows.append(dict(entry=hex(va), table=hex(operand(va)), index=index, pointer=hex(ptr),
                             name=wide_string(raw, offset, ptr)))
    pattern = wide_string(raw, offset, operand(0x68B42A))
    for ptr, count in zip(table(0x68B421), table(0x68B411), strict=True):
        for i in range(1, count + 1):
            rows.append(dict(entry='0x68b42a', table=hex(operand(0x68B421)), count_table=hex(operand(0x68B411)),
                             name=pattern % (wide_string(raw, offset, ptr), i)))
    return rows


def collect(pvf):
    """按 CHR、SKL 和对象登记表展开动作、附层、预加载表、ATK 及粒子实际引用。"""
    roots, sounds, direct_images = [], [], set()
    sites = native()
    for row in sites:
        name = row['name']
        path = name.lower()
        if path.endswith('.img'):
            direct_images.add('sprite/' + path)
        elif path.endswith(('.ani', '.ptl')):
            if path not in pvf.by_path:
                folder = 'passiveobject/character/mage/' if row['entry'] == '0x5fbb74' else 'character/mage/'
                path = folder + path
            roots.append(dict(file=path))
        else:
            sounds.append(dict(tag=name))
    text = pvf.read(CHARACTER).decode('cp949')
    for tag, indices in (('etc motion', MOTIONS), ('etc attack info', ATTACKS)):
        paths = re.findall(r'`([^`]*)`', section(text, tag))
        roots.extend(dict(file=relative(CHARACTER, paths[n]), index=n, tag=tag) for n in indices)
    for block in re.findall(r'\[weapon wav\](.*?)\[/weapon wav\]', text, re.S):
        sounds.extend(dict(tag=s) for s in re.findall(r'`([^`]+)`', block))
    objects = registry(pvf, 'passiveobject')
    roots.extend(dict(file=objects[i], index=i) for i in OBJECTS)
    skills = {r['id']: r['path'] for r in item_registry(pvf, 'skill/mageskill.lst')}
    for skill in SKILLS:
        path = skills[skill]
        roots.append(dict(file=path, index=skill))
        block = section(pvf.read(path).decode('cp949'), 'skill preloading image')
        direct_images.update('sprite/' + npk.normalize(s) for s in re.findall(r'`([^`]+\.img)`', block, re.I))
    report = collect_apcs(pvf, {}, roots, sounds)
    report['scripts'][CHARACTER] = npk.digest(pvf.read(CHARACTER))
    report['images'] = sorted(set(report['images']) | direct_images)
    report['native'] = sites
    return report


def main():
    """校验依赖后用维护脚本合并选中 IMG，并沿音频组重建新增样本。"""
    client = load_sources()['client']
    pvf = Archive.open(ROOT_DIR / 'Script.pvf')
    report = collect(pvf)
    if report['missing'] or report['rejected_animations']:
        raise ValueError((report['missing'], report['rejected_animations']))
    images = set(report['images']) - mounted_images(ROOT_DIR, GROUP)
    tags = set(report['sound_tags'])
    for path in ROOT_DIR.glob('*-audio.json'):
        if path.name != GROUP + '-audio.json':
            tags.difference_update(json.loads(path.read_bytes()).get('tags', []))
    collect_maps(client, ROOT_DIR, images, report['scripts'], group=GROUP,
                 package_name='battle_mage_{sha256}', manifest_name=GROUP + '-resources.json',
                 refresh_manifest=True)
    audio = build_audio(client, ROOT_DIR, False, refresh_manifest=True, content_addressed=True,
                        breakables=tags, breakable_group=GROUP)
    data = dict(exe_sha256=npk.EXE_SHA256, pvf_sha256=report['pvf_sha256'], version=pvf.version,
                scope='固定版本静态指令、表和脚本依赖，不证明命中、层序、可达性或原版播放时序。',
                native=report['native'], direct_calls_4ba080=flip_references(), script_references=report['edges'],
                images=report['images'], sound_tags=report['sound_tags'])
    EVIDENCE.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf8')
    print('脚本', len(report['scripts']), '图集', len(report['images']), '新增图集', len(images),
          '声音根标签', len(report['sound_tags']), '新增标签含子项', len(audio['tags']))


if __name__ == '__main__':
    main()
