"""运行已构建的 G 系游戏层及客户端测试，核对两向十阶段宽屏帧和战斗更新、绘制耗时。"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from at_mechanic_replay import read_frame

ROOT = Path(__file__).resolve().parents[1]
PATTERN = re.compile(r"G-series right=(true|false) updates=(\d+) update_us=(\d+) samples=(\d+) render_us=(\d+) peak=(\d+)")
PREFIX = "gunner_mechanic_gseries_"


def check_frames(folder, log):
    """用同一套 PNG 行距和校验和验证器核对方向、必要阶段、指标和帧内容。"""
    rows = {}
    for right, *values in PATTERN.findall(log):
        updates, update_us, samples, render_us, peak = map(int, values)
        if right in rows or samples != 10 or min(updates, update_us, render_us) <= 0 or peak < 7:
            raise ValueError(f"回放数据不完整 {right} {values}")
        frames = {}
        for phase in range(samples):
            matches = list(folder.glob(f"gseries-{right}-{phase}-*.png"))
            if len(matches) != 1:
                raise ValueError(f"回放方向 {right} 缺失或重复阶段 {phase}")
            frames[matches[0].name] = read_frame(matches[0], 854)
        if len(set(frames.values())) < 6:
            raise ValueError(f"回放方向 {right} 未出现足够的阶段变化")
        rows[right] = dict(updates=updates, mean_update_us=update_us / updates, samples=samples,
                           mean_draw_us=render_us / samples, peak_objects=peak, frames=frames)
    if set(rows) != {"true", "false"}:
        raise ValueError("需要双向回放及未截断的 --nocapture 输出")
    return rows


def replay(binary, count, folder):
    """调用已有的 Rust 测试程序，所有帧写入本轮专用目录，避免误取旧截图或重复编译。"""
    result = subprocess.run([binary.resolve(), PREFIX, "--test-threads=1", "--nocapture"],
                            cwd=ROOT, env=dict(os.environ, DNF_MECHANIC_GSERIES_FRAMES=str(folder)),
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False)
    (folder / f"{binary.name}.log").write_text(result.stdout)
    if result.returncode or f"test result: ok. {count} passed" not in result.stdout:
        raise RuntimeError(result.stdout)
    return result.stdout


def main():
    """独立验证已保存的帧，或指定测试二进制重新生成并验证。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game", type=Path)
    parser.add_argument("--client", type=Path)
    parser.add_argument("--frames", type=Path)
    parser.add_argument("--log", type=Path)
    args = parser.parse_args()
    if args.frames and args.log and not (args.game or args.client):
        folder = args.frames
        result = check_frames(folder, args.log.read_text())
    elif args.client and not (args.frames or args.log):
        root = ROOT / "artifacts/mechanic-gseries"
        root.mkdir(parents=True, exist_ok=True)
        folder = Path(tempfile.mkdtemp(prefix="replay-", dir=root))
        if args.game:
            replay(args.game, 4, folder)
        result = check_frames(folder, replay(args.client, 1, folder))
    else:
        parser.error("指定 --client 和可选的 --game，或指定 --frames 和 --log")
    print(json.dumps(dict(folder=str(folder), results=result), indent=2))


if __name__ == "__main__":
    main()
