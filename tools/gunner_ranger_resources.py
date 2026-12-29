"""对照 Citris-60 的漫游枪手转职表、共用射击和增益脚本，按实际引用重包。"""
import argparse
import fcntl
from gunner_common_evidence import ROOT, Archive, decode, json, load_pe, original_pvf, re, registry, sha
from gunner_skill_resources import animation_sound_tags, audio, build, filename_key, load_sources, parse, read_index

PREFIX = 'gunner_ranger_shot'
GROUP = 'gunner-ranger-shot'
EVIDENCE = ROOT / 'docs/pvf-script/evidence/gunner-ranger.json'
RANGES = [(0x6FD550, 0x6FD6C0), (0x6FDBD0, 0x6FDC31), (0x6FF1D0, 0x6FF233),
          (0x702420, 0x702E88), (0x702E90, 0x703111), (0x70BA31, 0x70BAAF),
          (0x70CE6D, 0x70CE95), (0x71611D, 0x716420), (0x7165D5, 0x716718),
          (0x716CB9, 0x717254), (0x719FD0, 0x71A036), (0x71AF05, 0x71B067),
          (0x71C147, 0x71C32E), (0x71DFA0, 0x71E0C8), (0x721D4B, 0x7221F6),
          (0x7288E6, 0x728AD2), (0x677546, 0x67768C), (0x677794, 0x677AC7),
          (0x67902B, 0x679192), (0x67983B, 0x679A2D), (0x679B30, 0x679F13),
          (0x4AA6D0, 0x4AA7AC), (0x4F97C0, 0x4F9875), (0x67A060, 0x67A086),
          (0x7079C0, 0x707D30), (0x679B30, 0x679C2C), (0x944608, 0x944840),
          (0x550A40, 0x550A75), (0x51F300, 0x51F31A), (0x704D00, 0x704D90),
          (0x4D3CE0, 0x4D3D1C), (0x4E5C50, 0x4E5D00), (0x4BDB60, 0x4BDD90)]


def vector(text, tag):
    """保留脚本中原始的整列，避免遗漏第五个职业或觉醒列。"""
    data = re.search(r'\[' + tag + r'\]([^\[]*)', text)
    return list(map(int, data[1].split())) if data else []


def audit(source, pvf):
    """只用指定客户端的原表、原文和原映像，逐文件核对实际运行包。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert sha(raw) == '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
    names = dict(row.split('>', 1) for row in (load_sources()['client'] / 'Strings/skill.txt')
                 .read_text('gbk').splitlines() if '>' in row)
    table = 'skill/gunnerskill.lst'
    assert source.read(table) == pvf.read(table)
    skills = []
    for item in registry(source, table):
        path = item['path']
        body = source.read(path)
        text = decode(body)[1]
        first = vector(text, 'growtype maximum level')
        second = vector(text, 'second growtype maximum level')
        if not (first[1] or any(second[2:4])):
            continue
        assert body == pvf.read(path), path
        name = names[re.search(r'\[name\]\s*<12::([^>]+)>', text)[1]]
        skills.append(dict(id=item['id'], name=name, path=path, maximum=first, second=second,
                           fitness=vector(text, 'skill fitness growtype'),
                           second_fitness=vector(text, 'skill fitness second growtype'), steal=vector(text, 'steel learning skill'),
                           sha256=sha(body)))
    return dict(exe=sha(raw), source=sha(source.data), client=sha(pvf.data), lst=sha(source.read(table)),
                ranges={f'{a:X}..{b:X}': sha(raw[offset(a):offset(b)]) for a, b in RANGES}, skills=skills)


def collect(source, pvf, output):
    """沿 ANI 的 IMG 表和声音事件取并集，跳过已安装的同名资源。"""
    paths = sorted(p for p in source.by_path if re.fullmatch(
        r'character/gunner/effect/animation/(fastshoot/(?:at)?(?:normal(?:start|up|down)|finish(?:up|down))'
        r'|turningshoot(?:body)?|reducerevolverdelay(?:up|down|jump))\.ani', p))
    assert len(paths) == 15, paths
    images, scripts = set(), []
    for path in paths:
        data = source.read(path)
        assert data == pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(data), bytes=len(data)))
        for entry in parse(data)['image_paths']:
            name = entry['text'].lower().replace('\\', '/')
            if name:
                assert '%' not in name
                images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.stem.startswith(PREFIX + '_'):
            with pack.open('rb') as stream:
                images.difference_update(e['path'].lower() for e in read_index(stream, pack.stat().st_size, key))
    sounds = animation_sound_tags(pvf, paths)
    sounds.update('''GN_DB_REVOLVER R_FG_DB_REVOLVER DEATH_BUFF R_PANING QUICK_TURN
                     GN_WESTERN_FIRE R_FG_HSHOT GN_FASTESTGUN FG_SLIDING_02'''.split())
    return images, scripts, sounds


def prepare(client, output, write=True, record=False):
    """批量制包和单独核验共用输入目录。只有显式生成证据时才更新文档。"""
    source, pvf = Archive.open(client / 'Script.pvf'), Archive.open(output / 'Script.pvf')
    evidence = audit(source, pvf)
    images, scripts, sounds = collect(source, pvf, output)
    print(len(evidence['skills']), len(scripts), sorted(images), sorted(sounds))
    if record:
        EVIDENCE.write_text(json.dumps(evidence, indent=2, ensure_ascii=False) + '\n')
    if write:
        build(client, output, images, GROUP+'-resources.json', scripts, PREFIX,
              refresh_manifest=True, extend_packages=True)
        with (ROOT / 'artifacts/gunner-parallel.lock').open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group=GROUP)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    write = parser.parse_args().build
    prepare(load_sources()['client'], ROOT / 'dnf-client', write=write, record=write)
