"""只选取原剑士职业动作实际引用、项目尚未收录的 IMG。"""
import sys
from character_resources import build, ROOT, sha, load_sources, filename_key, read_index
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from reference_ani import parse


def scripts():
    """79D2BA、7952CC、7954D4、79A03E、79CC2F 中的格式串和定长数组。"""
    for stem in ('short', 'blade', 'blunt', 'heavy', 'light'):
        yield 'weaponcombo/' + stem
    for i in range(1, 4):
        for j in range(1, 7):
            yield f'weaponcombo/light{i}-{j}'
    for stem, n in [('slash', 5), ('move', 2)]:
        for i in range(1, n + 1):
            yield f'tripleslash/{stem}{i}'
    for color in ('none', 'blue_ldodge', 'white_ldodge', 'red_ldodge'):
        for layer in ('under', 'upper'):
            yield f'momentaryslash/momentaryslash_{color}_{layer}'
    for stem in ('dash', 'up-slash', 'charge', 'down-slash', 'dustdash', 'dustdashlast'):
        yield 'chargecrash/' + stem
    for i in (1, 2):
        for layer in ('under', 'upper'):
            yield f'jumpattackmulti/jumpchainattackslash{i}_katana_{layer}'
            yield f'jumpattackmulti/jumpchainattackslash{i}_{layer}_effect'
    yield 'jumpattackmulti/jumpchainattacknormal_upper_effect'


def impact_scripts():
    """79AC9E、78B608 与两个无 PTL 对象使用的主动画和附加动画。"""
    for i in (1, 2):
        yield f'character/swordman/effect/animation/dashattackmultihit{i}.ani'
    for name in ('dashattackmultihitsub', 'chargecrash/damage-back', 'chargecrash/damage-front'):
        yield 'passiveobject/character/swordman/animation/' + name + '.ani'


def blunt_scripts():
    """602FF5、6031C4、6032AD 的落地动画。"""
    for name in ('hit', 'sub1', 'sub2'):
        yield 'passiveobject/character/swordman/animation/bluntmasterysub/' + name + '.ani'


def guard_scripts():
    """7941D1、787B0A 和 GuardWave 的 ANI。"""
    for name in ('spark', 'dust'):
        yield 'character/swordman/effect/animation/guard/' + name + '.ani'
    for name in ('guardwave', 'guardwavedust'):
        yield 'passiveobject/character/swordman/animation/' + name + '.ani'


def rush_scripts():
    """78AA9B、639D40、79894F、79899F、798C6C 读取的银光落刃及猛龙断空斩动画。"""
    yield 'character/swordman/effect/animation/jumpattackhold.ani'
    for suffix in ('', 'dust', 'flash'):
        yield f'passiveobject/character/swordman/animation/ashenforksub{suffix}.ani'
    root = 'character/swordman/effect/animation/rapidmoveslash/'
    yield root + 'dust.ani'
    for n in (1, 2):
        for stem in ('move', 'slash'):
            yield f'{root}{stem}{n}.ani'
        for stem in ('lightready', 'lightmove'):
            for i in range(1, 7):
                yield f'{root}{stem}{n}-{i}.ani'


def illusion_scripts():
    """798E52、798E96 的角色前景及 20033 至 20037 的主体、附加动画与命中粒子。"""
    for suffix in ('upper', 'smash'):
        yield f'character/swordman/effect/animation/illusionslash/{suffix}.ani'
    for suffix in ('melee1', 'melee2', 'melee3', 'melee4', 'wave', 'wavebottom1',
                   'wavebottom2', 'waveparticle', 'wavehit'):
        yield f'passiveobject/character/swordman/animation/illusionslash{suffix}.ani'


