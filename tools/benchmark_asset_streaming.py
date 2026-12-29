"""在 macOS 上以同一套宽屏素材交替复测两个版本的前台窗口，原始帧统计与进程内存分别保存。"""
import argparse
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import re
import statistics
import struct
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
MIB = 1024 ** 2


def measure(command, env, folder):
    """从内核读取 rusage_info_v2 的 ri_phys_footprint，采样器不进入被测进程。"""
    usage = ctypes.CDLL('/usr/lib/libproc.dylib').proc_pid_rusage
    # 开头为 16 字节 UUID，随后第八个 uint64_t 为进程物理占用。
    data = (ctypes.c_uint64 * 40)()
    samples = []
    start = time.time_ns()
    with (folder/'window.log').open('wb') as log:
        with subprocess.Popen(command, cwd=ROOT, env=env, stdout=log, stderr=log) as proc:
            while proc.poll() is None:
                now = time.time_ns()
                if now - start > 180_000_000_000:
                    proc.kill()
                    raise TimeoutError(command)
                if usage(proc.pid, 2, ctypes.byref(data)) == 0:
                    samples.append([now, data[9]])
                time.sleep(.02)
    log = (folder/'window.log').read_text()
    if proc.returncode or 'renderer=Metal' not in log:
        raise RuntimeError(log[-1500:])
    (folder/'footprint.json').write_text(json.dumps(samples))
    return log, samples, start


def run(binary, scene, folder, count, warmup):
    """先验证完成帧数和画布，再按帧时间戳截取相同区间的进程占用，排除写出报告的内存。"""
    folder.mkdir(parents=True)
    command = ([binary, '--characters', '--offline'] if scene == 'characters'
               else [binary, '--visible'])
    profile, image = folder/'window.json', folder/'frame.png'
    with tempfile.TemporaryDirectory() as config:
        env = {k: v for k, v in os.environ.items() if not k.startswith('DNF_')}
        env.update(DNF_CONFIG_DIR=config, DNF_FRAME_PROFILE=str(profile),
                   DNF_FRAME_PROFILE_FRAMES=str(count), DNF_FRAME_PROFILE_PNG=str(image),
                   DNF_AUDIO_PROFILE='1', DNF_ASSET_MEMORY_PROFILE='1')
        log, samples, start = measure(command, env, folder)
    info = json.loads(profile.read_bytes())
    if not info['completed'] or info['presented_frames'] != count:
        raise RuntimeError('未完成全部窗口提交')
    if struct.unpack('>II', image.read_bytes()[16:24]) != (854, 480):
        raise RuntimeError('桌面画布尺寸有误')
    times = [0] + [f['elapsed_wall_ns'] for f in info['frames']]
    intervals = [(b-a)/1e6 for a, b in zip(times, times[1:])]
    steady = sorted(intervals[warmup:])
    base = info['first_start_unix_ns']
    memory = [v/MIB for t, v in samples if times[warmup] <= t-base <= times[-1]]
    stats = dict(scene=scene, binary=str(binary), sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                 frames=count, warmup=warmup, first_present_ms=round((base+times[1]-start)/1e6, 1),
                 all_fps=round(info['present_fps'], 2), fps=round(len(steady)*1000/sum(steady), 2),
                 p99_ms=round(steady[math.ceil(.99*len(steady))-1], 3),
                 max_ms=round(max(steady), 3), startup_max_ms=round(max(intervals[:warmup]), 3),
                 over_16ms=sum(x > 1000/60 for x in steady), over_33ms=sum(x > 1000/30 for x in steady),
                 footprint_mib=round(statistics.median(memory), 2), peak_mib=round(max(memory), 2),
                 vsync_frames=sum(f['gpu']['vsync'] for f in info['frames']), samples=len(memory))
    for line in log.splitlines():
        if line.startswith('battle='):
            stats['battle'] = json.loads(line[7:])
        if line.startswith('asset_cache_memory='):
            stats['assets'] = json.loads(line.split('=', 1)[1])
        if line.startswith('DNF_AUDIO '):
            stats.update({k: int(v) for k, v in re.findall(r'(missing|max_callback|late_samples|frames)=(\d+)', line)
                          if k != 'frames'})
            if match := re.search(r'frames=(\d+)', line):
                stats['audio_frames'] = int(match[1])
    if stats['vsync_frames'] or 'IOSurface verified=854x480' not in log:
        raise RuntimeError('窗口失焦或垂直同步开启，保留原始报告并排除该轮')
    if scene == 'battle' and (stats['battle']['min_mobs'] < 40 or stats['battle']['min_layers'] < 480
                              or stats['battle']['player_dead']):
        raise RuntimeError('战斗负载不完整')
    (folder/'stats.json').write_text(json.dumps(stats, indent=2, ensure_ascii=False))
    print(folder.name, {k: v for k, v in stats.items() if k not in ['sha256', 'binary', 'assets', 'battle']},
          flush=True)


def main():
    """每个目录放入 dnf-client 及 battle_benchmark，奇偶轮反转顺序。"""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('binaries', nargs='+', type=Path)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--frames', type=int, default=3600)
    p.add_argument('--warmup', type=int, default=120)
    p.add_argument('--rounds', type=int, default=1)
    p.add_argument('--scene', choices=['characters', 'battle', 'both'], default='both')
    args = p.parse_args()
    if not 0 < args.warmup < args.frames:
        p.error('预热帧数应大于零且小于采样帧数')
    for n in range(args.rounds):
        for scene in (['characters', 'battle'] if args.scene == 'both' else [args.scene]):
            for folder in (args.binaries[::-1] if n % 2 else args.binaries):
                exe = 'dnf-client' if scene == 'characters' else 'battle_benchmark'
                binary = folder.resolve()/exe
                if not binary.exists() and scene == 'battle':
                    binary = folder.resolve()/'examples'/exe
                run(binary, scene, args.output.resolve()/f'{folder.name}-{scene}-{n+1}',
                    args.frames, args.warmup)


if __name__ == '__main__':
    main()
