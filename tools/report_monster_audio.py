"""把怪物与 APC 核对结果按登记编号归集成可本地打开的离线检索页。"""
from collections import defaultdict
from html import escape
import json

from audit_monster_audio import OUT, records, join


def index_rows(name, field):
    """同一声明涉及多个模板时，为每个编号保留可追溯的来源。"""
    result = defaultdict(list)
    for row in records(name):
        for i in row[field].split(','):
            if i:
                result[i].append(row)
    return result


def details(kind, number, name, path, groups):
    """使用原生折叠控件，仅为存在证据的分类设置筛选标记。"""
    labels, entries = [], []
    for key, title, values in groups:
        if not values:
            continue
        if key:
            labels.append(f'<span class="{key}">{escape(title)}</span>')
        items = ''.join(f'<li>{escape(value)}</li>' for value in values)
        entries.append(f'<h3>{escape(title)}</h3><ul>{items}</ul>')
    keys = [key for key, _, vals in groups if key and vals]
    if set(keys) & {'script', 'ctor', 'paired', 'ani_gap'}:
        keys.append('gap')
    issues = ' '.join(keys)
    badges = ''.join(labels) or '<small>本表未标出问题</small>'
    return (f'<details data-kind="{kind}" data-type="{issues}" data-id="{number}">'
            f'<summary><b>{kind} · {number}</b><strong>{escape(name)}</strong>'
            f'<div>{badges}</div></summary><section><code>{escape(path)}</code>'
            f'{"".join(entries)}</section></details>')


def monsters():
    """区分脚本、原生构造、现有播放调用、派生气泡、帧声和静态待核线索。"""
    lines = index_rows('speech/status.tsv', 'ID')
    sounds = index_rows('script-sounds.tsv', '登记ID')
    speech = index_rows('script-speech.tsv', '登记ID')
    calls = index_rows('callers.tsv', '虚表关联ID')
    ani = index_rows('soundflow/ani-status.tsv', 'id')
    constructors = index_rows('soundflow/constructor-status.tsv', 'id')
    states = index_rows('audio-branches.tsv', '根标签')
    states = {tag: join(row['分支状态'] for row in group) for tag, group in states.items()}

    def describe(tags):
        """同帧或同分支只证明声明位置，单独标出每个声音的挂载情况。"""
        return '、'.join(f"{tag}（{states[tag]}）" for tag in tags.split(',') if tag)

    for row in records('monsters.tsv'):
        i = row['ID']
        missing = [f"{r['声音']} · {r['分支状态']} · {r['脚本']} 行 {r['行或偏移']}"
                   for r in sounds[i] if '项目' in r['分支状态']]
        direct = [r['声音标签'] + ' · ' + r['代码位置'] for r in calls[i]
                  if '项目' in states[r['声音标签']]]
        bubbles = defaultdict(list)
        for r in lines[i]:
            text = f"{r['事件']} · {r['正文']} · {r['地址']} · {r['台词组']} 下标 {r['下标']}"
            bubbles[r['处理']].append(' · '.join(filter(None, (
                text, describe(r['声音标签']), r['代码'], r['验证']))))
        frames = defaultdict(list)
        for r in ani[i]:
            frames[r['处理']].append(f"{describe(r['tag'])} · {r['入口']} · {r['layer']}"
                                      f" · {r['ani']} 第 {r['frame']} 帧")
        slots = [f"{describe(r['tag'])} · {r['入口']} {r['slot']} · {r['site']}"
                 for r in constructors[i]]
        faults = [f"{r['脚本']} · {r['标签']} 第 {r['帧']} 帧 · {r['帧检查']}"
                  for r in sounds[i]+speech[i] if r['帧检查']]
        original = [t for t in (row['原档声音缺项'], row['原档构造缺项']) if t]
        tags = join(r['声音'] for r in sounds[i])
        brief = [f"脚本涉及 {row['脚本声音数']} 个声音标签，关联 {len(speech[i])} 行台词。"]
        if row['MAP']:
            brief.append('MAP ' + row['MAP'])
        if tags:
            brief.append(tags)
        dialogue, same_gaps = [], []
        for r in speech[i]:
            frame = f" 第 {r['帧']} 帧" if r['帧'] else ''
            line = (f"{r['正文'] or r['词条']} · {r['标签']}{frame} · {r['脚本']} 行 {r['行']}"
                    f" · {r['词条']} · 参数 {r['参数']}")
            if r['同帧声音候选']:
                line += ' · 同帧 ' + describe(r['同帧声音候选'])
            if any('项目' in states[t] for t in r['同帧声音候选'].split(',') if t):
                same_gaps.append(line)
            else:
                dialogue.append(line)
        yield details('怪物', i, row['名称'], row['MOB'], [
            ('play', '代码与回调候选同名，缺挂载', direct),
            ('script', '脚本缺挂载', missing),
            ('ctor', '原生构造缺挂载', [row['项目缺构造声音']] if row['项目缺构造声音'] else []),
            ('bubble', '事件发言待接入', bubbles['待接入']),
            ('unverified', '事件发言待核实', bubbles['待核实']),
            ('same', '台词同帧声音缺挂载', same_gaps),
            ('paired', '原生发言同分支声音缺挂载', [describe(row['项目缺同分支声音'])]
                if row['项目缺同分支声音'] else []),
            ('ani_gap', 'ANI 帧声缺挂载', [row['项目缺ANI声音']] if row['项目缺ANI声音'] else []),
            ('ani', 'ANI 帧声入口待核实', frames['待核实']),
            ('origin', '原档声音缺项', original),
            ('frame', '帧声明待核', faults),
            ('review', '回调候选缺挂载', [row['项目缺回调声音候选']] if row['项目缺回调声音候选'] else []),
            ('speech_ok', '已接入事件发言', bubbles['已接入']),
            ('ani_ok', '已接入 ANI 帧声', frames['已接入']),
            ('', '原生构造与房间声音', slots),
            ('', '其余台词' if same_gaps else '台词', dialogue),
            ('', '来源', brief)])


