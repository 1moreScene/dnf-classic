"""从本机 Citris-60 校验女漫游可学范围、双枪极舞刃的证据区间及其增量资源。"""
import argparse
from gunner_common_evidence import (ROOT, Archive, decode, json, load_pe, original_pvf,
                                    re, registered_constructors, registry, sha)
from gunner_skill_resources import (animation_sound_tags, audio, build, filename_key,
                                    hit_wav_tags, load_sources, parse, read_index)

EVIDENCE = ROOT / 'docs/pvf-script/evidence/at_ranger.json'


def levels(text, tag):
    """按原顺序读取转职列及每个转职的两列觉醒上限。"""
    match = re.search(r'\[' + tag + r'\]([^\[]*)', text)
    return [int(x) for x in match[1].split()] if match else []


def audit(source, local):
    """以真实 LST 和 SKL 为准，将未转职、转职、偷学和二阶段登记分开。"""
    names = dict(row.split('>', 1) for row in (load_sources()['client'] / 'Strings/skill.txt')
                 .read_text('gbk').splitlines() if '>' in row)
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert sha(raw) == '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
    ranges = [(0x6fe180, 0x6fe27c), (0x702420, 0x702e88), (0x70ad2a, 0x70af40),
              (0x70cd16, 0x70cd72), (0x713c80, 0x715dc0), (0x71abf6, 0x71ac95),
              (0x71fe90, 0x720eb0), (0x7214dc, 0x7215ca), (0x721916, 0x721aa1),
              (0x7271d8, 0x72828b), (0x684d40, 0x685f38), (0xdd4d70, 0xdd4da8),
              (0x602bd0, 0x602c60), (0x66da50, 0x66dadb), (0x87e0c0, 0x87e3d0),
              (0x87f570, 0x87f925), (0xd834ac, 0xd83824), (0x708d8f, 0x708e88),
              (0x6fe576, 0x6fe692), (0xd22d94, 0xd22dc4), (0x4a23d0, 0x4a23e0),
              (0x703500, 0x70373b), (0x700cd0, 0x700e71), (0x70946f, 0x7094e6),
              (0x4a69c0, 0x4a6a53), (0xdf292c, 0xdf2934), (0xd23814, 0xd2381c),
              (0xdd4cc8, 0xdd4d1c), (0xdd5270, 0xdd5384),
              (0x93d277, 0x93d288), (0x98b55d, 0x98b795), (0x614897, 0x61493c),
              (0x5eba30, 0x5eba8c), (0x70a120, 0x70a2a2), (0x70ac49, 0x70b099),
              (0x70b940, 0x70b99b), (0xd24a40, 0xd24a48), (0x4a5ec0, 0x4a5f56),
              (0x408850, 0x408875), (0x4a73b9, 0x4a73d9), (0xad7aa0, 0xad7b1f),
              (0x652870, 0x652893), (0x720cd2, 0x720ebb), (0x5c37c0, 0x5c37f4),
              (0x4f8e50, 0x4f8ebb), (0x708d8f, 0x708e9f)]
    result = dict(exe=sha(raw), source=sha(source.data), local=sha(local.data),
                  ranges={f'{a:X}..{b:X}': sha(raw[offset(a):offset(b)]) for a, b in ranges},
                  factory={k: sorted(set(ids).intersection(range(22273, 22278)))
                           for k, ids in registered_constructors(source).items()
                           if any(22273 <= n <= 22277 for n in ids)}, skills=[])
    table = 'skill/atgunnerskill.lst'
    assert local.read(table) == source.read(table)
    for item in registry(source, table):
        path = item['path']
        data = source.read(path)
        text = decode(data)[1]
        limits = levels(text, 'growtype maximum level')
        second = levels(text, 'second growtype maximum level')
        if not (len(limits) == 5 and (limits[1] or second and second[2])):
            continue
        assert data == local.read(path), path
        result['skills'].append(dict(id=item['id'], name=names[re.search(r'\[name\]\s*<12::([^>]+)>',text)[1]],
                                     path=path, sha256=sha(data), grow=limits, second=second,
                                     fitness=levels(text, 'skill fitness growtype'),
                                     awakening=levels(text, 'skill fitness second growtype')))
    return result


def collect(source, local, output):
    """仅收录原角色、对象和特效目录中的双枪刃声明，装备格式串由角色装配处理。"""
    scripts = {'character/gunner/atgunner.chr', 'data/skill/gunner.sd', 'skill/atgunner/twingunblade.skl'}
    scripts.update(p for p in source.by_path if 'twingunblade' in p
                   and p.startswith(('character/gunner/', 'passiveobject/character/gunner/'))
                   and p.endswith(('.ani', '.atk', '.ptl', '.obj')))
    images = set()
    records = []
    for path in sorted(scripts):
        raw = source.read(path)
        assert local.read(path) == raw, path
        records.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                image = entry['text'].lower().replace('\\', '/')
                if image and '%' not in image:
                    images.add(image if image.startswith('sprite/') else 'sprite/' + image)
    sounds = animation_sound_tags(source, (p for p in scripts if p.endswith('.ani')))
    sounds.update(hit_wav_tags(source, (p for p in scripts if p.endswith('.atk'))))
    sounds.update('FG_TWINGUN_SHOT FG_TWINGUN_SHOT_JUMP TWINGUN_FIN TWINGUN_SPIN'.split())
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith('at_ranger_twin_'):
            with pack.open('rb') as f:
                images.difference_update(e['path'].lower() for e in read_index(f, pack.stat().st_size, key))
    return images, records, sounds


def prepare(client, output):
    """只在指定目的目录去重和增量发布，批量生成与单独调用共用此入口。"""
    source = Archive.open(client / 'Script.pvf')
    local = Archive.open(output / 'Script.pvf')
    images, records, sounds = collect(source, local, output)
    build(client, output, images, 'at_ranger-resources.json', records, 'at_ranger_twin',
          refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='at_ranger')


def main():
    """将版本证据和资源清单分开保存，默认只核对所需 IMG。"""
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument('--build', action='store_true')
    args.add_argument('--evidence', action='store_true')
    from pathlib import Path
    args.add_argument('--output', type=Path, default=ROOT / 'dnf-client')
    options = args.parse_args()
    output, client = options.output, load_sources()['client']
    source, local = original_pvf(), Archive.open(output / 'Script.pvf')
    if options.evidence:
        result = audit(source, local)
        EVIDENCE.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n')
    if options.build:
        prepare(client, output)
    else:
        images, records, sounds = collect(source, local, output)
        print(len(records), sorted(images), sorted(sounds))


if __name__ == '__main__':
    main()
