"""复核 Citris-60 注册称号、附加气球与聊天表情，并按实用引用重封增量包。"""
import argparse
import csv
import io
import json
import posixpath
from collections import Counter
from pathlib import Path

from audio_resources import build as build_audio
from client_images import normalize, sprite
from equipment_effect_resources import Archive, ROOT, build, load_sources, parse, registry, sha
from equipment_fields_evidence import fields
from reference_npk import decode_pixels, filename_key, parse_img, read_index
from reference_pvf import CITRIS_SHA256

TABLE = ROOT / 'docs/pvf-script/evidence/title-resources.tsv'
TITLE = 'equipment/character/common/title/'
BALLOON = 'etc/titleballooninfo.etc'
EMOTICON = 'etc/emoticontypetags.etc'
# 仅此对脚本与原包拼写有出入。原包第 98 项的字形、16 帧、正文摘要见 client-img.md。
ALIASES = {'sprite/item/title/limit_breakthrough.img': 'sprite/item/title/limit_breakthoguh.img'}
LIMIT_IMG = 'ea3c8466f057e14a67b07b06af390c616dd40601c55364295a054fad538c1e08'
# 两处同名脚本正文相同，头部图像数为零。拒绝将其他异常归入该缺项。
INVALID_ANI = '93b08b902c3f0d4ae174fd4dd52ac55cea9dcd43b7aa5c514f989f63fef9b6e8'


def titles(pvf):
    """按注册表和部位筛选，不靠文件夹或物品编号区间猜测。"""
    result = {}
    for row in registry(pvf, 'equipment/equipment.lst'):
        raw = pvf.read(row['path'])
        if b'[title name]' not in raw.lower():
            continue
        tags = {k: args for k, args, _ in fields(raw)}
        if tags['[equipment type]'][0] == '[title name]':
            result[row['id']] = row['path'], tags
    return result


def dependencies(pvf, items):
    """4B61B0 按两个编号选择气球。5381B0 的表情编号来自 EQU，保留无 ANI 的纯语音项。"""
    data = fields(pvf.read(BALLOON))[0][1]
    balloons = {}
    for a, b, stay, move, _, _ in zip(*[iter(data)] * 6, strict=True):
        for number in (int(a), int(b)):
            if number != -1:
                balloons[number] = tuple(TITLE + 'etcanimation/' + normalize(s) for s in (stay, move))
    values = next(v for key, v, _ in fields(pvf.read(EMOTICON)) if key == '[emoticon animation info]')
    declarations = list(zip(*[iter(values)] * 3, strict=True))
    indices = {int(args['[chat emoticon index]'][0]) for _, args in items.values()
               if '[chat emoticon index]' in args}
    emoticons = {i: declarations[i] for i in sorted(indices)}
    return balloons, emoticons


def graphics(pvf, scripts):
    """按 ANI 路径表取图，记录原脚本摘要，不将脚本写出到客户端。"""
    hashes, images = {}, set()
    for path in sorted(scripts):
        raw = pvf.read(path)
        hashes[path] = sha(raw)
        if path.endswith('.ani'):
            clip = parse(raw)
            images.update(sprite(row['text']) for row in clip['image_paths'])
            if any(p['tag'] == '[PLAY SOUND]' for f in clip['frames'] for p in f['parameters']):
                raise ValueError(f'新增帧声音待核对 {path}')
    return hashes, images


def groups(pvf, items, balloons, emoticons):
    """常规主动画沿用 equipment-title；额外称号、气球和聊天表情独立挂载。"""
    extras = {TITLE + 'titleanimation/' + n + '.ani'
              for n in ('gradeb', 'gradec', 'graded', 'powerupparty', 'limit_breakthrough')}
    extras.add(BALLOON)
    extras.update(p for n, pair in balloons.items() if n in items for p in pair)
    poses = {normalize(ani) for ani, _, _ in emoticons.values() if ani}
    poses.update((EMOTICON, 'common/emoticon/emoballoons.ani'))
    return {'title-extra': graphics(pvf, extras), 'emoticon': graphics(pvf, poses)}


def packages(source, dest, groups, emoticons, rebuild):
    """通过公共增量打包器生成新包，复核脚本、别名、声音分支和图像选择。"""
    for name, (scripts, images) in groups.items():
        aliases = ALIASES if name == 'title-extra' else {}
        selected = {aliases.get(path, path) for path in images}
        manifest = name + '-resources.json'
        if rebuild:
            build(source, dest, selected, manifest, scripts, prefix=name.replace('-', '_'),
                  image_aliases=aliases)
        doc = json.loads((dest / manifest).read_bytes())
        if (scripts != doc['scripts'] or doc.get('image_aliases', {}) != aliases
                or selected != set(doc['image_candidates'])):
            raise ValueError(f'客户端图片或脚本与原档不符 {manifest}')
    roots = {sound for _, _, sound in emoticons.values() if sound}
    audio = build_audio(source, dest, not rebuild, breakables=roots, breakable_group='emoticon')
    if set(audio['roots']) != roots or audio.get('missing_children') or audio.get('missing_roots'):
        raise ValueError('聊天表情音效缺项')


