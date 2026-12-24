"""补齐全部 WDM 普通房间、任务房和 dungeon.lst 首房的场景、怪物及音频。"""
import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from audio_resources import SAMPLE_OVERRIDES, build as audio, registered_tags
from dungeon_resources import collect_maps
from monster_resources import animation_resources, monster_dependencies
from town_area_resources import Archive, ROOT, dependencies, load_sources
from version_manifest import sha256
from verify_client_resources import DUNGEON_AUDIO, DUNGEON_IMAGES, check_audio, check_dungeon_dependencies


def rebuild(root, output):
    """在空目录或现有目录中从原版重新选取条目，始终排除旧的入口补包。"""
    client = load_sources()['client']
    pvf = root / 'Script.pvf'

    def probe(example, args=(), data=None):
        """调用项目只读工具解析真实房间候选和 ACT 附层。"""
        return json.loads(subprocess.check_output([
            'cargo', 'run', '--locked', '--offline', '-q', '-p', 'dnf-game', '--example', example,
            '--', pvf, *args], input=data, cwd=ROOT))

    catalog = probe('dungeon_catalog', ['--all-quests'])
    entries = probe('dungeon_catalog', ['--entries'])
    for key in ('maps', 'gates'):
        catalog[key] = sorted(set(catalog[key]) | set(entries[key]))
    catalog['monsters']['sources'].update(entries['monsters']['sources'])
    images, scripts, sounds = dependencies(pvf, catalog=catalog)
    missing = set()
    mob_images, mob_scripts, _, _, read, visit = monster_dependencies(
        Archive.open(pvf), missing_animations=missing, all_motions=True, sounds=sounds)
    read('monster/monster.lst')
    for path in sorted(set(catalog['monsters']['sources'].values())):
        visit(path)
    actions = sorted(path for path in mob_scripts if path.endswith('.act'))
    effects = probe('monster_action_resources', data=json.dumps(actions).encode())
    for path in effects['animations']:
        animation_resources(read(path), mob_images, sounds)
    images.update(mob_images)
    scripts.update(mob_scripts)
    manifests = {name: json.loads((root / f'{name}-resources.json').read_bytes()) for name in DUNGEON_IMAGES}
    for data in manifests.values():
        images.difference_update(data['image_candidates'])
    print(len(catalog['dungeons']), '个普通入口', len(catalog['maps']), '张地图', len(images), '个增量 IMG')
    if missing:
        print('原版 PVF 缺少动画', sorted(missing))
        # 两个 ACT 的主体及两个 [etc motion] 声明在原版 PVF 中缺失。任何新增断链都要中止，不能算作已打包。
        known = {'monster/newmonsters/grim_priest/grim_priest_1_2/animation/priest2_angry.ani',
                 'monster/newmonsters/heaven/vulcherspecialforce/animation/motorcycle/die.ani',
                 'monster/new_flydragon/looseserianimation/specialattack.ani',
                 'monster/zealot/dawnani/repair.ani'}
        if missing - known:
            raise ValueError(f'新增缺失动画 {sorted(missing - known)}')
    collect_maps(client, output, images, scripts, 'entry', refresh_manifest=True,
                 package_name='dungeon_entry_{sha256}')

    # MAP 里的全部声音都要经过 AudioTagDatabase，包括同一房间里的环境音和音乐。
    sounds.update(effects['sounds'])
    # 标签可在其他场景声明、由本包提供 WAV。先去掉共享组，再独立补回未挂载的叶子样本。
    shared = [json.loads(path.read_bytes()) for path in sorted(root.glob('*audio*.json'))
              if path.name != 'dungeon-entry-audio.json']
    mounted = {entry for data in shared for pack in data['packages'] for entry in pack['entries']}
    shared_tags = {tag for name in DUNGEON_AUDIO
                   for tag in json.loads((root / f'{name}.json').read_bytes())['tags']}
    sounds.difference_update(shared_tags)
    for tag, node in registered_tags((root / 'audio.xml').read_bytes()).items():
        if tag in shared_tags and node.tag in ('EFFECT', 'AMBIENT') and 'FILE' in node.attrib:
            path = node.attrib['FILE'].lower().replace(chr(92), '/')
            if SAMPLE_OVERRIDES.get(path, path) not in mounted:
                sounds.add(tag)
    # 共享资源调整会缩小增量包。按内容摘要另建原始样本子集，避免覆盖已安装的旧包。
    report = audio(client, output, False, breakables=sounds, breakable_group='dungeon-entry', content_addressed=True,
                   refresh_manifest=True, shared_root=root)
    # 在临时重建目录也只使用本次入口清单，旧包不能满足本次缺失的引用。
    manifests['dungeon-entry'] = json.loads((output / 'dungeon-entry-resources.json').read_bytes())
    errors = []
    check_audio(root, [*shared, report], errors)
    check_dungeon_dependencies(root, manifests, [*shared, report], errors)
    if errors:
        raise ValueError('\n'.join(errors))


def collect(check=False):
    """复查时在空目录生成增量文件，再逐个与当前安装副本比对。"""
    root = ROOT / 'dnf-client'
    if not check:
        return rebuild(root, root)
    with tempfile.TemporaryDirectory() as folder:
        output = Path(folder)
        rebuild(root, output)
        changed = [p.relative_to(output).as_posix() for p in sorted(output.rglob('*')) if p.is_file()
                   and (not (root / p.relative_to(output)).is_file() or sha256(p) != sha256(root / p.relative_to(output)))]
        if changed:
            raise ValueError(f'地下城增量资源缺失或不一致 {changed}')
        print('地下城增量资源独立重建校验通过')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='独立重建并比对，不修改 dnf-client')
    collect(parser.parse_args().check)
