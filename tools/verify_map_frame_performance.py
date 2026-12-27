"""用相同的真实窗口计时和内存门槛，扫描原登记地图的两处落点与全部选图背景。"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

from verify_frame_performance import ROOT, capture_process, summarize, add_memory_summary, meets_target
from viewport import SIZE

EXAMPLE=ROOT/'target/debug/examples/map_frame_performance.exe'


def main():
    """快照来自隔离会话，所有窗口和文件属于本次扫描，不修改账号或地图解锁条件。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--snapshot',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--frames',type=int,default=12000)
    parser.add_argument('--repeat',type=int,default=1)
    parser.add_argument('--case',action='append')
    parser.add_argument('--verify-pixels',action='store_true')
    args=parser.parse_args()
    if args.frames<=100 or args.repeat<1:
        parser.error('require frames > 100 and repeat > 0')
    args.output=args.output.resolve()
    args.output.mkdir(parents=True,exist_ok=False)
    snapshot=args.output/'snapshot.json'
    snapshot.write_bytes(args.snapshot.read_bytes())
    hashes=dict(example_sha256=hashlib.sha256(EXAMPLE.read_bytes()).hexdigest(),
        client_sha256=hashlib.sha256((ROOT/'target/debug/dnf-client.exe').read_bytes()).hexdigest(),
        snapshot_sha256=hashlib.sha256(snapshot.read_bytes()).hexdigest())
    listing=subprocess.run([str(EXAMPLE),'--list'],cwd=ROOT,capture_output=True,check=True,timeout=60)
    cases=json.loads(listing.stdout)
    if args.case:
        cases={name:cases[name] for name in args.case}
    (args.output/'cases.json').write_text(json.dumps(cases,indent=2),encoding='utf-8')
    results={}
    for name,declaration in cases.items():
        folder=args.output/name
        folder.mkdir()
        case=folder/'case.json'
        case.write_text(json.dumps(declaration),encoding='utf-8')
        runs=[]
        error=None
        for index in range(args.repeat):
            profile=folder/f'window-{index}.json'
            env=dict(os.environ,DNF_FRAME_PROFILE=str(profile),DNF_FRAME_PROFILE_FRAMES=str(args.frames))
            if args.verify_pixels:
                env.update(DNF_VERIFY_DRAW_CACHE='1',DNF_VERIFY_PRESENT_DAMAGE='1')
            run,memory=capture_process([str(EXAMPLE),str(snapshot),str(case)],env)
            (folder/f'window-{index}.memory.json').write_text(json.dumps(memory),encoding='utf-8')
            (folder/f'window-{index}.log').write_bytes(run.stdout+run.stderr)
            if run.returncode:
                error=run.stderr.decode('utf-8',errors='replace')
                break
            report=json.loads(profile.read_bytes())
            assert report['completed'] and report['presented_frames']==args.frames
            assert all(frame['controls']>0 and tuple(frame['surface']) == SIZE for frame in report['frames'])
            measured=summarize(report,100)
            add_memory_summary(measured,report,memory,100)
            runs.append(measured)
        passed=error is None and (args.verify_pixels or all(meets_target(run) for run in runs))
        results[name]=dict(passed=passed,case=declaration,runs=runs,error=error)
        print(json.dumps(dict(case=name,passed=passed,fps=[round(r['present_fps']) for r in runs],
            p95_us=[r['frame_interval_us']['p95'] for r in runs],
            memory_mb=[round(r['steady_memory']['working_set_bytes']/1e6,1) for r in runs],error=error)),flush=True)
        output=dict(passed=all(v['passed'] for v in results.values()),pixel_verification=args.verify_pixels,
            cases=results,completed=len(results)==len(cases),
            **hashes)
        (args.output/'summary.json').write_text(json.dumps(output,indent=2),encoding='utf-8')
    if not output['passed'] and not args.verify_pixels:
        raise SystemExit(1)


if __name__=='__main__':
    main()
