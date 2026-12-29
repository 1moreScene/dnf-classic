"""核对 gunner_launcher_render_ 的 854×480 原始画布及实例记录，生成双向回放索引。"""
import argparse
import csv
from hashlib import sha256
from html import escape
import json
from os.path import relpath
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[1]
SKILLS = {12: 22200, 36: 22204, 39: 22017, 40: 22203, 45: 22206,
          54: 22211, 62: None, 71: 22237, 73: 22238, 75: 22241}


def frame_digest(path):
    """检查签名和原画幅，散列覆盖包括像素在内的完整 PNG。"""
    raw = path.read_bytes()
    assert raw[:8] == b'\x89PNG\r\n\x1a\n' and struct.unpack('>II', raw[16:24]) == (854, 480), path
    return sha256(raw).hexdigest()


def check_touch(directory):
    """按实际输入阶段检查技能环回放。75 向右提前松手时没有长按阶段。"""
    for skill in (39, 45, 54, 71, 73, 75):
        for direction in ('left', 'right'):
            prefix = f'{skill}-{direction}'
            if skill in (39, 71, 73):
                prefix += '-full' if direction == 'left' else '-early'
                phases = 'ready charge attack end'
            elif skill == 45:
                phases = 'ready cursor warning explosion end'
            elif skill == 54:
                phases = 'ready cursor warning crash orbit fade end'
            else:
                phases = 'ready draw charging launch split explosion end'
                if direction == 'right':
                    phases = phases.replace('charging ', '')
            expected = [f'{prefix}-{phase}.png' for phase in phases.split()]
            assert {p.name for p in directory.glob(f'{prefix}-*.png')} == set(expected), prefix
            images = {name: frame_digest(directory / name) for name in expected}
            assert len(set(images.values())) >= 3, prefix
            yield dict(skill=skill, direction=direction, images=images)


def check(directory):
    """只接受完整的两个方向。把角色焦点帧、实际物件和尾帧与逐帧 PNG 对应。"""
    rows = []
    for skill, obj in SKILLS.items():
        for right in (0, 1):
            key = f'{skill}-3-0-{right}'
            row = json.loads((directory / f'{key}.json').read_text())
            assert (row['job'], row['kind'], row['skill'], row['right']) == (2, 3, skill, right), key
            frames = row['frames']
            times = [f['t'] for f in frames]
            assert times == sorted(set(times)) and len(times) >= 3, key
            assert row['focus'] in times and row['focus'] < times[-1], key
            assert row['end'] == frames[-1]['counts'] and not any(row['end']), key
            assert row['generators_end'] == frames[-1]['generators'] == 0, key
            if obj is not None:
                assert str(obj) in row['objects'], (key, row['objects'])
            result = {}
            for t in times:
                name = f'{key}-{t}.png'
                result[name] = frame_digest(directory / name)
            assert len(set(result.values())) >= 2, key
            rows.append(dict(key=key, skill=skill, right=right, first=times[0], focus=row['focus'],
                             end=times[-1], objects=row['objects'], peak=row['peak'], images=result))
    return rows


def report(directory, touch=None):
    """每行保留原图链接与全部采样时间，实验记录放在 artifacts 的回放目录。"""
    rows = check(directory)
    table = ROOT / 'docs/pvf-script/evidence/gunner-launcher.tsv'
    with table.open(encoding='utf-8', newline='') as f:
        names = {int(row['id']): escape(row['name']) for row in csv.DictReader(f, delimiter='\t')}
    html = ['<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>枪炮师与狂暴者双向回放</title>',
            '<style>body{margin:2%;background:#15191e;color:#f5f2ed;font-family:system-ui}',
            'a{color:#a2d6fe}section{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px}',
            'img{width:100%;display:block}p{line-height:1.75}h2{margin-top:2em}</style>',
            '<h1>枪炮师与狂暴者 · 854×480</h1>']
    if touch is not None:
        html.append('<p><a href="#touch">查看技能环和方向盘回放</a></p>')
    for row in rows:
        direction = '向右' if row['right'] else '向左'
        key = row['key']
        skill = row['skill']
        html.append(f"<h2>{skill} {names[skill]} · {direction}</h2><section>")
        for field, label in [('first', '起手'), ('focus', '技能事件'), ('end', '退场')]:
            t = row[field]
            image = f'{key}-{t}.png'
            html.append(f'<a href="{image}"><img loading="lazy" src="{image}" alt="{label}">{label} · {t} ms</a>')
        html.append(f'</section><p><a href="{key}.json">物件记录</a>　')
        html.append(' · '.join(f'<a href="{name}">{Path(name).stem.split("-")[-1]}</a>' for name in row['images']))
        html.append('</p>')
    if touch is not None:
        controls = list(check_touch(touch))
        (directory / 'touch-report.json').write_text(json.dumps(controls, indent=2), encoding='utf-8')
        html.append('<h1 id="touch">触控回放 · 854×480</h1>')
        labels = dict(ready='准备', draw='拔枪', charging='长按', charge='蓄力', attack='攻击', end='退场',
                      cursor='瞄准', warning='预警', explosion='爆炸', crash='落下', orbit='跟踪',
                      fade='消散', launch='发射', split='分离')
        for row in controls:
            skill = row['skill']
            direction = '向左' if row['direction'] == 'left' else '向右'
            html.append(f"<h2>{skill} {names[skill]} · {direction}</h2><section>")
            for image in row['images']:
                src = escape(relpath(touch / image, directory).replace(chr(92), '/'))
                label = labels[Path(image).stem.split('-')[-1]]
                html.append(f'<a href="{src}"><img loading="lazy" src="{src}" alt="{label}">{label}</a>')
            html.append('</section>')
        print(len(controls), '个方向与技能组合', sum(len(r['images']) for r in controls), '张触控帧')
    (directory / 'launcher-report.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
    (directory / 'index.html').write_text('\n'.join(html) + '</html>\n', encoding='utf-8')
    print(len(rows), '个方向与技能组合', sum(len(r['images']) for r in rows), '张原始帧')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    parser.add_argument('--touch', type=Path)
    args = parser.parse_args()
    report(args.directory, args.touch)
