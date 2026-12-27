"""从 Citris-60 核对 CNMage 通用技能的实际加载项，按原包目录选择补包。"""
import json
import re
from audio_resources import build as build_audio
from character_resources import build
from noirpera_apc_audit import Archive, ROOT, collect_apcs, registry
from noirpera_apc_resources import mounted_images
from version_manifest import load_sources


def collect(pvf):
    """按 EXE 调用、OBJ、PTL 和 ANI 逐层追踪。变体对应 73788B 的五个实际标记。"""
    base = 'character/mage/effect/animation/'
    roots = []
    for name in ('handstrike', 'whiptomonsterswing', 'whiptomonsterhit', 'mpregenrateupstart',
                 'mpregenrateuploop', 'disenchantcast1', 'disenchantcast2', 'elementalchain/start'):
        roots.append(dict(file=base + name + '.ani'))
    for i in range(4):
        roots.append(dict(file=base + f'disenchantarea{i+1}.ani'))
        for j in (0, 1):
            roots.append(dict(file=base + f'elementalchain/lastelement{i}{j}.ani'))
    for i, j in [(0,0), (1,0), (2,0), (3,0), (2,1)]:
        for phase in ('appear','stay','activate'):
            roots.append(dict(file=base + f'elementalchain/mark{phase}{j+1}.ani',variation=[i,j]))
    for layer in (1,2):
        roots.append(dict(file=f'character/mage/effect/particle/magicaltempoup{layer}.ptl'))
        for phase in ('loop','hit'):
            roots.append(dict(file=base + f'aurashield/{phase}{layer}.ani'))
        for phase in ('magiconcharge','magicfullcharge'):
            for group in (1,2,4):
                roots.append(dict(file=base + f'{phase}{group}{layer}.ani'))
    for name in ('handstrike','whip'):
        roots.append(dict(file=f'character/mage/animation/{name}.ani'))
    for name in ('throwstone','throwstoneup1','throwstoneup2','throwstonedown1','throwstonedown2','aimingbomb'):
        roots.append(dict(file=f'monster/goblin/particle/{name}.ptl'))
    for i in range(1,5):
        roots.append(dict(file=f'passiveobject/character/mage/particle/icefireexplosionparticle{i}.ptl'))
    for path in ('common/commoneffect/particle/attackpowerup.ptl','character/mage/particle/launchfrosthead.ptl'):
        roots.append(dict(file=path))
    objects=registry(pvf,'passiveobject')
    for i in (23009,23011,23026,23029,30370,30371,30372,48024):
        roots.append(dict(file=objects[i]))
    tags = """WZ_SHOWTIME BUFF_SHOWTIME_LOOP WZ_ELEMENTAL_BURN WZ_SHIELD AURA_SHIELD_LOOP
        WZ_INVOKE GBLN_INVOKE WZ_ANCIENT_LIBRARY WZ_DISENCHANT DISENCHANT PALM_FLASH
        R_WZ_PALMFLASH SUPLEX_CRASH LESSON_START R_WZ_LESSON_START FLICK_HIT
        R_WZ_FROSTHEAD_READY R_WZ_FROSTHEAD R_WZ_LAUNCH_PLUTO_READY R_WZ_LAUNCH_PLUTO
        LAUNCH_PLUTO FROSTHEAD FROZEN CLAY_HIT ENERGY_CHARGE ENERGY_CHARGE_END
        THROW_STONE THROW_BOMB BOMB_EXPLOSION STAFF_HIT""".split()
    return collect_apcs(pvf, {}, roots, [dict(tag=tag) for tag in tags])


def main():
    """原始包只读。公共包已有的 IMG 与音效不重复打包。"""
    root=ROOT/'dnf-client'
    client=load_sources()['client']
    pvf=Archive.open(root/'Script.pvf')
    report=collect(pvf)
    images=set(report['images']) | {'sprite/monster/goblin/body9.img'}
    for skill in ('launchfrosthead','launchblackcat'):
        text=pvf.read('skill/mage/'+skill+'.skl').decode('cp949')
        block=re.search(r'\[skill preloading image\](.*?)\[/skill preloading image\]',text,re.S)
        if block:
            images.update('sprite/'+s.lower().replace('\\','/') for s in re.findall(r'`([^`]+\.img)`',block[1],re.I))
    images-=mounted_images(root,'mage')
    tags=set(report['sound_tags'])
    for path in root.glob('*-audio.json'):
        if path.name!='mage-audio.json':
            tags.difference_update(json.loads(path.read_bytes()).get('tags',{}))
    print('images',sorted(images),'audio',sorted(tags),'missing',report['missing'],'rejected',report['rejected_animations'])
    if report['missing']:
        raise ValueError('技能脚本链有缺项')
    build(client,root,images,'mage-resources.json',report['scripts'],'mage',refresh_manifest=True)
    build_audio(client,root,False,refresh_manifest=True,content_addressed=True,breakables=tags,breakable_group='mage')


if __name__ == '__main__':
    main()
