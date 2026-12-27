"""用离屏回归实际记录生成审阅页。显示原始 PNG，不插值或补帧。"""
from pathlib import Path
import json
from collections import defaultdict

root = Path(__file__).resolve().parents[1] / "artifacts" / "nen-master"
rows = json.loads((root / 'render' / 'frames.json').read_text(encoding='utf-8'))
charged = json.loads((root / 'render' / 'charged.json').read_text(encoding='utf-8'))
rows.extend(dict(r,skill='charged') for r in charged)
names = {'charged':'千莲怒放 · 螺旋念气场充能后引爆',12:'念气波 · 蓄念炮',15:'狮子吼',16:'螺旋念气场',30:'光之兵刃',31:'风之气息',36:'烈日光辉',40:'念气环绕',42:'念气罩',67:'千莲怒放',69:'幻影爆碎',79:'念兽 : 龙虎啸',90:'念兽 : 雷龙出海'}
groups = defaultdict(list)
for item in rows:
    assert (root / 'render' / item['file']).is_file()
    groups[item['skill'],item['right']].append(item)
assert len(groups) == len(names)*2
# 先核对生命周期与实绘差异，再生成可切换毫秒采样的静态页面。
for (skill, facing), frames in groups.items():
    assert any(r["pixels"] for r in frames), (skill, facing)
    if skill in (12, 15, 16, 67, 69, 90, "charged") or facing and skill in (40, 42):
        assert frames[-1]["objects"] == [0, 0, 0], (skill, facing)
    if skill == "charged":
        assert any(r["blast_age"] is not None and r["objects"][1] > 0 for r in frames)
        assert frames[-1]["pixels"] == 0
page = ["""<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>气功师 · 离屏帧核对</title><style>
*{box-sizing:border-box}body{background:#111619;color:#f4f2ea;font:15px/1.6 'Microsoft YaHei',sans-serif;max-width:1420px;padding:1.6rem 3vw 3rem;margin:auto}p,small,.hint{color:#acc0c6}h1{font-size:29px;margin-bottom:2px}h2{font-size:20px}a{color:#f8cf83;text-decoration:none}nav{display:flex;gap:8px 16px;flex-wrap:wrap}section{border-top:1px solid #3c464a;margin-top:24px}article{min-width:0}figure{margin:0}figcaption{display:flex;flex-wrap:wrap;gap:4px 18px;align-items:center;margin-bottom:10px}img{width:100%;display:block;border-radius:4px}button{cursor:pointer;background:#222e33;color:#d4dfe2;border:1px solid #46565c;padding:6px 8px;border-radius:4px;font:13px monospace}button.on{color:#121619;background:#f8cf83;border-color:#f8cf83}footer{display:flex;gap:5px;flex-wrap:wrap;margin-top:10px}.cols{display:grid;grid-template-columns:1fr 1fr;gap:18px}.n{color:#f8cf83;font-size:14px;margin-right:10px}@media(max-width:840px){.cols{grid-template-columns:1fr}}</style>
<h1>气功师技能离屏帧</h1>""",f'<p>洛兰 · {len(names)} 组技能 · 左右朝向 · {len(rows)} 个采样帧。点击时间查看原始采样，点击图像打开原尺寸 PNG。</p>',
'<p>每帧已对照全量绘制与局部重绘。数字依次为角色物件、角色粒子、存活召唤物。独立附层、召唤物自带粒子等不计在角色粒子内。念气环绕和念气罩朝左时提前过房，朝右时等待自然结束。千莲怒放分两组。第一组用手套 29115 的魔攻施放螺旋念气场，6200 毫秒再次按下觉醒。第二组在未充能时重复按键，等待超时消失。</p><nav>']
if (root / 'comparison.html').is_file():
    page.append('<a href="comparison.html">原片与离屏采样对照</a>')
for n in names:
    page.append(f'<a href="#s{n}">{names[n]}</a>')
