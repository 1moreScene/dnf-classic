"""生成本机离线图鉴。只展示原 IMG 的像素和逐帧核查结果，不参与客户端资源打包。"""
from base64 import b64encode
import hashlib
from html import escape
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from reference_npk import decode_pixels, parse_img

HEADER = """<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>快捷栏上方的状态图标 · Citris-60</title>
<style>
*{box-sizing:border-box}body{margin:auto;max-width:1250px;padding:4vw 3vw;background:#131719;color:#f1eee4;font:15px/1.7 system-ui,sans-serif}
header{border-top:2px solid #cea664;padding-top:18px}b,code{color:#ebc480}h1{font-size:clamp(23px,4vw,36px);margin:8px 0}
p,small{color:#b8c3c9}p{margin:6px 0}nav{display:flex;gap:8px;flex-wrap:wrap;background:#131719fa;padding:16px 0;align-items:center}
input,select{font:inherit;color:inherit;padding:7px 13px;background:#1d2427;border:1px solid #566267;border-radius:6px;max-width:100%}
input{flex:1;min-width:170px}output{padding:0 8px;font-variant-numeric:tabular-nums}
main{display:grid;grid-template-columns:repeat(auto-fill,minmax(min(100%,315px),1fr));gap:10px}
article{background:#202629;border:1px solid #343d40;display:flex;align-items:flex-start;gap:18px;padding:16px;border-radius:7px}
article[hidden]{display:none}article[data-group="未找到入口"]{background:#191f21}
code{font:600 16px ui-monospace,monospace}small{margin-left:10px}
aside{display:grid;min-width:46px;margin-top:4px}canvas{grid-area:1/1;width:46px;image-rendering:pixelated}
footer{margin-top:25px;border-top:1px solid #414d50;padding-top:14px;font-size:13px;color:#b8c3c9}
details{margin:2px 0 21px;border-block:1px solid #414d50;padding:11px 0}
summary{cursor:pointer;color:#ebc480;font-weight:600}summary small{font-weight:400}
table{border-collapse:collapse;width:100%;font-size:14px}td,th{text-align:left;padding:8px;border-bottom:1px solid #384044}
th{background:#202729;color:#ebc480;position:sticky;top:0}td:first-child,td:nth-child(2){white-space:nowrap}
td a{display:inline-flex;align-items:center;gap:4px;margin-right:9px;text-decoration:none;color:#ebc480}
td span{display:grid}td canvas{width:23px}td:last-child{min-width:14em}
tr[data-type="未实装"]{color:#a3afb1}.list{overflow:auto;max-height:54vh}
article:target{border-color:#ebc480;box-shadow:0 0 0 2px #ebc480;scroll-margin-top:24px}
</style><header><b>CITRIS-60　/　STATUS_ICON.IMG</b><h1>快捷栏上方的状态图标</h1>
<p>116 帧中有 1 张底图、72 张有登记路径的前景、43 张未找到登记入口的前景。</p>
<p>09–0C 和 64–67 的图案相同。四种属性强化的非负变化实际登记 64–67。51 只有破甲说明，5A 只在清理时比较。</p>
<p>帧号与说明入口使用十六进制。能力和异常编号使用十进制。能力数值向零截断后判断符号，同帧只占一格。</p>
</header><nav><input type="search" aria-label="查询图标" placeholder="输入力量、神圣祝福、60 或说明地址">
<select aria-label="选择来源"><option value="">所有来源</option><option>能力变化</option><option>异常状态</option>
<option>独立效果</option><option>未找到入口</option><option>底图</option></select><output aria-live="polite"></output></nav>
"""

FOOTER = """</main><footer>本机 Citris-60 · DNF.exe · 9E8620 说明分派 · A42BD0 能力 · A42AF0 异常 · A562F0 独立效果。
底图按原偏移叠放，各帧以两倍像素查看。未发现入口的帧仅供查阅，不表示角色能够触发。</footer>
<script>
// 使用 Assets::decode_sprite 的通道展开顺序，按原 IMG 坐标绘制，无外部资源依赖。
function draw(canvas, source) {
 const [color,w,h,x,y] = source.dataset.rect.split(',').map(Number), bytes=atob(source.dataset.raw);
 const ctx=canvas.getContext('2d'), img=ctx.createImageData(w,h);
 for(let i=0;i<w*h;i++){
  const v=bytes.charCodeAt(2*i)|(bytes.charCodeAt(2*i+1)<<8);
  const rgba=color===14 ? [...[10,5,0].map(shift=>{const n=v>>shift&31;return n<<3|n>>2}),v>>15?255:0]
                       : [8,4,0,12].map(shift=>(v>>shift&15)*17);
  img.data.set(rgba,4*i);
 }
 ctx.putImageData(img,x,y);
}
const all=Array.from(document.querySelectorAll('article')), base=all[0].querySelector('canvas');
for(const entry of all){
 const fg=entry.querySelector('canvas');
 if(fg!==base){const bg=document.createElement('canvas');bg.width=bg.height=23;fg.before(bg);draw(bg,base)}
 draw(fg,fg);
}
const search=document.querySelector('input'),group=document.querySelector('select');
// 查询帧号、说明入口、原词条和单独列出的物品来源。
function filter(){
 let count=0;
 for(const row of all){
  row.hidden=(!!group.value && group.value!==row.dataset.group)||!row.textContent.toLowerCase().includes(search.value.trim().toLowerCase());
  if(!row.hidden) count++;
 }
 document.querySelector('output').textContent=count+' / '+all.length;
}
search.addEventListener('input',filter);group.addEventListener('change',filter);filter();
</script>
<script>
const job=document.querySelector('#job'), effect=document.querySelector('#effect'), skill=document.querySelector('#skill');
const records=Array.from(document.querySelectorAll('tbody tr'));
// 各职业的相同技能号分别筛选，避免把头顶图像和属性帧混在一起。
function filterSkills(){
 let shown=0;
 const term=skill.value.trim().toLowerCase();
 for(const row of records){
  row.hidden=(job.value!==''&&job.value!==row.dataset.job)||(effect.value!==''&&effect.value!==row.dataset.type)
    ||!row.textContent.toLowerCase().includes(term);
  if(!row.hidden) shown++;
 }
 document.querySelector('#result').textContent=shown+' / '+records.length;
}
for(const link of document.querySelectorAll('td a')){
 const index=parseInt(link.dataset.frame,16);
 for(const canvas of link.querySelectorAll('canvas')) draw(canvas,canvas.dataset.base?base:all[index].querySelector('canvas[data-raw]'));
 link.addEventListener('click',()=>{search.value='';group.value='';filter()});
}
job.addEventListener('change',filterSkills);effect.addEventListener('change',filterSkills);
skill.addEventListener('input',filterSkills);filterSkills();
</script></html>"""


