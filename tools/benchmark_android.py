"""从 ADB 采集 Android 系统的实际显示时间与客户端提交和音频统计。"""
import argparse
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import time

APP = 'org.dnfclassic.client'
ADB = Path(os.environ.get('ANDROID_HOME', r'C:\Program Files (x86)\Android\android-sdk')) / 'platform-tools/adb.exe'


def map_timing(data):
    """将完整的同地图采样段按帧数加权，单独报告提交时钟，避免混入系统显示帧率。"""
    groups = {}
    for match in re.finditer(
        r'DNF_FRAME frames=(\d+) ns=(\d+) p95_ns=\d+ p99_ns=\d+ max_ns=\d+ '
        r'map=(.*?) update_us=(\d+) record_us=(\d+) draw_us=(\d+) present_us=(\d+)', data
    ):
        frames, elapsed, path, *times = match.groups()
        count = int(frames)
        row = groups.setdefault(path, [0] * 6)
        row[0] += count
        row[1] += int(elapsed)
        for i, time_us in enumerate(times, 2):
            row[i] += int(time_us) * count
    results = []
    for path, (n, elapsed, *total_us) in groups.items():
        if n and elapsed:
            stages = dict(zip(('update', 'record', 'draw', 'present'),
                              (round(v / n, 1) for v in total_us)))
            results.append(dict(map=path, frames=n, submitted_fps=round(n*1e9/elapsed, 2),
                                average_us=stages))
    return results


def sample(device, seconds):
    """按当前进程和游戏图层取样，不截屏、不注入操作、不读取账号。"""
    def adb(*args):
        """从已授权的设备读取一条诊断命令的输出。"""
        return subprocess.check_output([ADB, '-s', device, *args], timeout=10,
                                       encoding='utf8', errors='replace').strip()

    pid = adb('shell', 'pidof', APP)
    if not pid.isdigit():
        raise RuntimeError('客户端未运行')
    layers = adb('shell', 'dumpsys', 'SurfaceFlinger', '--list').splitlines()
    layer = next(x for x in layers if x.startswith(f'{APP}/{APP}.Game#'))
    initial = adb('logcat', '-d', '--pid=' + pid, '-s', 'RustStdoutStderr:I')
    old = set(initial.splitlines())
    samples = set()
    start = time.monotonic()
    while True:
        lines = adb('shell', 'dumpsys', 'SurfaceFlinger', '--latency', layer).splitlines()
        points = [int(x.split()[1]) for x in lines[1:] if len(x.split()) == 3]
        points = [x for x in points if 0 < x < 2**63 - 1]
        if not samples:
            samples.add(max(points))
        samples.update(x for x in points if x > min(samples))
        if time.monotonic()-start >= seconds:
            break
        time.sleep(.35)
    if adb('shell', 'pidof', APP) != pid:
        raise RuntimeError('采样过程中进程重启')
    lines = adb('logcat', '-d', '--pid=' + pid, '-s', 'RustStdoutStderr:I').splitlines()
    data = '\n'.join(x for x in lines if x not in old)
    frames = re.findall(r'DNF_FRAME frames=(\d+) ns=(\d+)', data)
    audio = re.findall(r'DNF_AUDIO elapsed_ms=(\d+) frames=(\d+) missing=(\d+) max_callback=(\d+)', data)
    stamps = sorted(samples)
    gaps = [(b-a)/1e6 for a,b in zip(stamps,stamps[1:])]
    if len(gaps) < 2:
        raise RuntimeError('没有取得连续的 SurfaceFlinger 呈现记录')
    return dict(pid=pid, backend=re.findall('renderer=.*',initial)[-1:],
                frames=len(gaps), seconds=round((stamps[-1]-stamps[0])/1e9,3),
                display_fps=round(1000/statistics.mean(gaps),2),
                p95_ms=round(statistics.quantiles(gaps,n=100)[94],2),
                submitted_fps=round(sum(int(f) for f,t in frames)*1e9/sum(int(t) for f,t in frames),2) if frames else None,
                by_map=map_timing(data),
                audio=[dict(elapsed_ms=int(ms), frames=int(count), missing=int(miss),
                            max_callback=int(burst)) for ms,count,miss,burst in audio])


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('device')
    parser.add_argument('--seconds',type=float,default=15)
    options = parser.parse_args()
    print(json.dumps(sample(options.device,options.seconds),indent=2))
