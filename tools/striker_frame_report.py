"""整理客户端实际输出的散打宽屏帧。只读 PNG 文件头和渲染记录。"""
from collections import defaultdict
from hashlib import sha256
from html import escape
import json
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'artifacts/striker'
CAPTIONS = {'start': '起手', 'active': '持续', 'hit': '命中', 'move': '换位', 'end': '收招',
            'punch': '末拳', 'clean': '结束', 'zoom': '推近', 'return': '回程', 'charge': '蓄力',
            'turn': '转身', 'stamp': '踏地', 'impact': '命中'}


def verify(file):
    """按物理宽高验收每份 PNG，不从素材尺寸推断截图比例。"""
    with file.open('rb') as stream:
        header = stream.read(24)
    assert header[:8] == bytes.fromhex('89504e470d0a1a0a') and struct.unpack('>II', header[16:]) == (854, 480), file


def assemble():
    """在本次回放声明的文件范围内分组，不读取早期测试遗留的散图。"""
    names = {r['id']: r['name'] for r in json.loads(
        (ROOT / 'docs/pvf-script/evidence/striker.json').read_bytes())['skills']}
    grouped = defaultdict(list)
    for group in ['body-frames', 'combo-frames', 'kick-frames', 'status-frames']:
        folder = OUT / group
        rows = json.loads((folder / 'frames.json').read_bytes())
        for row in rows:
            image = folder / row['file']
            verify(image)
            skill = row.get('skill', 71)
            key = skill, row.get('quality', -1), row['right']
            grouped[key].append((row, image.relative_to(OUT).as_posix()))
    assert {key[0] for key in grouped} == {1, 4, 19, 39, 68, 70, 71, 82, 83, 91}
    for (skill, quality, right), entries in grouped.items():
        assert (skill, quality, not right) in grouped
        assert entries[0][0]['phase'] == 'start'
        assert entries[-1][0]['phase'] == 'clean'
        assert entries[-1][0]['pixels'] == 0
        assert max(row['pixels'] for row, _ in entries) > 0
        if skill in (39, 70, 91):
            assert [r['phase'] for r, _ in entries] == ['start', 'active', 'end', 'clean']
            assert all(entries[-1][0][s] == 0 for s in ('objects', 'particles', 'effects', 'attached', 'remaining'))
        if skill in (1, 4, 19):
            assert [r['phase'] for r, _ in entries] == ['start', 'hit', 'active', 'clean']
            assert entries[1][0]['objects'] == int(skill == 19)
            assert entries[-1][0]['objects'] == entries[-1][0]['particles'] == 0
    count = sum(map(len, grouped.values()))
    html = ["""<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>散打与武神 · 宽屏回放</title>
<style>body{max-width:1320px;margin:auto;padding:2rem;background:#14191f;color:#f4f4f0;font:16px/1.6 system-ui}
a{color:#ffce7e}nav{display:flex;gap:1.2rem;flex-wrap:wrap}article{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,440px),1fr));gap:1.2rem}
figure{margin:0}img{width:100%;display:block}figcaption,p{color:#becbd5}section{border-top:1px solid #33404b;margin-top:2rem}</style>
<h1>散打与武神 · 洛兰宽屏回放</h1>""",
            f'<p>共 {count} 张 854×480 帧。差分为同帧隐藏技能效果后的不同像素数。点击图片查看原图。</p>',
            '<nav>']
    ids = sorted({key[0] for key in grouped})
    html.extend(f'<a href="#s{k}">{names[k]}</a>' for k in ids)
    html.append('<a href="#camera">镜头边缘</a><a href="#gauge">装填数量与技能余次</a></nav>')
    for k in ids:
        html.append(f'<section id="s{k}"><h2>{k}　{names[k]}</h2>')
        for _, q, right in sorted(key for key in grouped if key[0] == k):
            label = '面向右侧' if right else '面向左侧'
            if q >= 0:
                label += f' · 画质 {q}'
            html.append(f'<h3>{label}</h3><article>')
            for row, url in grouped[k, q, right]:
                url += '?v=' + sha256((OUT / url).read_bytes()).hexdigest()[:12]
                phase = escape(CAPTIONS.get(row['phase'], row['phase']))
                details = [phase, str(row.get('time', row.get('ms'))) + ' ms', f"差分 {row['pixels']}"]
                for field, desc in [('objects','OBJ'),('particles','粒子'),('zoom','倍率'),('hits','命中')]:
                    if row.get(field) is not None:
                        details.append(f'{desc} {row[field]}')
                html.append(f'<figure><a href="{url}"><img loading="lazy" src="{url}" alt="{phase}"></a>'
                            + '<figcaption>' + ' · '.join(details) + '</figcaption></figure>')
            html.append('</article>')
        html.append('</section>')
    html.append('<section id="camera"><h2>镜头边缘</h2><article>')
    camera = sorted((OUT / 'camera').glob('*.png'), key=lambda f: int(f.stem))
    assert len(camera) == len({sha256(f.read_bytes()).digest() for f in camera}) == 3
    for file in camera:
        verify(file)
        html.append(f'<figure><img loading="lazy" src="camera/{file.name}"><figcaption>中心 X {file.stem}</figcaption></figure>')
    sample = OUT / 'gauges.png'
    verify(sample)
    url = 'gauges.png?v=' + sha256(sample.read_bytes()).hexdigest()[:12]
    html.append('</article></section><section id="gauge"><h2>装填数量与技能余次</h2>'
                '<p>公共绘制接口的独立测试。上排为红色无数字槽和闪烁数字槽，下排为灰色槽。'
                '柔化肌肉在副本中的实际显示见<a href="#s91">技能 91</a>。</p>'
                f'<figure><a href="{url}"><img loading="lazy" src="{url}" alt="装填数量与技能余次"></a></figure>'
                '</section></html>')
    (OUT / 'index.html').write_text(chr(10).join(html), 'utf8')
    print(count, OUT / 'index.html')


if __name__ == '__main__':
    assemble()
