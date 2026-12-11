"""在新电脑登记原客户端位置，参考服务端默认使用仓库中的固定文件。"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

from version_manifest import ROOT, SERVER_REFERENCES


def configure(client: Path, server: Path | None = None) -> dict:
    """核对来源目录，仅写入本机配置，不复制或修改已安装的原客户端。"""
    client = client.expanduser().resolve(strict=True)
    if not (client / "Script.pvf").is_file() or not (client / "ImagePacks2").is_dir():
        raise ValueError("客户端目录必须包含 Script.pvf 和 ImagePacks2")
    reference = server.expanduser().resolve(strict=True) if server else ROOT / "references/Citris60-Server"
    for name in SERVER_REFERENCES:
        if not (reference / name).is_file():
            raise ValueError(f"缺少参考服务端文件：{name}")
    record = dict(client=client.as_posix(), server=reference.as_posix() if server else "references/Citris60-Server")
    destination = ROOT / "config/sources.local.json"
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(json.dumps(record, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return record


def main() -> int:
    """接收本机安装路径，写入不提交 Git 的来源配置。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", type=Path, required=True)
    parser.add_argument("--server", type=Path)
    args = parser.parse_args()
    print(json.dumps(configure(args.client, args.server), ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError) as error:
        raise SystemExit(str(error))
