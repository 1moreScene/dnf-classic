"""展开全部登记副本，逐个 MAP 和通道组合录制移动端画面。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
TEST = 'dungeon::room_audit::capture'


def binary():
    """使用当前源码编译测试程序，定位 Cargo 返回的真实可执行文件。"""
    result = subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
                             '--no-run', '--message-format=json-render-diagnostics'],
                            stdout=subprocess.PIPE, check=True, cwd=ROOT)
    for raw in result.stdout.splitlines():
        obj = json.loads(raw)
        if obj.get('executable') and obj['target']['name'] == 'dnf_client':
            return obj['executable']
    raise RuntimeError('没有生成 dnf_client 测试程序')


def main(out, jobs, supplement, doors_ms, only=None, pvf=None, collision_only=False, standalone=False, paths=None, source_images=False):
    """每个进程只渲染自己的 MAP 分片，保留每条房间登记和错误。"""
    sys.path.insert(0, str(ROOT / 'tools'))
    from verify_client_resources import DUNGEON_IMAGES
    exe = binary()
    out.mkdir(exist_ok=False, parents=True)
    (out / 'img').mkdir()
    packs = [*DUNGEON_IMAGES, 'dungeon-entry', 'dungeon-cityhall', 'dungeon-bloodhell',
             'dungeon-finale', 'dungeon-minimap', 'dungeon-pvp', 'dungeon-pvp-objects', 'town-agit']
    (out / 'packs.txt').write_text('\n'.join(packs), encoding='utf8')
    source = (pvf or ROOT / 'dnf-client/Script.pvf').resolve()
    with source.open('rb') as fp:
        (out / 'pvf.sha256').write_text(hashlib.file_digest(fp, 'sha256').hexdigest())
    env = dict(os.environ)
    env.pop("ROOM_PATHS", None)
    if paths:
        assert not only and not supplement
        env["ROOM_PATHS"] = str(paths.resolve())
    env.pop("ROOM_STANDALONE", None)
    if standalone:
        env["ROOM_STANDALONE"] = "1"
    env.pop("ROOM_COLLISION_ONLY", None)
    if collision_only:
        if doors_ms:
            raise ValueError('仅检查通行时使用初始场景')
        env["ROOM_COLLISION_ONLY"] = "1"
    if pvf:
        env['ROOM_PVF'] = str(source)
    else:
        env.pop('ROOM_PVF', None)
    env['ROOM_DOOR_MS'] = str(doors_ms)
    (out/'elapsed.txt').write_text(str(doors_ms))
    if supplement:
        from version_manifest import load_sources
        env['ROOM_SOURCE'] = str(load_sources()['client'] / 'ImagePacks2')
        retry = {r["map"] for f in supplement.glob("*.jsonl")
                 for r in map(json.loads,f.read_bytes().splitlines()) if 'error' in r and 'map' in r}
        (out/'retry.txt').write_text('\n'.join(map(str,sorted(retry))),encoding='utf8')
    else:
        env.pop("ROOM_SOURCE",None)
    if only:
        assert not supplement
        (out/"retry.txt").write_text("\n".join(str(int(x)) for x in only.split(",")),encoding="utf8")
    if source_images:
        from version_manifest import load_sources
        env['ROOM_SOURCE'] = str(load_sources()['client'] / 'ImagePacks2')
        (out/'source-images.txt').write_text(env['ROOM_SOURCE'], encoding='utf8')
    workers = []
    for n in range(jobs):
        with (out / f'{n}.log').open('wb') as log:
            workers.append(subprocess.Popen([exe, '--ignored', '--exact', TEST, '--nocapture'],
                cwd=ROOT / 'crates/client', stdout=log, stderr=subprocess.STDOUT,
                env=dict(env, ROOM_DIR=str(out), ROOM_PART=str(n), ROOM_JOBS=str(jobs))))
    status = [p.wait() for p in workers]
    if any(status):
        raise RuntimeError(f'有分片异常退出，检查日志 {status}')
    records = [json.loads(s) for i in range(jobs)
               for s in (out / f'{i}.jsonl').read_bytes().splitlines()]
    print('房间记录',len(records),'独立画面',sum('render' in r for r in records),
          '异常',sum('error' in r for r in records), flush=True)
    assert any('render' in r for r in records)


if __name__ == '__main__':
    cli = argparse.ArgumentParser()
    cli.add_argument('out',type=Path)
    cli.add_argument('--jobs',type=int,default=6)
    cli.add_argument('--supplement',type=Path)
    cli.add_argument('--doors-ms',type=int,default=0,help='正数时仅复查出口机位，推进场景动画指定毫秒')
    cli.add_argument('--only', help='只复查指定的 MAP，以逗号分隔')
    cli.add_argument('--pvf', type=Path, help='从候选归档读取脚本，保留实装客户端和服务端')
    cli.add_argument('--collision-only',action='store_true',help='只验证门区站立和返回落点，不绘制截图')
    cli.add_argument('--standalone',action='store_true',help='在不虚构迷宫相邻关系的条件下单独装入 MAP')
    cli.add_argument('--paths',type=Path,help='按相对 PVF 根目录的 MAP 路径逐行检查，不虚构游戏编号')
    cli.add_argument('--source-images',action='store_true',help='从本机原包补充只读诊断资源并标记来源')
    args = cli.parse_args()
    main(args.out.resolve(), args.jobs, args.supplement, args.doors_ms, args.only, args.pvf, args.collision_only, args.standalone, args.paths, args.source_images)
