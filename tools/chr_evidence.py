"""重建固定 Citris EXE 的 CHR 读取分支、公共读取函数和抗性表证据。"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import tempfile

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from test_pvf import TOKEN_RE

RANGES = [(0x9071B0, 0x9085C0), (0x899580, 0x8996A9), (0x89A4B0, 0x89A56B),
          (0x89ACE0, 0x89ADA4), (0x89ADB0, 0x89AF40)]
ENUMS = {'[blow]', '[cut]', '[burn]', '[etc]', '[blood]', '[no blood]'}


def produce(destination: Path):
    """固定 EXE 原字节和 PVF 条目摘要，保留所有分支位置，不宣称已验证战斗消费者。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(exe)
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('EXE version differs')

    def wide(address):
        """只读取映射区间中的完整 UTF-16 字符串。"""
        start = end = offset(address)
        while raw[end:end + 2] != b'\0\0':
            end += 2
            if end - start > 256 or end + 2 > len(raw):
                raise ValueError('not a bounded UTF-16 string')
        return raw[start:end].decode('utf-16le')

    export(exe, RANGES, destination)
    listing = destination.with_suffix('.txt')
    listing.write_text('\n'.join(line.rstrip() for line in listing.read_text(encoding='utf-8').splitlines()) + '\n', encoding='utf-8')
    report = json.loads(destination.read_text(encoding='utf-8'))
    sites = {}
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    for instruction in engine.disasm(raw[offset(0x9071B0):offset(0x9085C0)], 0x9071B0):
        if instruction.mnemonic != 'push' or not instruction.op_str.startswith('0x'):
            continue
        address = int(instruction.op_str, 16)
        try:
            value = wide(address)
        except (ValueError, UnicodeError):
            continue
        if value.startswith('[') and value.endswith(']'):
            sites.setdefault(value, []).append(dict(instruction_va=f'0x{instruction.address:08X}', string_va=f'0x{address:08X}'))
    resistance = []
    for address in range(0xFECD38, 0xFECD7C, 4):
        target = struct.unpack_from('<I', raw, offset(address))[0]
        resistance.append(dict(table_va=f'0x{address:08X}', string_va=f'0x{target:08X}', tag=wide(target)))
    report.update(
        scope='Fixed local Citris EXE CHR reader 9071B0..9085C0 and shared scalar/string/tag readers. Declaration syntax and storage only; no original-client execution, skill state, rendering, hit or network settlement validation.',
        explicit_tag_sites={key: value for key, value in sites.items() if key not in ENUMS},
        weapon_enum_sites={key: value for key, value in sites.items() if key in ENUMS},
        resistance_table=resistance,
        attribute_storage_scale=dict(va='0x00DD38A0', bytes_hex=raw[offset(0xDD38A0):offset(0xDD38A0) + 4].hex(), value=struct.unpack_from('<f', raw, offset(0xDD38A0))[0]),
    )
    pvf = ROOT / 'dnf-client/Script.pvf'
    archive_raw = pvf.read_bytes()
    archive = Archive(archive_raw)
    report['pvf_sha256'] = hashlib.sha256(archive_raw).hexdigest()
    report['chr_sources'] = []
    for path in sorted(archive.by_path):
        if not path.endswith('.chr'):
            continue
        body = archive.read(path)
        tokens = [(m.lastgroup, m[0]) for m in TOKEN_RE.finditer(body.decode('cp949')) if m.lastgroup in ('tag', 'atom', 'quoted')]
        declarations = []
        for i, (kind, value) in enumerate(tokens):
            if kind != 'tag' or value.startswith('[/'):
                continue
            parameters = []
            for next_kind, next_value in tokens[i + 1:]:
                if next_kind == 'tag':
                    break
                parameters.append(next_value)
            declarations.append(dict(tag=value, parameters=parameters))
        report['chr_sources'].append(dict(path=path, sha256=hashlib.sha256(body).hexdigest(), bytes=len(body),
                                         role='outdated sample, not a current-reader compatibility target' if path.startswith('sample/') else 'active character declaration',
                                         declarations=declarations))
    report['confirmed_scope'] = [
        '9071B0 opens the script, resets the target through 912020, and dispatches tags through 89ADB0. Numeric helpers are 899580 (integer) and 899610 (float); string helpers 89A4B0 and 89ACE0 accept literals and string-table references.',
        '9072F7 reads exactly five growtype names; 9073A0..907599 redirects attribute, skill and module vectors for initial/growtype/awakening sections. 9075B3 reads two awakening names.',
        '907359 stores jump speed separately at job+BE4, independent of the selected attribute section. 90763C..907A22 reads nineteen scalar attributes; 908520..908575 dispatches the seventeen resistance names from FECD38..FECD7C.',
        '907B23 sets module damage rate count to four. Attribute values are read as float, scaled by DD38A0 (10), then stored as integer/word. The reconstruction parser retains source units and does not implement those runtime conversions.',
        '907B59..907F55 reads twenty-five single motions. 907F5A/907FB0/908006 clear then append attack/ghost/etc motion vectors in declaration order. 908060..90815B reads the separate single and vector attack-info declarations.',
        '908160..9081D4 appends one weapon record per weapon wav block, including empty blocks. 9081D9..90835D reads two strings, one integer and three floats per hit-info row. 908365..908445 reads four floats per skill-info row; each row advances by 58 hex bytes.',
        '908494..90851E reads six pairs for upgrade weapon attack power rate. 90844A stores body image path separately by job.',
    ]
    report['limitations'] = [
        'This is the hash-bound cleaned local EXE, not proof of an unmodified release. No original client was executed.',
        'sample/charactersample.chr has four growtype names, three module damage rate values and shorter weapon hit rows. Its deelement/deadlystrike resistance names differ from the current EXE table; no compatibility defaults are implemented.',
        'List indexes are positions in their own vectors, not proven global action identifiers. CHR alone does not establish attack chaining, damage, jumping physics, movement or running behavior.',
        'Weapon numeric fields are retained in original order. Precise gameplay meanings, units and controlling-side consumers require separate evidence before use.',
    ]
    destination.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def main():
    """生成正式记录或在临时目录逐字节核对静态证据。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    destination = ROOT / 'docs/pvf-script/evidence/chr-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory(prefix='chr-evidence-') as folder:
            actual = Path(folder) / destination.name
            produce(actual)
            for suffix in ('.json', '.txt'):
                if actual.with_suffix(suffix).read_bytes() != destination.with_suffix(suffix).read_bytes():
                    raise ValueError('CHR evidence differs')
    else:
        produce(destination)
    print(json.dumps(dict(checked=args.check, ranges=len(RANGES))))


if __name__ == '__main__':
    main()
