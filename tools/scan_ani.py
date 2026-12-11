"""用独立 Python ANI 读取器扫描基准 PVF，定位全部格式分支与异常。"""
from __future__ import annotations

import collections
import json
import struct
import sys
from pathlib import Path

from version_manifest import ROOT, load_sources

sys.path.insert(0, str(ROOT / "tests"))
from reference_pvf import Archive
from reference_ani import parse


def main():
    """扫描二进制 ANI 并输出参数频率及失败样本。"""
    archive = Archive.open(load_sources()["client"] / "Script.pvf")
    tags = collections.Counter()
    errors = []
    total = frames = 0
    for entry in archive.entries:
        if not entry["path"].endswith(".ani"):
            continue
        raw = archive.read(entry["path"])
        if not raw or not any(b < 32 and b not in (9, 10, 13) for b in raw):
            continue
        total += 1
        try:
            model = parse(raw)
            tags.update(f"global:{p['tag']}" for p in model["global_parameters"])
            for frame in model["frames"]:
                frames += 1
                tags.update(f"box:{p['tag']}" for p in frame["boxes"])
                tags.update(f"frame:{p['tag']}" for p in frame["parameters"])
        except (ValueError, struct.error) as error:
            errors.append(dict(path=entry["path"], error=str(error), prefix=raw[:24].hex()))
    result = dict(files=total, frames=frames, tags=dict(tags), errors=errors)
    output = ROOT / "artifacts/ani-scan.json"
    output.parent.mkdir(exist_ok=True)
    output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(files=total, frames=frames, errors=len(errors), output=str(output)), ensure_ascii=True))


if __name__ == "__main__":
    main()
