"""读取召唤师真实回放的宽屏 PNG，生成仅供离线复核的左右朝向对照页。"""
import argparse
import json
from pathlib import Path
import struct
from summoner_client_replay import ROOT, WEAPONS, verify

# 以测试主动记录的阶段为索引，不从画面推断角色状态。
PHASES = dict(cast='施放', start='起手', circle='召唤阵', open='开门', light='闪光',
              move='出场', walk='行进', exit='交付', close='关门', body='本体',
              whistle='跟随', area='范围', ball='印记', explosion='献祭派生',
              release='发动', end='收招', order0='追加 0', order1='追加 1',
              order2='追加 2', order3='追加 3', order4='追加 4')
PHASES['order-1'] = '追加结束'


def build(folder):
    """只有每个方向均存在实帧且宽高正确时才生成索引。"""
    skills = json.loads((ROOT/'docs/pvf-script/evidence/summoner.json').read_text('utf8'))['skills']
    rows = verify(folder, True)
    samples = {}
    count = 0
    for label in rows:
        current = [phase for phase in PHASES if (folder/f'{label}-{phase}.png').is_file()]
        for phase in current:
            with (folder/f'{label}-{phase}.png').open('rb') as f:
                data = f.read(24)
            assert data[:8] == b'\x89PNG\r\n\x1a\n' and struct.unpack('>2I', data[16:24]) == (854, 480)
            count += 1
        if label.endswith('-1'):
            assert current == samples[label[:-2]]
        else:
            samples[label[:-2]] = current
    assert count == len(list(folder.glob('*.png')))
    content = dict(count=count, cases=len(rows), phases=PHASES, samples=samples,
                   weapons=dict(zip(WEAPONS, ['矛','棍棒','魔杖','法杖','扫把'])),
                   names={i:skills[str(i)]['name'] for i in sorted({int(k.split('-')[0]) for k in samples})})
    dest = folder/'index.html'
    dest.write_text(HTML.replace('__DATA__', json.dumps(content,ensure_ascii=False).replace('<','\\u003c')),encoding='utf8')
    print(dest, len(samples), count)


HTML = """<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>召唤师 · 宽屏回放对照</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#101316;color:#e7e9eb;font:15px/1.6 system-ui,"Microsoft YaHei",sans-serif}
main{width:min(100%,1780px);margin:auto;padding:clamp(12px,2vw,32px)}header,.controls,nav,figcaption{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
header,figcaption{justify-content:space-between}h1{margin:0;font-size:24px}span,footer,a{font-size:13px;color:#afb8c2}
.controls{margin:22px 0 12px}select,button{padding:7px 12px;border-radius:6px;border:1px solid #444e5b;background:#1b232c;color:inherit;font:inherit;cursor:pointer}
button:hover,select:hover{border-color:#e9c68b}button[aria-pressed=true]{background:#f4d293;color:#252221;border-color:#f4d293}
nav{gap:6px;min-height:48px}nav button{font-size:14px;padding:5px 12px}.pair{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:14px;margin:14px 0}
figure{margin:0;min-width:0}figcaption{padding:4px 0 8px}img{width:100%;height:auto;display:block;background:#070809;outline:1px solid #38414a}
@media(max-width:940px){.pair{grid-template-columns:1fr}select{max-width:100%}}footer{padding-top:10px}
</style><main><header><h1>召唤师 · 宽屏回放对照</h1><span id="stats"></span></header>
<div class="controls"><select aria-label="技能" id="skill"></select><select aria-label="武器" id="weapon"></select></div>
<nav aria-label="动作阶段" id="stages"></nav><div class="pair">
<figure><figcaption>向左<a target="_blank" rel="noopener">原图 ↗</a></figcaption><img width="854" height="480" alt="向左"></figure>
<figure><figcaption>向右<a target="_blank" rel="noopener">原图 ↗</a></figcaption><img width="854" height="480" alt="向右"></figure>
</div><footer>本地 Rust 客户端离屏帧 · 854 × 480　按 ← → 切换阶段。扫把数据仅用于核对动作与系数，实际穿戴仍受技能限制。</footer></main>
<script>
const d=__DATA__, skill=document.querySelector('#skill'), weapon=document.querySelector('#weapon'), bar=document.querySelector('#stages')
document.querySelector('#stats').textContent=d.cases+' 组回放 · '+d.count+' 张关键帧'
for(const [id,name] of Object.entries(d.names))skill.add(new Option(id+'　'+name,id))
for(const [id,name] of Object.entries(d.weapons))weapon.add(new Option(name+'　'+id,id))
skill.value='82'
weapon.value='33622'
let phase='walk'
// 各动作只列出已经按两个方向保存和核验的阶段。
function render(){
 const key=skill.value+'-'+weapon.value, phases=d.samples[key]
 if(!phases.includes(phase))phase=phases.includes('circle')?'circle':phases.find(p=>p!='cast')
 bar.replaceChildren()
 for(const p of phases){
  const b=document.createElement('button')
  b.textContent=d.phases[p]
  b.setAttribute('aria-pressed',String(phase==p))
  b.onclick=()=>{phase=p;render()}
  bar.append(b)
 }
 document.querySelectorAll('figure').forEach((f,i)=>{
  const path=key+'-'+i+'-'+phase+'.png'
  f.querySelector('a').href=path
  f.querySelector('img').src=path
 })
}
skill.onchange=weapon.onchange=render
// 保留原生选择框的键盘行为。
document.onkeydown=e=>{
 if(e.target.tagName=='SELECT'||!['ArrowLeft','ArrowRight'].includes(e.key))return
 const phases=d.samples[skill.value+'-'+weapon.value]
 phase=phases[(phases.indexOf(phase)+(e.key=='ArrowLeft'?-1:1)+phases.length)%phases.length]
 render()
}
render()
</script></html>"""


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder',type=Path)
    build(parser.parse_args().folder.resolve())
