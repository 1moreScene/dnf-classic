"""按本机 EMP 磁暴、弹药强化的 EXE 和 OBJ 引用构造增量资源。"""
import argparse
import fcntl
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import posixpath
import re
from character_resources import ROOT, build, filename_key, load_sources, read_index, sha
from common_skill_resources import Archive, animation_sound_tags, parse, registry
from audio_resources import build as audio, hit_wav_tags

GROUP = 'at_spitfire'


def dependencies(pvf):
    """从登记表和运行时额外加载的 ANI、PTL 逐层解析，保留父目录和原始大小写的正文。"""
    prefix = 'passiveobject/character/gunner/'
    ids = {22258, 22259, 22278, 22279, 22280, 22281, 42004, 42006}
    paths = {row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst') if row['id'] in ids}
    assert len(paths) == len(ids)
    paths.update(row['path'] for row in registry(pvf, 'skill/atgunnerskill.lst') if row['id'] in (98, 99))
    paths.update(('character/gunner/effect/animation/empstorm/effect_emp_lightning.ani',
                  'character/gunner/effect/animation/empstorm/effect_emp_lightning_hit.ani',
                  prefix + 'particle/empstormexp.ptl'))
    # 664507…664959、664DAC、665140、665228 运行时组合的外部路径。
    for stem, count in [('stone_tail', 4), ('emp_thunder', 3), ('elec_dodge', 8)]:
        paths.update(f'{prefix}animation/empstorm/{stem}{i}.ani' for i in range(1, count + 1))
    paths.update(prefix + 'animation/empstorm/' + stem + '.ani' for stem in
                 ['elec_floor_dodge', 'exp_small_spark_dodge', 'exp_big_spark_dodge'])
    # 711762、71B16A 与女枪 CHR 额外动作；共用枪体、命中附层和无线电由 gunner-spitfire 挂载。
    paths.update('character/gunner/' + rel for rel in (
        'effect/animation/crossshoot/atbody.ani', 'effect/animation/atnapalmbombshoot.ani',
        'atanimation/crossshoot.ani', 'atanimation/c4remoteready.ani', 'atanimation/c4remotethrow.ani',
        'atattackinfo/c4remote.atk', 'atanimation/setrobot.ani',
        'atanimation/command1.ani', 'atanimation/command2.ani'))
    # 67D7B4 和 67D97C 由光子爆弹的场地类装入，独立于 OBJ 的动作数组。
    paths.update((prefix + 'particle/atnapalmbombareafirelight.ptl',
                  prefix + 'animation/atnapalmbomb/areaspark.ani'))
    todo = list(paths)
    while todo:
        path = todo.pop()
        if not path.endswith(('.obj', '.ptl')):
            continue
        for name in re.findall(rb'`([^`]+\.(?:ani|atk|ptl|act))`', pvf.read(path), re.I):
            name = name.decode('ascii').lower().replace('\\', '/')
            if name not in pvf.by_path:
                name = posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
            if name not in paths:
                paths.add(name)
                todo.append(name)
    return sorted(paths)


def collect(client, output):
    """比较原包与运行包的脚本逐项散列，去除已经安装的同名图像。"""
    pvf = Archive.open(output / 'Script.pvf')
    original = Archive.open(client / 'Script.pvf')
    paths = dependencies(original)
    images = {'sprite/character/gunner/effect/empstorm/emp_part.img'}
    scripts = []
    for path in paths:
        raw = original.read(path)
        if raw != pvf.read(path):
            raise ValueError(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace('\\', '/')
                # 角色主体由实装外观替换，IMG 模板不对应独立资源。
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith(GROUP + '_'):
            with pack.open('rb') as file:
                images.difference_update(e['path'].lower() for e in read_index(file, pack.stat().st_size, key))
    sounds = animation_sound_tags(pvf, [p for p in paths if p.endswith('.ani')])
    sounds.update(hit_wav_tags(pvf, [p for p in paths if p.endswith('.atk')]))
    sounds.update('FG_CANNONBALL_GET CANNONBALL_READY BECK_CIRCLE_LOOP BL_SHELL_HIT SIZZLE_HIT NAPALM_SHOT BOMB_05 FG_LIGHTSHOT FG_C4_FIRE FG_FLASHMINE FG_SNIPING R_FG_SNIPING_SUC R_FG_SNIPING_FAIL FG_EMPSTORM EMPSTORM_READY EMPSTORM_START EMPSTORM_LOOP R_EMPSTORM_ELEC ATRIGGER_FIN WC_SPIKE_CRASH'.split())
    return images, scripts, sounds


def prepare(client, output):
    """独立重打包本职业新增 IMG 与 WAV，不改动其他技能清单或来源。"""
    images, scripts, sounds = collect(client, output)
    # 在独立目录生成，锁内只复核清单和替换本组文件。原包和其他职业发布物保持不变。
    lock = ROOT / 'artifacts/gunner-parallel.lock'
    lock.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=lock.parent) as temp:
        stage = Path(temp)
        build(client, stage, images, GROUP + '-resources.json', scripts, GROUP)
        audio(client, stage, False, shared_root=output, breakables=sounds, breakable_group=GROUP)
        with lock.open('a') as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            for suffix in ('resources', 'audio'):
                manifest = GROUP + '-' + suffix + '.json'
                key = 'output' if suffix == 'resources' else 'path'
                previous = output / manifest
                if previous.exists():
                    for old in json.loads(previous.read_bytes())['packages']:
                        if sha((output / old[key]).read_bytes()) != old['sha256']:
                            raise ValueError(f'本地包已修改 {old[key]}')
                for row in json.loads((stage / manifest).read_bytes())['packages']:
                    rel = row[key]
                    assert Path(rel).name.startswith(GROUP + '_')
                    os.replace(stage / rel, output / rel)
                os.replace(stage / manifest, previous)
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    if parser.parse_args().build:
        prepare(client, output)
    else:
        print(*sorted(collect(client, output)[0]), sep='\n')
