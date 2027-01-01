"""按本机原包选择恢复和命运硬币图像，重封对应声音与两类袖珍罐音效。"""
import argparse
import json
from audio_resources import build, npk, ROOT, load_sources


def prepare(check):
    """对照原包正文和重建后的目录，拒绝覆盖任何不同的本地包。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    key = npk.filename_key(ROOT / 'raw-exe/DNF.exe')

    def sprites(group, folder, names):
        """仅重封指定 IMG，逐字节复核输出包和加载清单。"""
        source = f'ImagePacks2/sprite_common_{folder}.npk'
        path = f'ImagePacks2/{group}_sprite_common_{folder}.npk'
        selected = {f'sprite/common/{folder}/{v}.img' for v in names}
        data, plan = npk.rebuild(npk.read_bytes(client / source), key, include=selected)
        entries = [item['after'] for item in plan['retained']]
        assert {item['path'].lower() for item in entries} == selected
        package = dict(source=source, output=path, source_sha256=plan['before']['sha256'], sha256=npk.digest(data), entries=entries)
        manifest = json.dumps(dict(schema_version=1, packages=[package], files=[]), indent=2)+'\n'
        for name, content in [(path, data), (group + '-resources.json', manifest.encode())]:
            dest = output / name
            if check or dest.exists():
                assert dest.read_bytes() == content, name
            else:
                npk.write_new(dest, content)

    sprites('recovery', 'commoneffect', ('heal', 'mpup', 'healparticle', 'removeactivestatus'))
    audio = build(client, output, check, breakables={'HP_RECOVERED', 'MP_RECOVERED'}, breakable_group='recovery')
    assert not audio.get('missing_roots')
    # 59252A、5936DD 选择正反两面，天谴的 ThunderBolt1 已由装备效果挂载。
    sprites('fortune', 'etc', ('fortunecoin',))
    coin = build(client, output, check, breakables={'COIN_BOUND', 'COIN_TURN'}, breakable_group='fortune')
    assert not coin.get('missing_roots')
    # 9F9D64 与 A057C7 分别启用两个声音组，结果按稀有度分派。
    jars = build(client, output, check, breakables={
        'GAMBLE_OPEN_LOOP', 'DANJIN_GAMBLE_JAR', 'GAMBLE_RESULT_COMMON', 'GAMBLE_RESULT_GOOD',
    }, breakable_group='lottery')
    assert not jars.get('missing_roots')
    # 5BBBC7 由 CNSuperArmor 启动，独立增量包不覆盖既有恢复音频。
    armor = build(client, output, check, breakables={'SUPERARMOR'}, breakable_group='superarmor')
    assert not armor.get('missing_roots')
    # AA04F1 团灭数字变化时播放 COUNT_DOWN，42B95D 仅在通知角色复活时播放 COIN_INSERT。
    revive = build(client, output, check, breakables={'COIN_INSERT', 'COUNT_DOWN'},
                   breakable_group='revival', refresh_manifest=not check)
    assert not revive.get('missing_roots')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    prepare(parser.parse_args().check)
