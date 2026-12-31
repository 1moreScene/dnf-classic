"""使用封存的阶段七源码运行既有出手、控制席、时钟、取消与离场测试。"""
from unittest.mock import patch
import argparse
import phase6_followup as followup
import phase7
import probe_paths as probes
import run


def sources(tag):
    """阶段六的程序和留档只读，源码使用阶段七开工工作树和当前源码。"""
    root=phase7.BASE.parent/'original' if tag=='before' else run.ROOT
    code=run.manifest(root,phase7.CODE)
    if tag=='before':
        assert code==phase7.baseline()['sources']
    return root,code


def main():
    """只在本阶段独立副本注册，校验输入、输出、程序摘要和原程序录下的姿势。"""
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('tag',choices=['before','after'])
    p.add_argument('out')
    args=p.parse_args()
    out=phase7.P/args.out
    out.mkdir(exist_ok=True)
    names=['dance','common','guns']
    fixed=followup.inputs(names)
    original = followup.register

    def register(selected):
        """沿用阶段六的探针正文，只将乱射挂到当前候选树真实存在的私有测试模块。"""
        entries = original(selected)
        if 'dance' in selected:
            root = phase7.BASE.parent / 'original' if args.tag == 'before' else run.ROOT
            path = probes.DANCE.select(root)
            item = entries.pop('crates/game/src/' + probes.DANCE.original)
            entries[str(path.relative_to(root))] = item
        return entries

    with patch.object(followup,'sources',sources):
        with patch.object(followup, 'register', register):
            r=followup.capture(out,args.tag,names,fixed)
        print(args.tag,len(r['tests']),len(r['events']),r['program'])
        if args.tag=='after':
            old=followup.verify(out/'before',names,fixed)
            assert old['tests']==r['tests'] and old['events']==r['events']
            print('逐项一致',followup.sha('\n'.join(r['events'])))


if __name__=='__main__':
    main()
