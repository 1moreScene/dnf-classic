"""只从固定本地 EXE 导出 IMG 编号 1 的索引、正文、标志和坐标消费者证据。"""
from __future__ import annotations

import argparse
import json
import tempfile
from pathlib import Path

from exe_disasm import ROOT, export
from npk_img_probe import EXE_HASH

# 每个区间从已确认指令边界开始；末端是复核范围，不一律表示整个函数结束。
RANGES = [
    (0xBAAFA0, 0xBAB420, "image factory and input flag selection"),
    (0xBA8BC0, 0xBA8D64, "texture constructors clear input conversion flags"),
    (0xB98EE0, 0xB98F30, "flag setters 0x08 and 0x10"),
    (0xB9A120, 0xB9A310, "CND3DTexture16 file metadata including shared return tails"),
    (0xB9A310, 0xB9A500, "CND3DTexture16 indexed metadata including shared return tails"),
    (0xB9A920, 0xB9AB20, "CND3DTexture16 pointer metadata including shared return tails"),
    (0xB9E540, 0xB9E611, "CND3DTexture32 file metadata, guarded compression 1"),
    (0xB9E7A0, 0xB9E866, "CND3DTexture32 indexed metadata, guarded compression 1"),
    (0xB9EA00, 0xB9EAD0, "CND3DTexture32 pointer metadata, guarded compression 1"),
    (0xB9AB20, 0xB9AD8C, "CND3DTexture16 full file reader, coordinates and raw rows"),
    (0xB9B470, 0xB9B6B5, "CND3DTexture16 alternate file reader"),
    (0xB99150, 0xB9937C, "CND3DTexture16 mode 2 file payload"),
    (0xB9BD30, 0xB9BE75, "CND3DTexture16 full memory reader"),
    (0xB9A500, 0xB9A64B, "CND3DTexture16 mode 2 memory payload"),
    (0xB9B437, 0xB9B44A, "CND3DTexture16 full file unlock and completion"),
    (0xB9C342, 0xB9C35A, "CND3DTexture16 full memory cursor update and completion"),
    (0xB9EC80, 0xB9EF53, "CND3DTexture32 full file input format branches"),
    (0xB9F800, 0xB9FABB, "CND3DTexture32 alternate file input format branches"),
    (0xB9C890, 0xB9CB1D, "CND3DTexture32 mode 2 file payload"),
    (0xBA0260, 0xBA054C, "CND3DTexture32 full memory input format branches"),
    (0xB9DB50, 0xB9DDD8, "CND3DTexture32 mode 2 memory payload"),
    (0xB9E500, 0xB9E51B, "CND3DTexture32 mode 2 memory completion"),
    (0xB968B0, 0xB96B30, "common texture allocation and geometry initialization"),
    (0xB96590, 0xB966E0, "common texture lock and unlock"),
    (0xBAC930, 0xBACB9A, "version 2 file index offset accumulation"),
    (0xBAD2B0, 0xBAD5E0, "version 2 pointer index offset accumulation"),
    (0xBAD5E0, 0xBADB10, "memory pack full-reader route"),
    (0xBAEBC0, 0xBAF030, "file pack version 1 metadata and seek"),
    (0xBAF030, 0xBAF2ED, "demand load and pre-load empty predicate"),
    (0xB967B0, 0xB96850, "pre-load and post-load draw availability"),
    (0xB96C50, 0xB96E08, "signed geometry consumed by common draw"),
]


def build() -> dict:
    """按固定地址重建原始指令证据，不执行来源 EXE。"""
    with tempfile.TemporaryDirectory() as folder:
        output = Path(folder) / "evidence.json"
        export(ROOT / "raw-exe/DNF.exe", [(a, b) for a, b, _ in RANGES], output)
        result = json.loads(output.read_text(encoding="utf-8"))
    if result["exe_sha256"] != EXE_HASH:
        raise ValueError("EXE hash differs from researched baseline")
    for block, (_, _, purpose) in zip(result["ranges"], RANGES, strict=True):
        block["purpose"] = purpose
    result["scope"] = "Fixed EXE instruction evidence; no original game execution, GPU validation or compression-1 source asset sample."
    result["input_branches"] = [
        dict(texture="CND3DTexture16", flags=0, index_bytes_without_color=16, payload_prefix_bytes=8, pixel_stride=2),
        dict(texture="CND3DTexture16", flags=8, index_bytes_without_color=16, payload_prefix_bytes=8, pixel_stride=2),
        dict(texture="CND3DTexture16", flags=16, index_bytes_without_color=16, payload_prefix_bytes=0, pixel_stride=4),
        dict(texture="CND3DTexture32", flags=0, metadata="diagnostic; returns 4 with no dimensions consumed"),
        dict(texture="CND3DTexture32", flags=8, index_bytes_without_color=16, payload_prefix_bytes=8, pixel_stride=2),
        dict(texture="CND3DTexture32", flags=16, index_bytes_without_color=16, payload_prefix_bytes=8, pixel_stride=2),
    ]
    result["confirmed_rules"] = dict(
        frame_index_bytes=20, fields=["color", "compression", "width", "height", "declared_bytes"],
        source_colors={"14": dict(payload_prefix_bytes=8, pixel_stride=2),
                       "15": dict(payload_prefix_bytes=8, pixel_stride=2),
                       "16": dict(payload_prefix_bytes=0, pixel_stride=4, pack_route="CND3DTexture4444 with input flag 0x10; native CND3DTexture32 metadata rejects")},
        prefix="two little-endian 32-bit coordinate fields, stored as signed low-16-bit x/y",
        declared_bytes="saved in object+0x38, not used to consume compression-1 pixels",
        canvas="width and height from index; initial x/y zero; prefix applied during payload read",
        codec="uncompressed rows; no zlib call",
        pre_load_empty="compression 1 starts with x=0, canvas_width=width; width=height=1 cannot satisfy x==canvas_width before payload load",
    )
    return result


def main() -> int:
    """导出或核对专用证据；检查模式不修改既有文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "docs/resources/evidence/img-compression-1-exe.json")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    document = build()
    if args.check:
        if document != json.loads(args.output.read_text(encoding="utf-8")):
            print("Compression 1 EXE evidence differs")
            return 1
    else:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(document, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        lines = []
        for block in document["ranges"]:
            lines.append(f"\n{block['start']}..{block['end']} {block['purpose']} SHA256={block['sha256']}")
            lines.extend(f"{i['va']} {i['mnemonic']:8} {i['operands']}" for i in block["instructions"])
        args.output.with_suffix(".txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"Compression 1 EXE evidence: {len(document['ranges'])} ranges, SHA256={EXE_HASH}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
