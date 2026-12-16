"""核对 EQU 所需技能、角色穿戴判断和物品说明的原指令及已注册脚本。"""
import argparse
import hashlib
import json
import struct
import sys
import tempfile
from pathlib import Path

from exe_disasm import ROOT, export, load_pe
from item_script_research import lex, registry
from npk_img_probe import EXE_HASH

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from test_pvf import decode

RANGES = {
    'equipment_init_call': (0x8DB36A, 0x8DB374),
    'equipment_defaults': (0x8CAB10, 0x8CACA0),
    'usable_job': (0x8DB934, 0x8DB9A5),
    'minimum_level_control_index_required_skill': (0x8DBA41, 0x8DBAB3),
    'instance_job_level': (0x469E70, 0x469E8C),
    'instance_required_skill': (0x46A20D, 0x46A24F),
    'item_data': (0x48BE20, 0x48BE24),
    'equipment_data': (0x4F7890, 0x4F7897),
    'inventory_row': (0x427860, 0x427A04),
    'inventory_update': (0x427AD0, 0x427B84),
    'update_existing_equipment': (0x427E92, 0x427EF6),
    'userinfo_equipment': (0x423FB3, 0x42414B),
    'factory_equipment': (0x59DEF0, 0x59DF94),
    'equipment_ctor': (0x59E65E, 0x59E678),
    'equipment_lookup': (0x46EC90, 0x46ED08),
    'install_arguments': (0x46B411, 0x46B44E),
    'enhancement_arguments': (0x45B1C4, 0x45B253),
    'instance_update': (0x46BF03, 0x46BF33),
    'copy_arguments': (0x410270, 0x4102D0),
    'instance_arguments': (0x4F78C0, 0x4F78C7),
    'enhance_type': (0x45ACB0, 0x45ACDD),
    'unpurified': (0x45E2B0, 0x45E2E4),
    'wear_before_seal': (0x488B3F, 0x488BED),
    'actor_can_wear': (0x4C73F0, 0x4C767C),
    'actor_skill': (0x4F26A0, 0x4F27BB),
    'skill_index': (0x4F2F00, 0x4F2F45),
    'skill_level': (0x4044A0, 0x4044B6),
    'minimum_level': (0x484490, 0x4844BE),
    'level_adjustment': (0x4841F0, 0x484286),
    'item_info_job': (0x9CBDA8, 0x9CBDE3),
    'item_info_required_skill': (0x9CC033, 0x9CC16B),
    'item_info_after_base': (0x9CC16B, 0x9CC204),
    'item_info_amplification': (0x9C9E50, 0x9CA044),
    'local_skill': (0x5612A0, 0x561315),
}


def requirements(archive):
    """由注册表和独立词法器读取根标签，保留原编号、职业、等级、行号及正文摘要。"""
    rows = []
    for entry in registry(archive, 'equipment/equipment.lst'):
        raw = archive.read(entry['path'])
        if b'[required skill]' not in raw.lower():
            continue
        tokens, _, diagnostics = lex(decode(raw)[1])
        assert not diagnostics, entry
        closing = {t['value'][2:-1].lower() for t in tokens
                   if t['kind'] == 'tag' and t['value'].startswith('[/')}
        scope, fields = [], {}
        for i, token in enumerate(tokens):
            if token['kind'] != 'tag':
                continue
            tag = token['value'].lower()
            if tag.startswith('[/'):
                assert scope.pop() == tag[2:-1], entry
                continue
            if not scope:
                if tag == '[required skill]':
                    assert tag not in fields and tokens[i + 1]['kind'] == 'atom', entry
                    line = token['line']
                if tag in ('[required skill]', '[equipment type]', '[minimum level]', '[usable job]'):
                    fields[tag] = tokens[i + 1]['value'].strip('`')
            if tag[1:-1] in closing:
                scope.append(tag[1:-1])
        if '[required skill]' in fields:
            rows.append(dict(id=entry['id'], path=entry['path'], line=line,
                             job=fields['[usable job]'], type=fields['[equipment type]'],
                             minimum=int(fields.get('[minimum level]', 0)),
                             skill=int(fields['[required skill]']), sha256=hashlib.sha256(raw).hexdigest()))
    return rows