def animation_groups(pvf):
    """图像和声音共用鬼剑士技能的特效及被动对象 ANI 清单。"""
    return {
        'mastery': (f'character/swordman/effect/animation/{s}.ani' for s in scripts()),
        'masteryimpact': impact_scripts(),
        'masteryblunt': blunt_scripts(),
        'masteryguard': guard_scripts(),
        'masteryrush': rush_scripts(),
        'hundredsword': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                               (p.startswith('character/swordman/effect/animation/hundredsword/')
                                or p.startswith('passiveobject/character/swordman/animation/hundredsword'))),
        'gorecross': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                            (p.startswith('character/swordman/effect/animation/gorecross/')
                             or p.startswith('passiveobject/character/swordman/animation/gorecross'))),
        'steal': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                        p.startswith(tuple(root + name for root in (
                            'character/swordman/effect/animation/',
                            'passiveobject/character/swordman/animation/')
                            for name in ('grandwave', 'releasewave', 'bremen', 'grabblastblood')))),
        'waveeye': sorted(p for p in pvf.by_path if p.endswith('.ani') and p.startswith((
            'character/swordman/effect/animation/waveeye/',
            'passiveobject/character/swordman/animation/waveeye/'))),
        'wavearea': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                           p.startswith(('character/swordman/effect/animation/', 'passiveobject/character/swordman/animation/'))
                           and ('shockwavearea' in p or 'wavespinarea' in p)),
        'saya': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                       p.startswith('passiveobject/character/swordman/animation/saya')),
        'ghost': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                        p.startswith(tuple(root + skill for root in (
                            'character/swordman/effect/animation/',
                            'passiveobject/character/swordman/animation/')
                            for skill in ('hardattack', 'wave-down.', 'wave-up.', 'tombstone',
                                          'epidemicrasa/', 'ghoststep', 'keiga/', 'kalla/', 'blache/', 'mooncurtain_')))),
        'reflectguard': sorted(p for p in pvf.by_path if p.endswith('.ani') and p.startswith((
            'character/swordman/effect/animation/reflectguard/charge.',
            'character/swordman/effect/animation/reflectguard/slash.',
            'passiveobject/character/swordman/animation/reflectguardbead/'))) +
            [f'passiveobject/common/animation/noneexplosionparticle{n}.ani' for n in range(1, 5)],
        'wavemark': sorted(p for p in pvf.by_path if p.endswith('.ani') and p.startswith((
            'character/swordman/effect/animation/wavemark/',
            'character/swordman/effect/animation/mindflash',
            'character/swordman/effect/animation/dotarea'))),
        'asurawave': sorted(p for p in pvf.by_path if p.endswith('.ani') and p.startswith((
            'character/swordman/effect/animation/icewave.',
            'character/swordman/effect/animation/firewavebig-sword-effect.',
            'passiveobject/character/swordman/animation/icewave',
            'passiveobject/character/swordman/animation/firewavebig/'))),
        'vanekhazan': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                              p.startswith(('character/swordman/effect/animation/vaneslash/',
                                            'passiveobject/character/swordman/animation/khazan',
                                            'passiveobject/character/swordman/animation/vaneslash'))),
        'bloodball': [f'character/swordman/effect/animation/frenzy/{name}.ani'
                      for name in ('ball','balllayer','createball','balltail1','balltail2','balltail3','balltail4','buff')],
        'giveblood': [f'character/swordman/effect/animation/giveblood{stage}{n}.ani'
                      for stage in ('charge','shoot') for n in (1,2)],
        'bloodskills': sorted(p for p in pvf.by_path if p.endswith('.ani') and
            (p.startswith(('character/swordman/effect/', 'passiveobject/character/swordman/')) and any(k in p for k in ('hellbenter', 'bloodyrave', 'outragebreak'))) and '(tn)' not in p),
        'bloodblast': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                             p.startswith('passiveobject/character/swordman/animation/blastblood')),
        'frenzy': [f'character/swordman/effect/animation/frenzy/sword{n}-{i}.ani'
                   for n in range(1,5) for i in range(1,5)],
        'berserker': ['character/swordman/effect/animation/' + name + '.ani'
                      for name in ('pinchhpregen1', 'pinchhpregen2', 'frenzy/cast', 'frenzy/blast')],
        'wavehop': sorted(p for p in pvf.by_path if p.endswith('.ani') and
                           (p.startswith('character/swordman/effect/animation/hopsmash/')
                            or p=='character/swordman/effect/animation/normalwaveslash.ani'
                            or p=='passiveobject/character/swordman/animation/normalwavefire.ani'
                            or p.startswith('passiveobject/character/swordman/animation/hopsmash'))),
        'illusion': illusion_scripts(),
        # 796EBA、796F0D、796F5F、796FCC 的七个实例以及 20027 的基本动作。
        'standalonewave': sorted(p for p in pvf.by_path if p.endswith('.ani') and p.startswith((
            'character/swordman/effect/animation/standalonewave/',
            'passiveobject/character/swordman/animation/standalonewave.'))),
        'moonlight': (f'character/swordman/effect/animation/moonlightslash{s}.ani'
                      for s in ('1', '2', 'full')),
    }


