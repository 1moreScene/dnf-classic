"""复核原 CNEdit 三段皮肤的参数保存、背景绘制和组合框接入，不运行来源 EXE。"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import tempfile

from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

RANGES = [(0x9672A0, 0x96736C), (0xBA27C0, 0xBA2884),
          (0xBA3220, 0xBA3424), (0xB92F9C, 0xB93060),
          (0xBA2730, 0xBA27B7), (0xACF760, 0xACF8F0),
          (0xAD1360, 0xAD13C4), (0xAD17A0, 0xAD1810),
          (0xBA7D30, 0xBA7D4E)]


def produce(destination: Path):
    """为同版本完整区间生成摘要和可复核原指令，明确保留字体报告高度的依赖。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(exe)
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('EXE version mismatch')
    export(exe, RANGES, destination)
    text = destination.with_suffix('.txt')
    text.write_text('\n'.join(line.rstrip() for line in text.read_text(encoding='utf-8').splitlines()) + '\n', encoding='utf-8')
    document = json.loads(destination.read_text(encoding='utf-8'))
    caret = raw[offset(0xEC9F98):offset(0xEC9F98) + 4]
    if caret != b'|\x00\x00\x00':
        raise ValueError('CNEdit caret literal differs')
    document['caret_string'] = dict(va='0x00EC9F98', bytes_hex=caret.hex(),
                                    sha256=hashlib.sha256(caret).hexdigest(), text='|')
    document.update(scope='Fixed-version static CNEdit three-part background construction and draw; no original-client or GDI pixel-equivalence claim',
                    notes=[
                        '9672A0 forwards six constructor arguments to BA27C0; its three image arguments are resolved through BAC6E0 and stored at edit+118/+11C/+120, with edit+124 enabling this background.',
                        'B92FE4..B92FF5 supplies WindowCommon frames 63,64,65 to that same constructor for an editable combo; the plain PVF edit wrapper remains a distinct single-background-image consumer.',
                        'BA3245..BA325B computes top offset with 32-bit SUB, logical SHR by 1, then INC from middle cropped height and font reported height. The preview uses its shared Font line height; original GDI glyph metrics remain separately unverified.',
                        'BA27C0 stores its second argument at edit+74 (zero becomes 65536). The plain PVF wrapper passes p4 to the same field through BA2730; the Rust EditBuffer.pixel_limit retains that mapping. BA325C..BA326C reads edit+74 as the skin repeat width, using 30 for sentinel 65536. It does not use the separately assigned edit+1C control width.',
                        'BA326F..BA328F draws the left image at x-left.cropped_width-3; BA3294..BA32C4 draws the middle image at every x-3..x+input_width-1; BA32C6..BA32E0 draws the right image at x+input_width. All images share y-top_offset and retain their original height.',
                        'BA3328..BA334B draws text at edit+14/+18 through the common font; BA33BE subtracts one from prefix width and BA33FC..BA3418 draws the UTF-16 vertical-bar string at EC9F98 with that same font and color. It does not draw a rectangle as tall as edit+20.',
                        'BA7D30 reports font height from the cached glyph cell height and scale; this is the same interface used by the skin at BA3251. The Rust rasterizer must use one consistent ascent/descent, baseline and line box; its bitmap placement is not proven GDI-equivalent.',
                    ])
    destination.write_text(json.dumps(document, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def main():
    """生成独立背景证据或逐字节复核，避免将单图 PVF 记录解释为三段皮肤。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    destination = ROOT / 'docs/pvf-script/evidence/ui-edit-skin-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as folder:
            actual = Path(folder) / destination.name
            produce(actual)
            for suffix in ('.json', '.txt'):
                if actual.with_suffix(suffix).read_bytes() != destination.with_suffix(suffix).read_bytes():
                    raise ValueError('CNEdit skin evidence differs')
    else:
        produce(destination)
    print(json.dumps(dict(ranges=len(RANGES), exe_sha256=EXE_HASH, checked=args.check)))


if __name__ == '__main__':
    main()
