"""用 Citris-60 已核实的施法、受体和物理动作建立增量图包与声音表。"""
import argparse
import fcntl
import json
from dungeon_resources import collect_maps
from gunner_skill_resources import (ROOT, Archive, parse, sha,
                                    animation_sound_tags, audio, hit_wav_tags, load_sources)
from priest_physical_resources import resources

GROUP = 'priest_common'
MOUNTED = ('job', 'grappler', 'throw', 'dungeon-monster-objects', 'crusader-blessings')


def remaining(output, images):
    """只复用同时挂载的清单所指向的包，旧哈希包及其它场景的图像不参与差集。"""
    images = images.copy()
    for group in MOUNTED:
        path = output / f'{group}-resources.json'
        if path.exists():
            for pack in json.loads(path.read_bytes())['packages']:
                if (output / pack['output']).is_file():
                    images.difference_update(e['path'].lower() for e in pack['entries'])
    return images


def dependencies(pvf):
    """76704A、76754A 的动作二、三，775568 的职业分派与受体附加。"""
    paths, sounds = resources(pvf)
    paths.update(f'character/priest/animation/{name}{i}.ani'
                 for name in ('deliver', 'blast') for i in (1, 2))
    paths.update('character/priest/effect/animation/' + path + '.ani'
                 for path in ('fasthealcast', 'striking/buff3', 'changehptomp/blast3',
                              *(f'{base}{i}' for base in ('striking/cast', 'striking/buff',
                                'bless/blesscast', 'curecast', 'slowheal/slowhealcast',
                                'changehptomp/cast', 'changehptomp/blast') for i in (1, 2))))
    paths.update('common/commoneffect/animation/' + name + '.ani' for name in (
        'priestslowheal1', 'priestslowheal2', 'priestslowheal3', 'priestcure1',
        'priestcure2', 'fastheal'))
    sounds.update('''PR_STRIKING GET_01 GET_02 STRIKING_SEND STRIKING_GET PR_HEAL_SLOW
        PR_HEAL_FAST FASTHEAL_SEND FASTHEAL_GET SLOWHEAL_SEND SLOWHEAL_GET R_PR_CURE
        CURE_SEND CURE_GET R_PR_BLESS BLESS_SEND BLESS_GET PR_PAIN POPAIN_GET POPAIN'''.split())
    sounds.update(animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani'))))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    images, scripts = set(), []
    for path in sorted(paths):
        raw = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace('\\', '/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    return images, scripts, sounds


def prepare(output, write, client=None):
    """锁内重新读取已安装清单，复用原包条目及声音样本，保留独立来源摘要。"""
    client = client or load_sources()['client']
    exe = ROOT / 'raw-exe/DNF.exe'
    if sha(exe.read_bytes()) != '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a':
        raise ValueError('EXE version mismatch')
    images, scripts, sounds = dependencies(Archive.open(output / 'Script.pvf'))
    lock = ROOT / 'artifacts/priest-parallel.lock'
    lock.parent.mkdir(exist_ok=True)
    with lock.open('a') as stream:
        fcntl.flock(stream, fcntl.LOCK_EX)
        images = remaining(output, images)
        print(len(scripts), '份脚本，增量 IMG', sorted(images), '声音', sorted(sounds))
        if not write:
            return
        if images:
            collect_maps(client, output, images, scripts, refresh_manifest=True,
                         package_name=GROUP+'_{sha256}', manifest_name=GROUP+'-resources.json')
        audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group=GROUP)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    prepare(ROOT / 'dnf-client', parser.parse_args().build)