def collect(prefix='mastery'):
    """从本地 PVF 逐份解析动作表，并用独立目录读取器排除已安装的图像。"""
    output = ROOT / 'dnf-client'
    pvf = Archive.open(output / 'Script.pvf')
    needed, sources = set(), []
    # 4E3870..4E38D4 直接从角色公共目录取四个方向框、按键和底图，没有绑定 ANI。
    if prefix == 'personalcast':
        needed.update('sprite/character/common/personalcast/' + name + '.img'
                      for name in ('00','01','02','03','keyboard','back'))
    if prefix == 'ghost':
        # 63E820..63E895 从公共怪物目录读取未附身时的悬浮标记，无独立 ANI。
        needed.add('sprite/monster/flyingmonstermark.img')
    if prefix == 'bloodcolumn':
        # 64285A、6428CC 在主 ANI 和附 ANI 的第零帧替换图集。
        needed.update('sprite/character/swordman/effect/hellbenter/particle-' + k + '.img' for k in ('n','d'))
        paths = [f'passiveobject/common/animation/noneexplosionparticle{n}.ani' for n in range(1,5)]
    else:
        paths = () if prefix == 'personalcast' else animation_groups(pvf)[prefix]
    for path in paths:
        raw = pvf.read(path)
        sources.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        for image in parse(raw)['image_paths']:
            name = image['text'].replace(chr(92), '/').lower()
            if prefix == 'hundredsword' and '%02d' in name:
                # DEA130 是五类剑，DEA208 决定每种武器附带的动画数。
                variants = (0, 1, 2, 3, 5) if name.endswith('/sword%02d.img') else (
                    range(4) if name.endswith('/weapon05%02d.img') else range(2))
                needed.update('sprite/' + name % n for n in variants)
                continue
            if name:
                needed.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if pack.name.startswith(prefix + '_'):
            continue
        with pack.open('rb') as file:
            needed.difference_update(e['path'].lower() for e in read_index(file, pack.stat().st_size, key))
    return needed, sources


if __name__ == '__main__':
    prefix = {'--bloodcolumn':'bloodcolumn','--personalcast':'personalcast','--bloodball':'bloodball','--giveblood':'giveblood','--bloodskills':'bloodskills','--bloodblast':'bloodblast','--frenzy':'frenzy', '--berserker':'berserker', '--steal': 'steal', '--vanekhazan': 'vanekhazan', '--wavehop':'wavehop','--gorecross':'gorecross','--hundredsword': 'hundredsword', '--illusion': 'illusion', '--moonlight': 'moonlight', '--blunt': 'masteryblunt', '--impacts': 'masteryimpact',
              '--wavearea': 'wavearea', '--waveeye': 'waveeye',
              '--rush': 'masteryrush', '--guard': 'masteryguard', '--saya': 'saya',
              '--standalonewave': 'standalonewave',
              '--reflectguard':'reflectguard','--wavemark':'wavemark', '--asurawave': 'asurawave', '--ghost': 'ghost'}.get(sys.argv[1] if len(sys.argv) > 1 else '', 'mastery')
    images, paths = collect(prefix)
    print(sorted(images))
    if images and '--build' in sys.argv:
        build(load_sources()['client'], ROOT / 'dnf-client', images, prefix + '-resources.json', paths, prefix,
              refresh_manifest=prefix == 'ghost')