def build(output):
    """只读固定版本映像和 PVF，关联既有穿脱、技能等级和通知证据。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(exe)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    export(exe, list(RANGES.values()), output)
    report = json.loads(output.read_bytes())
    for name, block in zip(RANGES, report['ranges'], strict=True):
        block['name'] = name
    tables = (0xDF087C, 0xDF1044, 0xDF1844, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C)
    report['methods'] = {
        hex(table): {hex(slot): hex(struct.unpack_from('<I', raw, offset(table + slot))[0])
                     for slot in slots}
        for table, slots in [(0xD29DFC, (0x18, 0xF8, 0x108, 0x10C))] + [(v, (0x45C, 0x6A0)) for v in tables]
    }
    pvf = ROOT / 'dnf-client/Script.pvf'
    archive = Archive.open(pvf)
    report['pvf_sha256'] = hashlib.sha256(pvf.read_bytes()).hexdigest()
    report['equipment'] = requirements(archive)
    language = (ROOT / 'dnf-client/native/ui-numbered-zh.str').read_bytes()
    report['language_sha256'] = hashlib.sha256(language).hexdigest()
    keys = {str(i) for i in (0x41D, 0x4AC1, *range(0x5339, 0x533E))}
    report['strings'] = {key: text for line in language.decode('gbk').splitlines()
                         for key, _, text in [line.partition('>')] if key in keys}
    assert report['strings'].keys() == keys
    fmt = offset(0xEB4CFC)
    report['EB4CFC'] = raw[fmt:fmt+16].decode('utf-16-le').split('\0')[0]
    report['scope'] = '普通装备本机穿戴的职业、所需技能和无特殊修正的等级检查，未净化状态与原消息窗，以及所需技能、异界气息和增幅说明。'
    report['chain'] = [
        '8CAC9A / 8DBAAB -> declaration +5C -> 46A21B -> instance +138 = +F8() +14',
        '488B58 -> +45C -> 4C73F0: local actor +6A0 -> 4F26A0 -> 4044A0(1), before seal and command 19',
        '4278F7 / 427B5B / 42400B -> enhance_type -> 45B1D6 -> 46BF0D -> 4102B0 -> instance +710',
        '488B64 -> 45E2B0 compares +10C() +28 with 128 -> 4AC1 -> 951100(43) before 488B99 seal',
        '9CBDA8 job flags -> 9CC082 local skill or 9CC0F4 first eligible job -> 9CC109 effective level -> 041D',
        '9CC1FF -> 9C9E50 -> 45ACB0: 128 -> 5339, 1..4 -> 45FDF0 -> EB4CFC(5339 + option, value)',
    ]
    report['existing_evidence'] = ['docs/resources/item-drag.md', 'docs/resources/avatar-skill-level.md',
                                   'docs/pvf-script/evidence/equipment-exe.json', 'docs/pvf-script/equipment-stats.md',
                                   'docs/resources/evidence/item-move-exe.json', 'docs/resources/message-dialog.md']
    report['pending'] = ['特殊等级修正的来源、控制指数、宠物和其他模式未接入。', '没有官方服务端实现可供核实。']
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf8')


def main():
    """生成证据，或在临时目录重建后逐字节核查两个文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    output = ROOT / 'docs/pvf-script/evidence/equipment-wear-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as directory:
            candidate = Path(directory) / output.name
            build(candidate)
            for suffix in ('.json', '.txt'):
                assert candidate.with_suffix(suffix).read_bytes() == output.with_suffix(suffix).read_bytes()
    else:
        build(output)


if __name__ == '__main__':
    main()
