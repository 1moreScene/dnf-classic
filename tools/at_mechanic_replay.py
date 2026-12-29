"""从技能栏和触屏环进入 G-1 与 G-0，核对两种宽屏、左右方向、飞行与退场。"""
import argparse
import csv
from hashlib import sha256
import json
import os
from pathlib import Path
from statistics import mean, median
from struct import unpack_from
import subprocess
import tempfile
from zlib import crc32, decompress

ROOT = Path(__file__).resolve().parents[1]
STAGES = {'g1', 'cast', 'cursor', 'arrival', 'flash', 'gun', 'missile', 'laser', 'impact', 'departure', 'end'}
LAYERS = ('smoke', 'impact', 'beam', 'shell', 'departure')


def read_frame(path, width):
    """校验 Canvas 保存的 RGB 图块和行距，按解压后的帧正文比较阶段差异。"""
    data = path.read_bytes()
    header = unpack_from('>2I5B', data, 16)
    if data[:8] != b'\x89PNG\r\n\x1a\n' or header != (width, 480, 8, 2, 0, 0, 0):
        raise ValueError(f'画布宽高或颜色格式错误 {path}')
    offset = 8
    stream = bytearray()
    while offset < len(data):
        size, kind = unpack_from('>I4s', data, offset)
        end = offset + size + 8
        if crc32(data[offset + 4:end]) != unpack_from('>I', data, end)[0]:
            raise ValueError(f'PNG 校验失败 {path}')
        if kind == b'IDAT':
            stream.extend(data[offset + 8:end])
        offset = end + 4
    raw = decompress(stream)
    if kind != b'IEND' or len(raw) != 480 * (width * 3 + 1) or max(raw[::width * 3 + 1]) > 4:
        raise ValueError(f'PNG 行距或结束块错误 {path}')
    return sha256(raw).hexdigest()