page.append('</nav>')
# 双客户端抓取的是状态变化。时间原点为两端同时进入 Ready，和离屏图的原点各自独立。
duo = root / 'duo'
cases = [('skills', '念气环绕、念气罩、雷龙、幻影爆碎、念气波、螺旋念气场'),
         ('flowers', '千莲怒放 · 充能后主动引爆'), ('timeout', '千莲怒放 · 未充能超时')]
if all((duo / (key + '.jsonl')).is_file() for key, _ in cases):
    data = {key: [json.loads(line) for line in (duo / (key + '.jsonl')).read_bytes().splitlines()]
            for key, _ in cases}
    if all(log and 'registered' in log[0][1][0] for log in data.values()):
        page.append('<section><h2>双客户端回放</h2><p>以两端进入 Ready 为 0 ms。点击技能名查看状态变更记录。'
                    '清空时刻取最后一件角色物件和最后一个分身或花的网络标识均消失的采样。</p>')
        for key, label in cases:
            log = data[key]
            details = []
            for i, side in enumerate(('施放端', '接收端')):
                frames = [(at, pair[i]) for at, pair in log]
                last = max(j for j, (_, f) in enumerate(frames) if f['objects'] or f['registered'])
                assert last + 1 < len(frames), (key, side, '未清空')
                cleared = frames[last + 1][0]
                if key == 'skills':
                    first = next(at for at, f in frames if all(f['objects'].count(k) == n
                                 for k, n in ((21041, 1), (21042, 14), (21043, 1))))
                    seen = f'{first} ms 出现完整 16 节'
                else:
                    blasts = [at for at, f in frames if 21021 in f['objects']]
                    assert bool(blasts) == (key == 'flowers')
                    seen = f'{blasts[0]} ms 出现爆炸物件' if blasts else '没有爆炸物件'
                details.append(f'<article>{side}　{seen}，{cleared} ms 清空</article>')
            page.append(f'<h3><a href="duo/{key}.jsonl">{label}</a></h3><div class="cols">' +
                        ''.join(details) + '</div>')
        page.append('</section>')
for n in ['charged',67,90,79,40,42,69,12,16,15,30,31,36]:
    page.append(f'<section id="s{n}"><h2><span class="n">{67 if n=="charged" else n:02d}</span>{names[n]}</h2><div class="cols">')
    for right in [False,True]:
        series=groups[n,right]
        best=max(series,key=lambda x:x['pixels'])
        target={'charged':7300,67:3300,90:900,79:2340,40:1880,42:2260,69:1880}
        best=next((r for r in series if r['ms']==target.get(n)),best)
        side='朝右' if right else '朝左'
        path='render/'+best['file']
        page.append(f'<article><figcaption>{side}<small></small></figcaption><figure><a href="{path}"><img loading="lazy" src="{path}" alt="{names[n]}{side}"></a></figure><footer>')
        for r in series:
            label=' · '.join(map(str,r['objects']))
            cls='on' if r is best else ''
            page.append(f"""<button class="{cls}" data-link="render/{r['file']}" data-label="{r['ms']} ms　 {label}　 特效差异 {r['pixels']} 像素">{r['ms']}</button>""")
        page.append('</footer></article>')
    page.append('</div></section>')
page.append("""<script>
// 按时间选中已有的原始帧，同时更新本帧计数。
function showFrame(button){
 const tile=button.closest('article');
 tile.querySelector('button.on')?.classList.remove('on');
 button.classList.add('on');
 tile.querySelector('a').href=button.dataset.link;
 tile.querySelector('img').src=button.dataset.link;
 tile.querySelector('small').textContent=button.dataset.label;
}
for(const button of document.querySelectorAll('button')){
 button.onclick=()=>showFrame(button);
 if(button.classList.contains('on'))showFrame(button)
}
</script></html>""")
(root / 'index.html').write_text('\n'.join(page),encoding='utf-8')
print('采样帧', len(rows))
for k in groups:
    print(k, max(r['pixels'] for r in groups[k]),groups[k][-1]['objects'])
