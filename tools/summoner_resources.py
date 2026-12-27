"""只从 Citris-60 的 SKL、MOB、EQU、OBJ、ANI 和原程序资源引用生成召唤师增量清单。"""
import hashlib
import json
import re
import struct

from audio_resources import build as build_audio
from dungeon_resources import collect_maps
from exe_disasm import load_pe
from noirpera_apc_audit import Archive, ROOT, collect_apcs, item_registry, registry, section
from noirpera_apc_resources import mounted_images
from npk_img_probe import EXE_HASH
from version_manifest import load_sources


SKILLS = (*range(21, 26), 30, *range(44, 55), *range(75, 83), 108)
SUMMON = (*range(21, 26), *range(44, 48), *range(76, 81), 82)
# 数值为引用 UTF-16 资源名的指令操作数字段 VA（末两项为指针表）。
FILES = {
    '': [
        0x44ED97, 0x44EDC8, 0x44EDF9, 0x44EF50, 0x5B4354, 0x5B4397, 0x5D8E8C,
        0x5D96EC, 0x5DBB79, 0x5DBBB5, 0x5DBBFC,
        0x6BD9FF, 0x6BDA48, 0x6BDA88, 0x6BDB55, 0x6BDB9B, 0x6BDC1C, 0x6BDC62,
        0x6BDCE7, 0x6BDD20, 0x6BDDCE, 0x6BDE07, 0x6BDF85, 0x6BDFCE, 0x6BE00E,
        0x6BE04E, 0x6BE08E, 0x6BE126, 0x82B485, 0x82B5BF, 0x82B5FA, 0x82B626,
        0x82BDD1, 0x82BE02, 0x82BE49, 0x82BE75, 0x82BEA6, 0x82BEE4, 0x82BF24,
        0x6CFA27, 0x6CFA2E, 0x6CFA35, 0x6CFA3C, 0x6CFA8D, 0x6CFA94, 0x6CFA9B,
        0x6CFAA2, 0x6CFFF3, 0x6D09BE, 0x860D22, 0xFE2458, 0xFE245C,
    ],
    'character/mage/': [
        0x73BA53, 0x75112B, 0x75116E, 0x7515C2, 0x75169A, 0x7516DA, 0x75171E,
        0x751762, 0x7517A6, 0x7517EA, 0x75182E, 0x751872,
    ],
    'equipment/': [
        0x7D355A, 0x7F5312, 0x7F5319, 0x7F5320, 0x7F5327, 0x814930, 0x814937,
        0x81493E, 0x814945, 0x81494C, 0x814953, 0x82C285, 0x82C3E5, 0x82C53A,
        0x82C6FB, 0x82C77A, 0x82C7FA, 0x82C848, 0x82C8CA, 0x82C918, 0x82C99A,
        0x83D492, 0x83D499, 0x83D4A0, 0x83D4A7, 0x83D4AE, 0x860F21,
    ],
    'monster/spirit/': [0x826646, 0x82937C],
    'monster/soldier/': [0x814A1A],
    'monster/soceress/': [0x83BDF8],
    'monster/monsterflower/': [0x7D419A],
    'monster/spikeking/': [0x7F3F5E, 0x7F4D36],
    'monster/babydragon/': [0x860896, 0x8609D8],
    'monster/casillas/': [
        0x7D23C6, 0x7D2459, 0x7D29E7, 0x7D2C44, 0x7D2C8F, 0x7D2D5A,
        0x7D2DA9, 0x7D2DF8, 0x7D2EE2, 0x7D2F32,
    ],
    'passiveobject/character/mage/': [0x69F473],
    'passiveobject/monster/casillas/': [0x6D0FC0],
    'passiveobject/monster/spirit/': [0x6D0798, 0x6D0846, 0x6D084D],
}
SOUNDS = [
    0x7535D7, 0x75122A, 0x75153C, 0x75158F, 0x75165B, 0x749777,
    *range(0x751C16, 0x751E2A, 0x26), 0x751E2E, *range(0x751EA8, 0x751FCE, 0x26), 0x751FDC,
    0x6BE404, 0x6BE437, 0x6BE44F, 0x6BE493, 0x6C9ABD, 0x6CFE47, 0x6CAF8F, 0x6BC852,
    0x7D4237, 0x7F3D4C, 0x7F3D7C,
    0x7F3E5D, 0x7F4B68, 0x83C5E7, 0x83C607, 0x83C625, 0x83C643, 0x83C913,
    0x83C9CC, 0x8606E1, 0x8606F6, 0x86070B, 0x860AB7, 0x860AED,
]


