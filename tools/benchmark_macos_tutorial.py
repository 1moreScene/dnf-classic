"""在独立临时频道中测量教学首房，每次只启动本次测试的客户端与服务端。"""
import argparse
from bisect import bisect_right
import json
import os
from pathlib import Path
from statistics import mean
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
import test_characters as characters
from test_opening import Opening
from viewport import check_frame


def summarize(data, warmup):
    """按相邻实际提交的时间差分离事件循环、更新、绘制、取帧与提交耗时。"""
    frames = data['frames']
    # 零预热从第一帧开始更新的时刻算起，也检查首次交付之前开始的整秒窗口。
    times = [0] + [f['elapsed_wall_ns'] for f in frames]
    times = times[warmup:]
    intervals = [b - a for a, b in zip(times, times[1:])]
    ordered = sorted(intervals)
    frames = frames[warmup:]
    windows = [bisect_right(times, t + 10**9) - i - 1 for i, t in enumerate(times)
               if t + 10**9 <= times[-1]]
    result = dict(fps=round(1e9/mean(intervals), 1), min_1s=min(windows, default=None),
                  p50_us=round(ordered[(50*len(ordered)-1)//100]/1000, 1),
                  p95_us=round(ordered[(95*len(ordered)-1)//100]/1000, 1),
                  p99_us=round(ordered[(99*len(ordered)-1)//100]/1000, 1),
                  surface=frames[-1]['surface'], controls=frames[-1]['controls'],
                  vsync=sum(f.get('gpu', {}).get('vsync', False) for f in frames))
    for name in ('update', 'render', 'present', 'frame_work', 'acquire', 'encode', 'submit', 'swap'):
        result[name+'_us'] = round(mean(f.get(name+'_ns', f.get('gpu', {}).get(name+'_ns', 0))
                                       for f in frames)/1000, 1)
    # 并行呈现时下一帧会早于上一帧的提交完成时刻开始，分别统计重叠量和空档。
    gaps = [dt - f['frame_work_ns'] for dt, f in zip(intervals, frames)]
    result['event_us'] = round(mean(max(0, d) for d in gaps)/1000, 1)
    result['overlap_us'] = round(mean(max(0, -d) for d in gaps)/1000, 1)
    return result


def run(args):
    """使用正式建角和教学入口，按回放跳过漫画，在首房测量窗口呈现。"""
    out = args.output.resolve()
    out.mkdir(parents=True)
    fixture = Opening()
    fixture.setUp()
    try:
        peer = fixture.peer()
        peer.roster()
        if peer.create('教学测试')[0] != b'\1':
            raise RuntimeError('教学测试建角失败')
        peer.close()
        actions = fixture.start_room() + [dict(type='key', key='Escape'), dict(type='key', key='Enter'),
                                          dict(type='tick', milliseconds=600)]
        if args.attack:
            actions += [dict(type='click', control='npc-dialog:skip'),
                        dict(type='click', control='tutorial:accept'),
                        dict(type='tick', milliseconds=800),
                        dict(type='physical_key_state', key='KeyX', down=True)]
        events = out / 'events.json'
        events.write_text(json.dumps(actions))
        command = [str(args.client.resolve()), '--characters', '--account', 'test', '--server',
                   f'{fixture.address[0]}:{fixture.address[1]}', '--events', str(events)]
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(fixture.root))
        # 默认启动必须与直接打开客户端一致，不能继承外部指定的渲染器。
        env.pop('DNF_RENDERER', None)
        if args.renderer != 'default':
            env['DNF_RENDERER'] = args.renderer
        if args.renderer == 'metal':
            command.append('--gpu')
        for key in ('DNF_DRAW_PROFILE', 'DNF_FRAME_PROFILE', 'DNF_FRAME_PROFILE_PNG',
                    'DNF_VERIFY_DRAW_CACHE', 'DNF_DISABLE_DRAW_CACHE', 'DNF_VERIFY_PRESENT_DAMAGE'):
            env.pop(key, None)
        profile = out/'window.json'
        env.update(DNF_FRAME_PROFILE=str(profile), DNF_FRAME_PROFILE_FRAMES=str(args.frames),
                   DNF_FRAME_PROFILE_PNG=str(out/'frame.png'))
        if not args.visible:
            command.append('--window-smoke')
        with (out/'window.log').open('wb') as log, subprocess.Popen(
                command, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT) as proc:
            try:
                if args.sample:
                    for _ in range(300):
                        if b'renderer=' in (out/'window.log').read_bytes() or proc.poll() is not None:
                            break
                        time.sleep(.05)
                    if proc.poll() is None:
                        subprocess.run(['sample', str(proc.pid), '1', '1', '-file', str(out/'sample.txt')],
                                       capture_output=True, timeout=12)
                code = proc.wait(timeout=30)
            finally:
                if proc.poll() is None:
                    proc.kill()
        if code:
            raise RuntimeError((out/'window.log').read_text()[-1200:])
        log = (out/'window.log').read_text()
        if 'map/tutorial/tutorial.map' not in log:
            raise RuntimeError('未进入教学首房')
        data = json.loads(profile.read_bytes())
        assert data['completed'] and data['presented_frames'] == args.frames
        check_frame(out/'frame.png')
        summary = summarize(data, args.warmup)
        backend, = [line.split()[0].split('=')[1].lower() for line in log.splitlines()
                    if line.startswith('renderer=')]
        if args.renderer != 'default' and backend != args.renderer:
            raise RuntimeError(f'请求 {args.renderer}，实际使用 {backend}')
        summary.update(visible=args.visible, renderer=backend, requested=args.renderer, frames=args.frames, attack=args.attack,
                       warmup=args.warmup, sampling=args.sample,
                       shared='present=IOSurface' in log)
        summary['verified'] = 'IOSurface verified=' in log
        if summary['vsync']:
            print('检测到垂直同步帧，此轮不能用来评估关闭垂直同步时的性能。', file=sys.stderr)
        (out/'summary.json').write_text(json.dumps(summary, indent=2)+'\n')
        print(json.dumps(summary), flush=True)
    finally:
        fixture.tearDown()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--client', type=Path, default=characters.CLIENT)
    parser.add_argument('--renderer', choices=('default', 'metal', 'software'), default='default')
    parser.add_argument('--visible', action='store_true')
    parser.add_argument('--sample', action='store_true')
    parser.add_argument('--attack', action='store_true', help='在教学引导后保持普通攻击输入')
    parser.add_argument('--frames', type=int, default=900)
    parser.add_argument('--warmup', type=int, default=100)
    args = parser.parse_args()
    if not 0 <= args.warmup < args.frames:
        parser.error('预热帧数应非负且小于总帧数')
    run(args)
