"""复核同版本普通装备套装的声明、实例安装、计件、生效、属性和穿脱通知链。"""
import argparse
import hashlib
import json
import struct
from pathlib import Path

from exe_disasm import ROOT, export, load_pe
from npk_img_probe import EXE_HASH


RANGES = {
    'set_members_parser': (0x8DDAEB, 0x8DDB4D),
    'set_ability_parser': (0x8DDB4D, 0x8DDCD2),
    'ability_dispatch': (0x8DC279, 0x8DC2A6),
    'part_definition_parser': (0x8BE7E1, 0x8BE990),
    'instance_set_install': (0x46A2A3, 0x46A853),
    'instance_master_install': (0x46B3B4, 0x46B3CC),
    'instance_ability_update': (0x46BC10, 0x46BF45),
    'set_definition_query': (0x465310, 0x465390),
    'set_master_query': (0x460820, 0x46088A),
    'set_count': (0x465390, 0x4655C2),
    'set_classification': (0x466800, 0x4669CC),
    'set_update': (0x4669D0, 0x466FA7),
    'set_ability_select': (0x46B7D0, 0x46BA8F),
    'set_ability_lookup': (0x47CEC0, 0x47CF82),
    'set_owner_and_flag': (0x4F78E0, 0x4F7927),
    'durability': (0x4F7A10, 0x4F7A3C),
    'wear_slot': (0x4C83C0, 0x4C85A9),
    'remove_slot': (0x4C85B0, 0x4C872D),
    'update_slots': (0x4C6C70, 0x4C6C99),
    'apply_slots': (0x4BFD60, 0x4BFE4F),
    'apply_ability': (0x45B7C0, 0x45C948),
    'add_skill_levels': (0x4E2F70, 0x4E3149),
    'skill_data_dispatch': (0x8D760D, 0x8D7633),
    'skill_data_parser': (0x89C230, 0x89C860),
    'skill_data_mode': (0x89BB00, 0x89BD05),
    'skill_data_set_query': (0x46EC40, 0x46EC82),
    'skill_data_consumers': (0x562220, 0x56251E),
    'skill_data_mode_filter': (0x44A430, 0x44A46C),
    'inventory_notification': (0x412A5D, 0x41306F),
    'wear': (0x4E8500, 0x4E8670),
    'remove': (0x4E8720, 0x4E87E8),
    'condition_declaration': (0x8D35A3, 0x8D5816),
    'condition_record_default': (0x8E4B50, 0x8E4BF0),
    'condition_record_construct': (0x8E4DF0, 0x8E4E36),
    'condition_record_lookup': (0x46ED70, 0x46EDCC),
    'equipment_event_dispatch': (0x46C030, 0x46C267),
    'equipment_conditions': (0x463B20, 0x464D40),
    'equipment_effect_execute': (0x46C270, 0x46EC40),
    'equipment_effect_vtable': (0xD29FCC, 0xD29FD8),
    'aura_effect_declaration': (0x8D4D49, 0x8D4E1F),
    'item_aura_declaration': (0x8D7187, 0x8D75B3),
}


def build(output):
    """只读原映像导出完整分支字节，边界及未完成的附带机制单独记录。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    export(ROOT / 'raw-exe/DNF.exe', list(RANGES.values()), output)
    report = json.loads(output.read_text('utf8'))
    for name, block in zip(RANGES, report['ranges']):
        block['name'] = name
    report['pvf_sha256'] = hashlib.sha256((ROOT / 'dnf-client/Script.pvf').read_bytes()).hexdigest()
    addresses = {struct.unpack_from('<I', raw, offset(0xFEB5BC + i * 4))[0] for i in range(6)}
    for block in report['ranges']:
        if block['name'] not in ('skill_data_parser', 'skill_data_mode', 'skill_data_dispatch'):
            continue
        for instruction in block['instructions']:
            operand = instruction['operands']
            if instruction['mnemonic'] == 'push' and operand.startswith('0x') and int(operand, 16) > 0xD00000:
                addresses.add(int(operand, 16))
    literals = []
    for address in sorted(addresses):
        begin = end = offset(address)
        while raw[end:end + 2] != b'\0\0':
            end += 2
            assert end - begin < 1024
        value = raw[begin:end].decode('utf-16le')
        literals.append(dict(va=hex(address), value=value, sha256=hashlib.sha256(raw[begin:end + 2]).hexdigest()))
    report['skill_data_literals'] = literals
    report['scope'] = '同版本套装声明、安装/拆除、原计件与标志、常驻属性、技能等级及技能资料修正；追加条件记录、事件分派和效果执行的静态区间，不表示条件/对象/联机生命周期已经完成。独立 x86 测试提供词法、对象和容器查询边界。'
    report['conditional_chain'] = {
        'declaration': {'if': '0x8D35A3', 'then': '0x8D412D', 'ability_offset': '0x2BC',
                        'record_stride': 40, 'condition_vector': '0x04', 'effect_vector': '0x14',
                        'if_counter_advance': '0x8D4113', 'then_counter_advance': '0x8D57F9'},
        'equipment_vtable': {'va': '0xD29DFC', 'event': '0x1D0 -> 0x46C030',
                            'conditions': '0x1D4 -> 0x463B20', 'effects': '0x1D8 -> 0x46C270'},
        'set_effect_source': '0x46C2BA..0x46C2E6 checks +148 and uses 465390 -> 47CEC0',
        'effect_dispatch': '0x464914 calls equipment virtual +1D8',
        'validation': 'static instructions only for new ranges; not an isolated execution of complete conditional runtime',
    }
    report['existing_evidence'] = [
        'docs/pvf-script/evidence/equipment-exe.json',
        'docs/pvf-script/evidence/equipment-stats-exe.json',
        'docs/pvf-script/evidence/equipment-parser-exe.json',
        'docs/resources/evidence/item-hover.json',
    ]
    report['pending'] = [
        '46C030 -> 463B20 -> 46C270 的事件实参、全部条件/效果记录、模式和概率单位；新的静态区间尚未形成完整动态验证',
        '持续状态、共享冷却、反向引用、死亡/换装/过图/断开的撤销和恢复',
        '光环筛选、关系、距离、撤销和控制端结算',
        '召唤、被动对象、异常状态和额外命中/伤害的生命周期及联机控制链',
    ]
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf8')


def main():
    """生成证据或逐字节对照既有归档，检查时不改动文档。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    output = ROOT / 'docs/pvf-script/evidence/equipment-sets-exe.json'
    if args.check:
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            rebuilt = Path(directory) / output.name
            build(rebuilt)
            assert rebuilt.read_bytes() == output.read_bytes(), '套装证据与原映像不一致'
    else:
        build(output)


if __name__ == '__main__':
    main()