def collect(pvf):
    """以当前版本的立即数引用为根，补齐变体、对象及怪物装备声明。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('召唤师资源地址不对应当前原程序')

    def literal(va):
        """从指令操作数或指针表项读取以零结尾的原文。"""
        start = off(struct.unpack_from('<I', raw, off(va))[0])
        return raw[start:start + 512].decode('utf-16le', 'replace').split('\0')[0]

    roots = [dict(entry=f'{va:X}', file=base + literal(va).lower())
             for base, fields in FILES.items() for va in fields]
    for va, base, substitutions in (
            (0x738813, 'character/mage/', range(1, 5)),
            (0x7D27F7, 'monster/casillas/', range(1, 5)),
            (0x6D0E90, 'passiveobject/monster/casillas/', [(s, i) for s in ('slant', 'vertical') for i in range(1, 4)]),
            (0x6D0EF7, 'passiveobject/monster/casillas/', [(s, i) for s in ('slant', 'vertical') for i in range(1, 4)]),
            (0x6D0F60, 'passiveobject/monster/casillas/', ('slant', 'vertical'))):
        roots.extend(dict(entry=f'{va:X}', file=base + (literal(va) % arg).lower()) for arg in substitutions)
    tags = [dict(entry=f'{va:X}', tag=literal(va)) for va in SOUNDS]
    # 82A60E…82B178 每系的创建、持续、攻击两阶段、受击与死亡声音。
    for element in ('WATER', 'FIRE', 'DARK', 'LIGHT'):
        for suffix in ('DIE', 'DMG', '01_LOOP', 'CREATE', 'CAST', 'ATK_1_READY',
                       'ATK_2_READY', 'ATK_1', 'ATK_2'):
            tags.append(dict(entry='82A60E..82B178', tag=element + 'SOUL_' + suffix))
    mobs, objects = registry(pvf, 'monster'), registry(pvf, 'passiveobject')
    skills = {r['id']: r['path'] for r in item_registry(pvf, 'skill/mageskill.lst')}
    preload = {'sprite/' + literal(0x510B8B).lower()}
    for skill in SKILLS:
        path = skills[skill]
        text = pvf.read(path).decode('cp949')
        roots.append(dict(skill=skill, file=path))
        if skill in SUMMON:
            index = int(section(text, 'static data').split()[2])
            roots.append(dict(skill=skill, index=index, file=mobs[index]))
        preload.update('sprite/' + name.lower().replace('\\', '/') for name in
                       re.findall(r'\x60([^\x60]+\.img)\x60', section(text, 'skill preloading image'), re.I))
    # 含通用法阵、标记、献祭、花、路易丝、精灵王、上位精灵、弗利特和卡西利亚斯。
    for index in (48024, 23018, 23019, 44001, 48011, 48012, 48021, 30350, 30351,
                  *range(30360, 30369), 30498, *range(30550, 30556), *range(30560, 30568)):
        roots.append(dict(index=index, file=objects[index]))
    report = collect_apcs(pvf, {}, roots, tags)
    report['preload'] = sorted(preload)
    return report


def dependencies(root, report):
    """按房间实际挂载的图包和声音清单扣除共有资源。"""
    images = (set(report['images']) | set(report['preload'])) - mounted_images(root, 'summoner')
    tags = set(report['sound_tags'])
    for path in root.glob('*-audio.json'):
        if path.name != 'summoner-audio.json':
            tags.difference_update(json.loads(path.read_bytes()).get('tags', []))
    return images, tags


def main():
    """只读官方来源并用仓库维护工具生成独立的图像和音效 NPK。"""
    root = ROOT / 'dnf-client'
    client = load_sources()['client']
    report = collect(Archive.open(root / 'Script.pvf'))
    if report['missing'] or report['rejected_animations']:
        raise ValueError((report['missing'], report['rejected_animations']))
    images, tags = dependencies(root, report)
    collect_maps(client, root, images, report['scripts'], refresh_manifest=True,
                 package_name='summoner_{sha256}', manifest_name='summoner-resources.json')
    build_audio(client, root, False, refresh_manifest=True, content_addressed=True,
                breakables=tags, breakable_group='summoner')
    print(f"脚本 {len(report['scripts'])}，增量 IMG {len(images)}，音效根标签 {len(tags)}")


if __name__ == '__main__':
    main()
