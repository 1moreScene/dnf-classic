"""从离屏试铺记录生成允许重复边列的清单。未被验证的窄图保持原视野。"""
import csv
import sys
from pathlib import Path


def generate(audit, target):
    """只收录原图和含物件两轮均完成，且重复列没有新增漏底的副本。"""
    with audit.open(encoding='utf-8-sig') as fp:
        rows = [r for r in csv.DictReader(fp) if r['范围'] in ('常规', '任务增量')]
    assert rows and all(not r['地图层异常'] and not r['含物件异常'] for r in rows)
    approved = sorted(r['地图路径'] for r in rows if r['1067结论'] == '试铺通过'
                      and r['1067试铺后新增'] == '0')
    assert len(set(approved)) == len(approved)
    target.write_text(''.join(p+'\n' for p in approved), encoding='utf8',newline='\n')
    print(len(approved))


if __name__ == '__main__':
    generate(Path(sys.argv[1]), Path(sys.argv[2]))
