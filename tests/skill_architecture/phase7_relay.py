"""复跑原装置测试。只在临时测试文件中接入独立 Rust 收包入口，不替换任何生产函数。"""
import argparse
import re
from unittest.mock import patch
import run
import phase7
import probe_paths as probes

MODULES = {'relay': probes.DEVICES, 'fusion_notice': probes.FUSION, 'apc_notice': probes.APC}
register=phase7.overlay


def fixture(original, source, name):
    """第九阶段的装置夹具只允许将默认开档改为共用接口，收包输入和断言仍逐字核对。"""
    text = original.read_text()
    if name == 'relay' and source.name != original.name:
        old = '''Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )'''
        assert text.count(old) == 1
        text = text.replace(old, 'crate::test_archive()')
    return text


def wire(home,names,version):
    """仅重新连接三个测试模块，对照原始输出和所有旧断言。"""
    register(home,names)
    fingerprints={}
    for name in names:
        original = MODULES[name].select(phase7.BASE.parent / 'original')
        source = MODULES[name].select(home)
        data=source.read_text()
        assert data.startswith(fixture(original, source, name)), name
        kind='apc' if name=='apc_notice' else 'relay'
        adapter=f'{phase7.TEST}/{kind}_{version}_test.rs'
        (home/adapter).write_bytes((run.ROOT/adapter).read_bytes())
        fingerprints[adapter]=run.digest(home/adapter)
        # 只改夹具中的原调用。装置消息、角色动作、方向、技能、传参时序及断言均由原 Rust 场景产生。
        if kind=='relay':
            seat,expected=(1,8) if name=='relay' else (0,3)
            data,n=re.subn(r'(other|observer|q)\.receive_device_effect\(([^\n()]+)\)',
                           rf'phase7_{name}::deliver(&mut \1, \2, {seat}, now)',data)
            assert n==expected,(name,n)
        end='; }\n'
        assert data.endswith(end)
        source.write_text(data[:-len(end)]+f'; include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../{adapter}"))'+end)
    phase7.write(home.parent/'adapters.json',fingerprints)


def main():
    """已编译的测试程序和事件都留在单独的前后目录。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('tag',choices=['before','after'])
    parser.add_argument('out')
    parser.add_argument('--compare')
    args=parser.parse_args()
    with patch.dict(phase7.MODULES,MODULES),patch.object(phase7,'overlay',lambda home,names:wire(home,names,args.tag)):
        phase7.probe(args.out,args.tag,list(MODULES))
    if args.compare:
        a,b=[phase7.P/x for x in (args.compare,args.out)]
        old,new=[run.compare.read(d/'identity.json') for d in (a,b)]
        assert old['tag']=='before' and new['tag']=='after'
        assert old['inputs']==new['inputs'] and old['names']==new['names']
        for d,meta in [(a,old),(b,new)]:
            assert meta['program']==run.digest(d/'game-tests')
            files=run.compare.read(d/'adapters.json')
            assert files==run.manifest(d/'source',files)==run.manifest(run.ROOT,files)
        assert (a/'events.json').read_bytes()==(b/'events.json').read_bytes()
        print('装置通知逐字节及接受结果一致')


if __name__=='__main__':
    main()