def image_data(packs, key, names):
    """跨包比较同名条目，图像内容不一致时拒绝按枚举顺序取图。"""
    images = {}
    for pack in packs:
        if pack.suffix.lower() != '.npk':
            continue
        with pack.open('rb') as stream:
            for entry in read_index(stream, pack.stat().st_size, key):
                path = normalize(entry['path'])
                if path not in names:
                    continue
                stream.seek(entry['offset'])
                body = stream.read(entry['bytes'])
                if images.setdefault(path, body) != body:
                    raise ValueError(f'同名 IMG 正文冲突 {path} {pack.name}')
    return images


def verify_images(source, dest, images):
    """从原始 NPK 全量查同名图。项目只接受已登记的挂载组，防止历史包掩盖缺失。"""
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    names = images | set(ALIASES.values())
    originals = image_data((source / 'ImagePacks2').rglob('*'), key, names)
    if ALIASES.keys() & originals.keys() or sha(originals[next(iter(ALIASES.values()))]) != LIMIT_IMG:
        raise ValueError('原档的突破极限图集有变，不能沿用拼写修正')
    absent = names - originals.keys() - ALIASES.keys()
    if absent != {'sprite/item/title/warrior_arad_jp_neko.img',
                  'sprite/item/title/warrior_arad_jp_daruma.img',
                  'sprite/item/title/welcome_of_seria.img'}:
        raise ValueError(f'原图包缺失清单变化 {absent}')
    owners = ('equipment-title-resources', 'title-extra-resources', 'emoticon-resources',
              'item-info-resources', 'avatar-equipment-runtime')
    packs = []
    for owner in owners:
        doc = json.loads((dest / (owner + '.json')).read_bytes())
        for pack in doc['packages']:
            if owner != 'avatar-equipment-runtime' or pack['entries'].keys() & names:
                packs.append(dest / pack['output'])
    actual = image_data(packs, key, names)
    if originals != actual:
        raise ValueError(f'项目图包与原包不符 {[p for p in names if originals.get(p) != actual.get(p)]}')
    models = {path: parse_img(raw) for path, raw in actual.items()}
    for path, model in models.items():
        for index in range(len(model['frames'])):
            decode_pixels(actual[path], model, index)
    return {path: len(model['frames']) for path, model in models.items()}


def main_animation(equ, tags):
    """按原装备目录解析相对路径，未声明的称号不依文件名推测。"""
    names = tags.get('[custom animation]', [])
    if not names:
        return ''
    name, = names
    return posixpath.normpath(posixpath.join(posixpath.dirname(equ), normalize(name)))


def collect(pvf, project, items, groups, balloons):
    """相对路径和原档逐字节核对，另查未注册的气球记录及其图像缺项。"""
    paths = {path for path, _ in items.values()} | {'equipment/equipment.lst'}
    paths.update(main_animation(path, tags) for path, tags in items.values() if '[custom animation]' in tags)
    paths.update(p for scripts, _ in groups.values() for p in scripts)
    paths.update(p for pair in balloons.values() for p in pair)
    clips = {}
    images = {sprite(tags[tag][0]) for _, tags in items.values()
              for tag in ('[icon]', '[icon mark]') if tag in tags}
    for path in sorted(paths):
        body = pvf.read(path)
        if body != project.read(path):
            raise ValueError(f'脚本与原档不同 {path}')
        if not path.endswith('.ani'):
            continue
        try:
            clip = parse(body)
        except ValueError:
            if sha(body) != INVALID_ANI:
                raise
            # 只核查异常正文中的字面图名是否存在，不据此补建 ANI 路径表。
            images.add('sprite/item/title/welcome_of_seria.img')
            continue
        clips[path] = clip
        images.update(sprite(row['text']) for row in clip['image_paths'])
    return clips, images


