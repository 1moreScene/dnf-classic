"""按实际桌面画布保存魔道学者回放，支持同时间点放大查看两侧绘制。"""
from html import escape
import os
from pathlib import Path
import re
import struct
import tempfile
from test_witch import ROOT, cargo, evidence


def write_gallery(directory):
    """仅收录逐像素比对成功且 PNG 首部确为 854×480 的样本。"""
    archive = evidence.Archive.open(ROOT/'dnf-client/Script.pvf')
    skills = evidence.inventory(archive)
    names = dict(s.split('>',1) for s in (ROOT/'dnf-client/Strings/skill.txt').read_bytes()
                 .decode('gbk').splitlines() if '>' in s)
    for row in evidence.registry(archive,evidence.registry(archive,'skill/skilllist.lst')[3]['path']):
        if row['id'] in (11,43):
            text = evidence.decode(archive.read(row['path']))[1]
            key = re.search(r'\[name\]\s+<12::([^>]+)>',text)[1]
            skills[str(row['id'])] = {'name': names[key]}
    rows = {}
    for path in sorted(directory.glob('*.png')):
        scene, skill, side, tick = path.stem.split('-')
        with path.open('rb') as stream:
            header = stream.read(24)
        assert header[:8] == b'\x89PNG\r\n\x1a\n' and struct.unpack('>II', header[16:24]) == (854,480)
        rows.setdefault((scene, int(skill), int(tick)), {})[side] = path.name
    assert rows and {key[0] for key in rows} == {'skill', 'duel'}
    body = [
        '<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>魔道学者回放</title>',
        '<style>body{background:#13171e;color:#e8e9ed;font:16px system-ui;max-width:1720px;margin:2em auto;padding:0 2%}'
        'img{width:100%;height:auto}section{display:grid;grid-template-columns:1fr 1fr;gap:12px}'
        'h2{color:#f3c889;margin-top:2em}p{color:#c2cbd8}a{color:inherit}</style>',
        '<h1>魔道学者回放</h1><p>本地 Rust 客户端 · 桌面 854×480 · 左列朝左，右列朝右。点击查看原始帧。</p>',
        '<p>各帧均已核对局部重绘和整帧像素。技能样本使用扫把，带实验档位的技能取成功档。决斗场的反重力装置取大成功档。</p>',
    ]
    for scene, skill, tick in sorted(rows):
        shots = rows[(scene, skill, tick)]
        name = skills[str(skill)]['name']
        mode = '决斗场' if scene == 'duel' else '技能'
        body.append(f'<h2>{mode}　{skill}　{escape(name)}　{tick} 毫秒</h2><section>')
        for side in ('Left','Right'):
            if side in shots:
                image = escape(shots[side])
                body.append(f'<a href="{image}"><img loading="lazy" width="854" height="480" src="{image}" alt="{image}"></a>')
            else:
                body.append('<span></span>')
        body.append('</section>')
    body.append('</html>')
    index = directory/'index.html'
    index.write_text('\n'.join(body), encoding='utf8')
    print(sum(map(len, rows.values())), 'frames', index)


def main():
    """为每轮回放创建独立目录，保留既有对照帧和其他职业的运行结果。"""
    root = ROOT/'artifacts/witch'
    root.mkdir(parents=True,exist_ok=True)
    directory = Path(tempfile.mkdtemp(prefix='frames-',dir=root))
    os.environ['DNF_WITCH_RENDER_DIR']=str(directory)
    print(directory,flush=True)
    cargo('dnf-client',['--lib','--config','profile.test.package.dnf-client.opt-level=0'],
          '::witch','noirpera_enhanced_actual_peer_canvas')
    write_gallery(directory)


if __name__ == '__main__':
    main()
