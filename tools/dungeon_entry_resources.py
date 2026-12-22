"""根据 dungeon.lst 全部可选首房、战场及塔首层生成缺少的入口图集。"""
import json
import subprocess

from dungeon_resources import collect_maps
from monster_resources import monster_dependencies
from town_area_resources import Archive, ROOT, dependencies, load_sources, parse


def collect():
    """只复用房间加载和选角时实际挂载的清单，初始地图及怪物都由正式读取器枚举。"""
    root = ROOT / 'dnf-client'
    pvf = root / 'Script.pvf'
    def probe(example, args=(), data=None):
        """调用项目只读工具解析真实房间候选和 ACT 附层。"""
        return json.loads(subprocess.check_output([
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
            '--config', 'profile.dev.package.dnf-pvf.opt-level=0',
            'run', '--locked', '--offline', '-q', '-p', 'dnf-game', '--example', example,
            '--', pvf, *args], input=data, cwd=ROOT))

    catalog = probe('dungeon_catalog', ['--entries'])
    images, scripts, _ = dependencies(pvf, catalog=catalog)
    mob_images, mob_scripts, _, _, read, visit = monster_dependencies(Archive.open(pvf))
    read('monster/monster.lst')
    for path in sorted(set(catalog['monsters']['sources'].values())):
        visit(path)
    actions = sorted(path for path in mob_scripts if path.endswith('.act'))
    for path in probe('monster_action_resources', data=json.dumps(actions).encode())['animations']:
        for row in parse(read(path))['image_paths']:
            name = row['text'].lower().replace('\\', '/')
            if name:
                mob_images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    images.update(mob_images)
    scripts.update(mob_scripts)
    for name in ('town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui', 'job',
                 'dungeon', 'dungeon-maps', 'dungeon-monsters', 'dungeon-monster-actions', 'dungeon-monster-objects',
                 'dungeon-monster-equipment', 'dungeon-sealed', 'dungeon-special-rooms',
                 'dungeon-death-actions', 'dungeon-vehicle', 'dungeon-summons', 'dungeon-breakable'):
        images.difference_update(json.loads((root / f'{name}-resources.json').read_bytes())['image_candidates'])
    print(len(catalog['dungeons']), len(catalog['maps']), len(images))
    collect_maps(load_sources()['client'], root, images, scripts, 'entry', refresh_manifest=True,
                 package_name='dungeon_entry_v2')


if __name__ == '__main__':
    collect()