def report(source, dest, items, clips, counts, balloons, emoticons):
    """按原词条输出每个编号，单列 ANI、气球、表情、图标及越界的 IMG 索引。"""
    text = (source / 'Strings/equipment.txt').read_bytes()
    if text != (dest / 'Strings/equipment.txt').read_bytes():
        raise ValueError('装备词条与原档不同')
    labels = dict(line.split('>', 1) for line in text.decode('gbk').splitlines()
                  if '>' in line and not line.startswith('//'))
    table = io.StringIO()
    writer = csv.writer(table, delimiter='\t', lineterminator='\n')
    writer.writerow(('编号', '名称', 'EQU', '图标', '图标状态', 'ANI', '动画帧数', '原包 IMG', '图集帧数',
                     '主动画核对', '越界图像索引', '气球待机', '气球移动', '表情编号', '表情 ANI', '音效',
                     '项目图像校验'))
    statuses = Counter()
    for number, (equ, tags) in sorted(items.items()):
        label, = tags['[name]']
        name = labels[label[4:-1]] if label.startswith('<3::') else label
        icon, index = tags['[icon]']
        icon_status = '一致' if 0 <= int(index) < counts[sprite(icon)] else '原包越界'
        if '[icon mark]' in tags:
            mark, frame = tags['[icon mark]']
            if not 0 <= int(frame) < counts[sprite(mark)]:
                raise ValueError(f'图标标记越界 {number}')
        motion = main_animation(equ, tags)
        clip = clips.get(motion)
        invalid = []
        image = ''
        status = 'ANI 图像数为零，正文布局不符' if motion else 'EQU 未声明'
        if clip:
            image, = (sprite(p['text']) for p in clip['image_paths'])
            image = ALIASES.get(image, image)
            invalid = [str(f['image_frame']) for f in clip['frames']
                       if f['image_frame'] is not None and not 0 <= f['image_frame'] < counts[image]]
            status = '原包部分越界' if invalid else '一致'
            if image in ALIASES.values():
                status = '原包拼写差异，按清单映射'
        index_id = tags.get('[chat emoticon index]')
        emote = int(index_id[0]) if index_id else ''
        ani, _, sound = emoticons.get(emote, ('', '', ''))
        writer.writerow((number, name, equ, f'{sprite(icon)}#{index}', icon_status, motion,
                         len(clip['frames']) if clip else '', image, counts.get(image, ''), status,
                         ','.join(invalid), *balloons.get(number, ('', '')), emote, normalize(ani), sound,
                         '图标与主动画图集一致' if clip else '图标图集一致'))
        statuses[status] += 1
    print('注册称号', len(items), dict(statuses))
    return table.getvalue().encode('utf8')


def audit(source, dest, rebuild=False):
    """复查本地原始素材、项目清单及实际帧索引，可选择先重建称号增量。"""
    source, dest = source.resolve(), dest.resolve()
    if dest.is_relative_to(source) or source.is_relative_to(dest):
        raise ValueError('原版与项目目录不能重叠')
    pvf = Archive.open(source / 'Script.pvf')
    if sha(pvf.data) != CITRIS_SHA256:
        raise ValueError('原版 Script.pvf 摘要不同')
    items = titles(pvf)
    balloons, emoticons = dependencies(pvf, items)
    packages_by_group = groups(pvf, items, balloons, emoticons)
    project = Archive.open(dest / 'Script.pvf')
    clips, images = collect(pvf, project, items, packages_by_group, balloons)
    packages(source, dest, packages_by_group, emoticons, rebuild)
    counts = verify_images(source, dest, images)
    for group, (scripts, selected) in packages_by_group.items():
        for path in scripts:
            if not path.endswith('.ani'):
                continue
            clip = clips[path]
            for frame in clip['frames']:
                if frame['image_frame'] is not None:
                    image = sprite(clip['image_paths'][frame['image_path_index']]['text'])
                    if not 0 <= frame['image_frame'] < counts[ALIASES.get(image, image)]:
                        raise ValueError(f'增量包帧号越界 {path}')
        print(group, '脚本', len(scripts), '图集', len(selected))
    print('气球对应已登记称号', len(items.keys() & balloons.keys()), '无 EQU', sorted(balloons.keys() - items.keys()))
    return report(source, dest, items, clips, counts, balloons, emoticons)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, help='Citris-60 目录，默认使用本机来源配置')
    parser.add_argument('--output', type=Path, default=ROOT / 'dnf-client')
    parser.add_argument('--build', action='store_true', help='从原包重建额外图像及表情音效')
    parser.add_argument('--check', action='store_true', help='只核对证据表，不更新表格')
    args = parser.parse_args()
    result = audit(args.client or load_sources()['client'], args.output, args.build)
    if args.check:
        if result != TABLE.read_bytes():
            raise SystemExit(f'证据表与当前核对结果不同 {TABLE}')
    else:
        TABLE.write_bytes(result)