def verify(folder, comparison=None):
    """核查四份回放的关键阶段、隐藏动画后产生的像素差和每轮的测量记录。"""
    results = {}
    compared = 0
    for width in (854, 1043):
        directions = []
        for side in ('left', 'right'):
            name = f'96-{width}-{side}'
            report = json.loads((folder / f'{name}.json').read_bytes())
            rows = report['frames']
            # 参考轮可能在切换地图时因素材清单更新而退出，只取该轮已经完整记录的方向。
            reference = comparison is not None and (comparison / f'{name}.json').is_file()
            if reference:
                old = json.loads((comparison / f'{name}.json').read_bytes())
                if [x['now'] for x in old['frames']] != [x['now'] for x in rows]:
                    raise ValueError(f'两次回放采样时刻不同 {name}')
            stages = {}
            previous = -1
            peak = [0] * len(LAYERS)
            dense = 0
            for row in rows:
                now = row['now']
                if now <= previous:
                    raise ValueError(f'时间倒退 {name} {now}')
                previous = now
                frame = folder / f'{name}-{now}.png'
                digest = read_frame(frame, width)
                if reference:
                    if frame.read_bytes() != (comparison / frame.name).read_bytes():
                        raise ValueError(f'两次回放画面不同 {name} {now}')
                    compared += 1
                for stage in row['stages']:
                    if stage != 'burst':
                        if stage in stages:
                            raise ValueError(f'重复登记阶段 {name} {stage}')
                        stages[stage] = digest
                peak = list(map(max, peak, row['layers']))
                dense += int(row['counts'][0] > 3 and row['counts'][2] > 0)
            if stages.keys() != STAGES or len(set(stages.values())) < 6:
                raise ValueError(f'缺少阶段或画面未变化 {name} {stages}')
            if not dense or not all(peak) or 'end' not in rows[-1]['stages']:
                raise ValueError(f'未绘制密集弹体、粒子或未退场 {name}')
            for slot, layer in enumerate(LAYERS):
                t, pixels = report['pixels'][layer]
                if not pixels or not any(r['now'] == t and r['layers'][slot] for r in rows):
                    raise ValueError(f'隐藏画面未产生差异 {name} {layer}')
            if sum(r['draw_us'] for r in rows) != report['draw_us']:
                raise ValueError(f'绘制计时不符 {name}')
            samples = sorted(r['draw_us'] for r in rows)
            slowest = max(rows, key=lambda r: r['draw_us'])
            results[name] = dict(stages=stages, drawn=len(rows), dense=dense,
                                 draw_mean_us=round(report['draw_us'] / len(rows), 2),
                                 draw_median_us=median(samples),
                                 draw_p95_us=samples[(95 * len(rows) + 99) // 100 - 1],
                                 draw_max_us=slowest['draw_us'], draw_slowest_ms=slowest['now'],
                                 update_mean_us=round(report['elapsed_us'] / report['updates'], 2),
                                 peak=report['peak'], layers=peak, pixels=report['pixels'],
                                 report_sha256=sha256((folder / f'{name}.json').read_bytes()).hexdigest())
            directions.append(stages)
        if directions[0] == directions[1]:
            raise ValueError(f'左右方向画面全部相同 {width}')
    if comparison is not None:
        if not compared:
            raise ValueError(f'参考目录没有可以对比的完整记录 {comparison}')
        print('参考轮逐字节对应', compared, '帧')
    return results


def save_evidence(folder, results, path):
    """保存每一帧的时间、可见控件、画面差和 PNG 校验值，以便以后逐帧重跑和定位。"""
    with path.open('w', newline='') as stream:
        table = csv.writer(stream, delimiter='\t', lineterminator='\n')
        table.writerow(['case', 'ms', 'stages', 'objects', 'attachments', 'particles',
                        'emitters', 'world_animations', *LAYERS, *[f'{k}_pixels' for k in LAYERS],
                        'png_sha256'])
        for name in results:
            report = json.loads((folder / f'{name}.json').read_bytes())
            for row in report['frames']:
                now = row['now']
                pixels = [report['pixels'][k][1] if report['pixels'][k][0] == now else '' for k in LAYERS]
                image = folder / f'{name}-{now}.png'
                table.writerow([name, now, ','.join(row['stages']), *row['counts'], *row['layers'],
                                *pixels, sha256(image.read_bytes()).hexdigest()])


def metrics(folder):
    """用 20 毫秒一步的 CSV 复核两个来源的同屏数量。计时按墙钟记录，分开报告中位数、P95 和最慢帧。"""
    fields = ('objects', 'layers', 'particles', 'emitters', 'effects', 'smoke', 'laser')
    results = {}
    for n in (1, 2):
        file = folder / f'96-{n}.csv'
        with file.open(newline='') as stream:
            rows = [{k: int(v) for k, v in row.items()} for row in csv.DictReader(stream)]
        if any(row['ms'] != i * 20 for i, row in enumerate(rows)) or any(rows[-1][k] for k in fields):
            raise ValueError(f'计时或回收错误 {file}')
        peak = {k: max(row[k] for row in rows) for k in fields}
        if any(v < n for v in peak.values()):
            raise ValueError(f'未触发相应绘制 {file}')

        def summary(values):
            """将每帧实测纳秒转成微秒。按升序第 ceil(95% × N) 个样本取 P95。"""
            x = sorted(v / 1000 for v in values)
            return {k: round(v, 2) for k, v in zip(('mean', 'median', 'p95', 'max'),
                    (mean(x), median(x), x[(95 * len(x) + 99) // 100 - 1], x[-1]))}

        result = dict(sha256=sha256(file.read_bytes()).hexdigest(), frames=len(rows), last_ms=rows[-1]['ms'],
                      peak=peak, first_peak_ms={k: next(r['ms'] for r in rows if r[k] == peak[k]) for k in fields},
                      update_us=summary(r['update_ns'] for r in rows),
                      callback_us=summary(r['callback_ns'] for r in rows),
                      total_us=summary(r['update_ns'] + r['callback_ns'] for r in rows))
        results[n] = result
        print(n, '名机械师', result)
    (folder / 'at_mechanic-stats.json').write_text(json.dumps(results, indent=2) + '\n')


def main():
    """可复用已编译的客户端测试程序，或仅复核之前保存的宽屏帧。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--frames', type=Path, default=ROOT / 'artifacts/at_mechanic_resources/frames')
    parser.add_argument('--compare', type=Path, help='逐张比较参考目录内已有完整记录的方向，主目录仍需包含四套宽屏帧')
    parser.add_argument('--evidence', type=Path, help='将已核对的宽屏帧写为 TSV，含每帧 PNG 的 SHA-256')
    option = parser.add_mutually_exclusive_group()
    option.add_argument('--binary', type=Path)
    option.add_argument('--verify-only', action='store_true')
    option.add_argument('--stats-only', type=Path, help='仅汇总 at_mechanic_two_casters 导出的 CSV')
    args = parser.parse_args()
    if args.stats_only:
        metrics(args.stats_only)
        return
    folder = args.frames.resolve()
    if not args.verify_only:
        folder.mkdir(parents=True, exist_ok=True)
        if any(folder.iterdir()):
            folder = Path(tempfile.mkdtemp(prefix=folder.name + '-', dir=folder.parent))
        command = [args.binary.resolve()] if args.binary else [
            'cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib', '--']
        command.extend(['at_mechanic_g0_wide_render', '--nocapture', '--test-threads=1'])
        env = dict(os.environ, DNF_AT_MECHANIC_FRAMES=str(folder), RUST_MIN_STACK=str(16 << 20))
        print(f'输出宽屏帧至 {folder}', flush=True)
        subprocess.run(command, cwd=ROOT, env=env, check=True)
    results = verify(folder, args.compare)
    if args.evidence:
        save_evidence(folder, results, args.evidence)
    (folder / 'at_mechanic-summary.json').write_text(json.dumps(results, indent=2) + '\n')
    for name, row in results.items():
        print(name, row['drawn'], '帧，更新和绘制平均耗时（µs）',
              row['update_mean_us'], row['draw_mean_us'], '峰值', row['peak'], row['layers'])


if __name__ == '__main__':
    main()
