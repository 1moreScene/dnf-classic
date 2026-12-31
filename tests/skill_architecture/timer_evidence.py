"""复查本地 Citris-60 的 CNTimer。只提供外部时钟与输入，所有布尔位和算术均由原函数写回。"""
from pathlib import Path
import argparse
import hashlib
import json
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT/"tests"), str(ROOT/"tools")]
from reference_regeneration_exe import OriginalRegenerationClock

OUTPUT = ROOT / "docs/skill-architecture/timer-samples.json"
CALLS = {"Start": 0xBC3BF0, "Reset": 0xBC3C70, "SetEnable": 0xBC3CB0,
         "Suspend": 0xBC3DC0, "resume": 0xBC3E40}
FLAGS = {"IsEnable": 0xBC3B60, "IsStart": 0xBC3B70, "IsSuspend": 0xBC3B80, "IsTime": 0x4467F0}


def samples():
    """分别覆盖初始禁用、重复开启、负偏移、挂起中开始、时钟回绕和重复重启。"""
    machine = OriginalRegenerationClock()
    result = []
    for start in [0, 2147483640, -1000]:
        machine.reset()
        timer = machine.actor + 0x80
        for offset in (8, 0x10, 0x18, 0x20, 0x28):
            machine.protect(timer+offset, 0)
        series = []
        for delta, operation, *args in [
            (0, "Start", 5, 1), (0, "SetEnable", 1), (2, "Start", 15, -3),
            (3, "Start", 8, 23), (4, "Suspend"), (7, "Suspend"), (10, "resume"),
            (13, "resume"), (25, "sample"), (26, "sample"), (27, "SetEnable", 0),
            (30, "SetEnable", 1), (32, "Reset"), (34, "Suspend"), (36, "Start", 6, 2),
            (40, "sample"), (42, "resume"), (46, "sample"), (49, "Reset"),
            (52, "Start", 0, 0), (53, "SetEnable", 0), (56, "Reset"),
        ]:
            now = (start+delta+2**31) % 2**32 - 2**31
            machine.write_i(machine.clock_data, now)
            if operation in CALLS:
                machine.call(CALLS[operation], args, receiver=timer)
            series.append(dict(now=now, operation=operation, args=args,
                elapsed=machine.call(0xBC3B90, [], receiver=timer),
                flags={k: bool(machine.call(v, [], receiver=timer) & 255) for k, v in FLAGS.items()}))
        result.append(series)
    return dict(exe=hashlib.sha256((ROOT/"raw-exe/DNF.exe").read_bytes()).hexdigest(),
                operations={k: hex(v) for k, v in (CALLS | FLAGS | {"Get": 0xBC3B90}).items()},
                series=result)


def main():
    """默认只比对，显式写入时才更新受测样本。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    data = samples()
    if args.write:
        OUTPUT.write_text(json.dumps(data, ensure_ascii=False, indent=2)+"\n")
    assert data == json.loads(OUTPUT.read_text())
    print("已比对原版计时器采样", sum(map(len, data["series"])))


if __name__ == "__main__":
    main()