def apcs():
    """APC 的 KEY 或物品引用与能否进入相关动作分开呈现。"""
    sounds = index_rows('apc/sounds.tsv', 'template_ids')
    lines = index_rows('apc/speech.tsv', 'id')
    items = index_rows('apc/quick_items.tsv', 'id')
    for row in records('apc/templates.tsv'):
        i = row['id']
        dialogue, defects = [], []
        for r in lines[i]:
            line = (f"{r['text'] or '原表缺词'} · {r['event']} · 行 {r['line']} · {r['reference']}"
                    f" · 概率 {r['probability'] or '未填'}")
            if r['selector']:
                line += ' · KEY ' + r['selector']
            if r['issues']:
                defects.append(line + ' · ' + r['issues'])
            else:
                dialogue.append(line)
        gaps = [f"{r['tag']} · {r['field']} · {r['file']}"
                for r in sounds[i] if '项目' in r['issues']]
        candidates = [f"快捷格 {item['quick_slot']} 物品 {item['item_id']} 的 KEY {item['keys']}"
                      " 未在事件及动作 AI 中查到返回。" for item in items[i]
                      if item['keys'] and not item['candidates']]
        original = sorted({r['issues'] for r in sounds[i] if '原' in r['issues']})
        brief = [f"情境台词 {row['events']} 行，关联 {row['sound_tags']} 个声音标签。",
                 join(r['tag'] for r in sounds[i])]
        yield details('APC', i, row['name'], row['file'], [
            ('script', '脚本缺挂载', gaps), ('key', '原台词条件待核', defects),
            ('', '快捷物品使用条件待核', candidates),
            ('origin', '原档声音缺项', original),
            ('', '其余台词' if defects else '台词', dialogue), ('', '来源', brief)])


