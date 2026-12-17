"""只重封原版恢复动画、粒子引用的图像和声音。"""
import argparse
import json
from audio_resources import build, npk, ROOT, load_sources


def prepare(check):
    """对照原包正文和重建后的目录，拒绝覆盖任何不同的本地包。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    key = npk.filename_key(ROOT / 'raw-exe/DNF.exe')
    source = 'ImagePacks2/sprite_common_commoneffect.npk'
    path = 'ImagePacks2/recovery_sprite_common_commoneffect.npk'
    selected = {'sprite/common/commoneffect/'+v+'.img' for v in ('heal', 'mpup', 'healparticle', 'removeactivestatus')}
    data, plan = npk.rebuild(npk.read_bytes(client / source), key, include=selected)
    entries = [item['after'] for item in plan['retained']]
    assert {item['path'].lower() for item in entries} == selected
    package = dict(source=source, output=path, source_sha256=plan['before']['sha256'], sha256=npk.digest(data), entries=entries)
    manifest = json.dumps(dict(schema_version=1, packages=[package], files=[]), indent=2)+'\n'
    for name, content in [(path, data), ('recovery-resources.json', manifest.encode())]:
        dest = output / name
        if check or dest.exists():
            assert dest.read_bytes() == content, name
        else:
            npk.write_new(dest, content)
    audio = build(client, output, check, breakables={'HP_RECOVERED', 'MP_RECOVERED'}, breakable_group='recovery')
    assert not audio.get('missing_roots')
    # 5BBBC7 由 CNSuperArmor 启动，独立增量包不覆盖既有恢复音频。
    armor = build(client, output, check, breakables={'SUPERARMOR'}, breakable_group='superarmor')
    assert not armor.get('missing_roots')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    prepare(parser.parse_args().check)