def skill_catalog():
    """用同一份核查清单列出各技能的受体及实际能力帧，点击缩略图回到原帧说明。"""
    rows = (ROOT / "docs/resources/status-skill-audit.tsv").read_text().splitlines()[1:]
    records = [line.split("\t") for line in rows]
    jobs = "".join(f"<option>{escape(name)}</option>" for name in dict.fromkeys(row[0] for row in records))
    parts = [f"""<details id="skills"><summary>按技能查图标 <small>六职业 · {len(rows)} 条 BUFF 命令</small></summary>
<p>原版能力帧按受体和生效条件列出。点击帧号查看原图。项目未实装的条目也保留原版资料，无法在本项目中施放。</p>
<nav><input id="skill" type="search" aria-label="查询技能" placeholder="技能、编号或触发条件">
<select id="job" aria-label="职业"><option value="">全部职业</option>{jobs}</select>
<select id="effect" aria-label="能力图标"><option value="">全部技能</option><option value="有能力帧">项目已接入 · 有能力帧</option><option value="无能力帧">项目已接入 · 无能力帧</option>
<option>未实装</option></select><output id="result" aria-live="polite"></output></nav>
<div class="list"><table><thead><tr><th>职业</th><th>编号</th><th>技能</th><th>项目入口</th><th>原版能力帧</th>
<th>生效条件和受体</th></tr></thead><tbody>"""]
    for job, number, name, state, frames, note, path, _ in records:
        group = "未实装" if state == "未实装" else ("无能力帧" if frames == "无" else "有能力帧")
        if frames not in ("无", "待核"):
            frames = "".join(
                f'<a href="#frame-{f}" data-frame="{f}"><span><canvas width="23" height="23" data-base="1"></canvas>'
                f'<canvas width="23" height="23"></canvas></span>{f}</a>' for f in frames.split("、")
            )
        parts.append(f'<tr data-job="{escape(job)}" data-type="{group}"><td>{escape(job)}</td><td>{number}</td>'
                     f'<td title="{escape(path)}">{escape(name)}</td><td>{escape(state)}</td>'
                     f'<td>{frames}</td><td>{escape(note)}</td></tr>')
    return "\n".join([*parts, "</tbody></table></div></details><main>"])


def write_catalog():
    """读实际挂载的 IMG，逐帧写入原格式像素和清单内容，生成无需网络的查询页。"""
    client = ROOT / "dnf-client"
    manifest = json.loads((client / "active-status-hud-resources.json").read_bytes())
    pack, item = next((p, e) for p in manifest["packages"] for e in p["entries"]
                      if e["path"] == "sprite/interface/status_icon.img")
    with (client / pack["output"]).open("rb") as stream:
        stream.seek(item["offset"])
        data = stream.read(item["bytes"])
    assert hashlib.sha256(data).hexdigest() == item["sha256"]
    image = parse_img(data)
    rows = (ROOT / "docs/resources/status-icons.tsv").read_text().splitlines()[1:]
    assert len(image["frames"]) == len(rows) == 116
    notes = {"5B": "抗魔倍率高于 1.01", "5C": "抗魔倍率低于 0.99",
             "5F": "2600027 神灵的庇佑", "60": "2600020 神圣祝福药水",
             "61": "2600021 精神刺激灵药", "51": "破甲的异常分派返回 74"}
    html = [HEADER, skill_catalog()]
    for index, line in enumerate(rows):
        number, address, desc = line.split("\t")
        assert int(number, 16) == index
        f = image["frames"][index]
        assert f["color"] in (14, 15) and f["canvas_width"] == f["canvas_height"] == 23
        rect = ",".join(str(f[key]) for key in ("color", "width", "height", "trim_x", "trim_y"))
        raw = b64encode(decode_pixels(data, image, index)[1]).decode()
        group = ("底图" if not index else "未找到入口" if "未找到" in desc else
                 "异常状态" if desc.startswith("异常") else "能力变化" if desc.startswith("能力") else "独立效果")
        desc = desc.replace("增加%d%%%%地下城通关经验", "地下城通关经验加成")
        if number in notes:
            desc += " / " + notes[number]
        text = "<br>".join(escape(s) for s in desc.split(" / "))
        html.append(f'<article data-group="{group}" id="frame-{number}"><aside><canvas width="23" height="23" '
                    f'data-rect="{rect}" data-raw="{raw}"></canvas></aside><div><code>{number}</code>'
                    f'<small>{group} · {address}</small><div>{text}</div></div></article>')
    out = ROOT / "artifacts/status-icons/index.html"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join([*html, FOOTER]))


if __name__ == "__main__":
    write_catalog()