def render():
    """全部结果嵌入页面，脚本只控制本页搜索，无网络和额外素材依赖。"""
    mobs = list(monsters())
    actors = list(apcs())
    summary = json.loads((OUT/'summary.json').read_bytes())
    gap = json.loads((OUT/'mix.json').read_bytes())['monster_gaps']
    balloons = records('balloons.tsv')
    apc = json.loads((OUT/'apc/summary.json').read_bytes())
    assert len(mobs) == summary['脚本范围']['registered'] and len(actors) == apc['registered']
    body = PAGE.replace('%%ROWS%%', '\n'.join(mobs+actors))
    body = body.replace('%%COUNT%%', str(len(mobs)+len(actors)))
    body = body.replace('%%GAPS%%', str(gap['ids'])).replace('%%TAGS%%', str(gap['tags']))
    body = body.replace('%%DRAWN%%', str(sum(r['结果'] == '已绘制' for r in balloons)))
    body = body.replace('%%LINES%%', str(len(balloons)))
    for status, marker in [('已接入', 'CONNECTED'), ('待核实', 'VERIFY'), ('待接入', 'SPEECH')]:
        body = body.replace('%%'+marker+'%%', str(summary['声明']['speech_status'].get(status, 0)))
    body = body.replace('%%APC%%', str(len(apc['project_gap_templates'])))
    (OUT / 'index.html').write_text(body, encoding='utf-8')


