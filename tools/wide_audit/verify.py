"""复核清单、截图和离线筛选逻辑，整个过程不启动游戏或浏览器。"""
import csv
import json
import subprocess
import sys
from pathlib import Path


def verify(out):
    """检查数量和主键、图块去重结果、实际预览，以及网页两种比例的默认结果。"""
    html = (out/'index.html').read_text('utf8')
    script = html.split('<script>')[1].split('</script>')[0]
    cards = json.loads(script.split('const data=')[1].split(';\n')[0])
    all_rows = list(csv.DictReader((out/'all.csv').open(encoding='utf-8-sig')))
    assert len(cards) == len(all_rows) == len({r['地图路径'] for r in all_rows})
    for scope, idx, dgn, p, uid, size, err, ratios, files in cards:
        for k in files:
            file = out / ('scene' if k>10000 else 'img') / f"{uid}.{k-10000 if k>10000 else k}.png"
            with file.open('rb') as fp:
                assert fp.read(8) == b'\x89PNG\r\n\x1a\n'
        if scope in ('常规','任务增量'):
            assert size and not err
            for w in (1067,854):
                assert ratios[str(w)][3]
                if size < w:
                    assert {640,w,10000+w} <= set(files), (p, files)
                    if ratios[str(w)][2]:
                        assert -w in files
    expected = []
    for w, ratio in [(1067,'20-9'),(854,'16-9')]:
        manual = list(csv.DictReader((out/f'manual-{ratio}.csv').open(encoding='utf-8-sig')))
        groups = list(csv.DictReader((out/f'tiles-{w}.csv').open(encoding='utf-8-sig')))
        members = [p for row in groups for p in row['地图路径'].split(' | ')]
        assert sorted(members) == sorted(r['地图路径'] for r in manual)
        assert len(manual) == sum(int(r['数量']) for r in groups)
        expected.append(len(manual))
    # 在 Node 中仅用最小节点接口执行本地生成脚本，不模拟用户输入设备。
    stub = """
    const defaults={'#w':'1067','#s':'窄图人工复核','#g':'常规和任务'};
    // 提供筛选与创建节点所需的最小测试接口。
    function element(id){return {value:defaults[id]||'',append(){},replaceChildren(){}}}
    const document={querySelector:element,createElement:element};
    """
    end = """
    const total=[count.textContent];w.value='854';show(0);total.push(count.textContent);
    g.value='全部地图';s.value='所有结果';show(0);total.push(count.textContent);
    console.log(JSON.stringify(total.map(x=>parseInt(x))));
    """
    result = json.loads(subprocess.check_output(['node','-'],input=(stub+script+end).encode('utf8')))
    assert result == [*expected,len(cards)]
    print('清单、分组、预览和筛选计数通过', result)


if __name__ == '__main__':
    verify(Path(sys.argv[1]))
