"""复核同版本物品栏、快捷栏移动和公共图标装饰的原指令。"""
import argparse
import hashlib
import json
import tempfile
from pathlib import Path
from exe_disasm import ROOT, export, load_pe
from npk_img_probe import EXE_HASH

RANGES = {
    'inventory_vtable': (0xEACD2C, 0xEACD84),
    'inventory_grid': (0x974920, 0x9749F5),
    'inventory_page': (0x974B10, 0x974B70),
    'inventory_equipment_hit': (0x974C30, 0x974CA6),
    'inventory_right': (0x974D40, 0x974EF0),
    'inventory_drop': (0x975400, 0x975D50),
    'inventory_pick': (0x9763F0, 0x9766E0),
    'hud_pick': (0xA4D8E0, 0xA4DC00),
    'swap_request': (0x488560, 0x488760),
    'wear_request': (0x488A20, 0x488E68),
    'apply_notification': (0x412A5D, 0x41306F),
    'swap_instances': (0x4871B0, 0x487270),
    'wear_instances': (0x487750, 0x4879AC),
    'draw_item': (0x483C40, 0x483D29),
    'draw_icon': (0x483660, 0x48374D),
    'draw_decoration': (0x483750, 0x483807),
    'load_decoration': (0x484AB0, 0x484B72),
    'equipment_attach_parser': (0x8DB719, 0x8DB7B2),
    'stackable_attach_parser': (0x8D8207, 0x8D82A0),
    'equipment_icon_fields': (0x469E16, 0x469E41),
    'stackable_icon_fields': (0x480492, 0x4804C8),
    'instance_sealed': (0x59E1A9, 0x59E1CA),
    'equipment_finish_point_price': (0x8DC19E, 0x8DC1CE),
    'stackable_finish_point_price': (0x8D8B6D, 0x8D8B9D),
    'icon_mark': (0x483E10, 0x483EEA),
    'seal_confirmation': (0x9A9C00, 0x9A9EEB),
}


def build(output):
    """只读固定映像，保存原地址、字节哈希及验证边界。"""
    export(ROOT / 'raw-exe/DNF.exe', list(RANGES.values()), output)
    report = json.loads(output.read_bytes())
    assert report['exe_sha256'] == EXE_HASH
    for name, block in zip(RANGES, report['ranges']):
        block['name'] = name
    report['pvf_sha256'] = hashlib.sha256((ROOT / 'dnf-client/Script.pvf').read_bytes()).hexdigest()
    report['scope'] = '同版本物品拾取、格子命中、换位、普通装备及装扮穿脱、图标装饰；服务器实现由项目独立校验，不声称恢复官方服务端。'
    report['decoration'] = {'attach': {'[free]': 0, '[trade]': 1, '[trade delete]': 2, '[sealing]': 3},
        'priority': ['type 3 and sealed: Base 119, Base 118 additive at +1,+1',
                     'finish point price != 0: Item/AttachIcon 2',
                     'attach 1 or 3: Item/AttachIcon 0', 'attach 2: Item/AttachIcon 1', 'icon mark'],
        'rarity_is_not_a_border_selector': True}
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    literals = []
    for address in (0xE956A0, 0xE95690, 0xE95670, 0xE9565C, 0xD208B4):
        start = end = offset(address)
        while raw[end:end+2] != b'\0\0':
            end += 2
        literals.append(dict(va=hex(address), value=raw[start:end].decode('utf-16le'),
            sha256=hashlib.sha256(raw[start:end+2]).hexdigest()))
    report['literals'] = literals
    report['existing_evidence'] = ['docs/resources/item-drag.md', 'docs/resources/inventory-grant.md',
                                   'docs/pvf-script/equipment-sets.md']
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf8')


def main():
    """生成证据或在临时目录重建并比较，检查模式不改文档。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    output = ROOT / 'docs/resources/evidence/item-move-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as root:
            generated = Path(root) / output.name
            build(generated)
            assert output.read_bytes() == generated.read_bytes()
    else:
        build(output)


if __name__ == '__main__':
    main()