PAGE = """<!doctype html>
<html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>怪物与 APC · 音效和气泡核对</title>
<style>
*{box-sizing:border-box}body{margin:auto;max-width:1140px;padding:5vw 22px;color:#192a3b;background:#f6f6f2;font:15px/1.6 system-ui,sans-serif}
h1{font-size:clamp(26px,4vw,42px);letter-spacing:-1px;margin:.2em 0}h3{font-size:14px;margin:14px 0 0}
a{color:#075975;text-underline-offset:4px;margin-right:15px}header{color:#42605d;font-weight:700;letter-spacing:2px}
p{max-width:920px}nav{display:flex;gap:9px;flex-wrap:wrap;background:#f6f6f2;padding:16px 0;position:sticky;top:0;z-index:1}
input,select,button{background:white;border:1px solid #c0c9c6;border-radius:6px;padding:10px;font:inherit;color:inherit}
input{flex:1;min-width:200px}button,summary,select{cursor:pointer}button{background:#194c4a;color:white}output{align-self:center;padding:4px}
details{background:white;border-top:1px solid #d7dfdc}summary{padding:12px;display:grid;grid-template-columns:114px minmax(160px,1fr) 2.6fr;align-items:center;gap:6px}
summary:hover,details[open] summary{background:#e8f0eb}summary::-webkit-details-marker{display:none}b{font-size:13px;color:#44605c}b:before{content:'＋ ';color:#23736b}details[open] b:before{content:'− '}
span{font-size:12px;display:inline-block;padding:2px 7px;border-radius:4px;margin:3px;color:#515971;background:#eef0f5}
.script,.ctor,.same,.paired,.ani_gap{color:#923512;background:#ffeadf}.bubble,.ani{background:#eee6ff;color:#5b3793}.key,.frame,.unverified,.play{background:#fff0cc;color:#78520a}
.speech_ok,.ani_ok{color:#135b4d;background:#dff4ed}
small{color:#66747f}section{overflow-wrap:anywhere;padding:10px 20px 18px}ul{margin:3px 0;padding-left:20px}
li,code{font-size:13px}code{color:#416168}strong{overflow-wrap:anywhere}
@media(max-width:700px){summary{grid-template-columns:104px auto}summary div{grid-column:1/-1}nav{position:static}input{flex-basis:100%}}
</style>
<header>CITRIS 60　/　登记表核对</header>
<h1>怪物与 APC 的音效和台词气泡</h1>
<p><strong>%%GAPS%% 个怪物 ID</strong> 关联 %%TAGS%% 个项目挂载缺项，<strong>%%APC%% 个 APC</strong> 关联项目声音缺项。原生事件发言按编号、调用地址和台词下标核对，<strong>%%CONNECTED%% 项已接入</strong>，%%VERIFY%% 项待核实，%%SPEECH%% 项待接入。</p>
<p>逐行送入宽屏气泡绘制器后，%%LINES%% 行台词中有 %%DRAWN%% 行显示。能绘制的台词仍需战斗事件触发。同帧声音可能是攻击或环境音。仅有回调候选的声音未计入缺挂载总数。展开编号可查原始路径、台词和事件。</p>
<p>ANI 帧声按主体、附层或末动作对象的处理入口核对。实战是否播放仍取决于选招和动画当前帧。原档缺项与没有选键候选的台词单独列出。</p>
<a href="monsters.tsv">怪物清单</a><a href="apc/templates.tsv">APC 清单</a><a href="monster-gaps.tsv">怪物声音缺项</a><a href="audio-branches.tsv">原包与挂载</a><a href="mix.tsv">混音结果</a><a href="balloons.tsv">气泡绘制</a><a href="script-speech.tsv">怪物台词</a><a href="speech/status.tsv">事件发言</a><a href="soundflow/ani-status.tsv">ANI 帧声</a><a href="soundflow/constructor-status.tsv">构造声音</a><a href="apc/speech.tsv">APC 台词</a>
<nav>
<input id="query" type="search" placeholder="查 ID、名称、台词、声音或脚本路径" aria-label="搜索">
<select id="kind" aria-label="类型"><option value="">全部类型</option><option>怪物</option><option>APC</option></select>
<select id="issue" aria-label="核对结果"><option value="">全部结果</option><option value="gap">项目缺挂载汇总</option><option value="play">代码与回调候选同名，缺挂载</option>
<option value="script">脚本缺挂载</option><option value="ctor">原生构造缺挂载</option>
<option value="same">台词同帧声音缺挂载</option><option value="paired">原生发言同分支声音缺挂载</option>
<option value="bubble">事件发言待接入</option><option value="unverified">事件发言待核实</option><option value="speech_ok">已接入事件发言</option>
<option value="ani">ANI 帧声入口待核实</option><option value="ani_gap">ANI 帧声缺挂载</option><option value="ani_ok">已接入 ANI 帧声</option><option value="key">APC 台词条件</option>
<option value="origin">原档声音缺项</option><option value="frame">帧声明待核</option><option value="review">回调候选缺挂载</option></select>
<button id="clear">重置</button><output aria-live="polite">%%COUNT%% 项</output></nav>
<main>%%ROWS%%</main>
<script>
const q=document.querySelector('#query'), kind=document.querySelector('#kind'), issue=document.querySelector('#issue');
const rows=Array.from(document.querySelectorAll('details'), e=>[e,e.textContent.toLowerCase()]);
// 纯数字按登记 ID 精确匹配，其余关键词在明细中检索。
function filter(){
 const key=q.value.trim().toLowerCase();
 let count=0;
 for(const [r,text] of rows){
  const hit=/^[0-9]+$/.test(key)?r.dataset.id===key:text.includes(key);
  r.hidden=!(hit&&(!kind.value||kind.value===r.dataset.kind)&&(!issue.value||r.dataset.type.split(' ').includes(issue.value)));
  if(!r.hidden)count++;
 }
 document.querySelector('output').textContent=count+' / '+rows.length+' 项';
}
for (const input of [q,kind,issue]) input.addEventListener('input',filter);
// 还原完整清单，并收起上次展开的明细。
document.querySelector('#clear').onclick=()=>{q.value=kind.value=issue.value='';for(const [r] of rows)r.open=false;filter();q.focus()};
</script></html>"""


if __name__ == '__main__':
    render()
