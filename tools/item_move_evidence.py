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


# 追加区间只保存原字节摘要，避免重复导出已有穿戴与绘制函数的反汇编。
QUICK_RANGES = {
    'default_keys': (0x44F593, 0x44F5E7),
    'bind_keys': (0x449CC4, 0x449D55),
    'hud_item_rects': (0xA4BEEA, 0xA4BF59),
    'hud_key_draw': (0xA42F90, 0xA430C4),
    'hud_key_draw_call': (0xA54067, 0xA5406C),
    'hud_keys': (0xA50FFF, 0xA510B8),
    'actor_keys': (0x4D11E5, 0x4D122E),
    'use_item': (0x48A720, 0x48A78A),
    'hud_worn': (0xA4608B, 0xA4615C),
    'hud_drop': (0xA4620B, 0xA46478),
    'two_swaps': (0x4887C0, 0x488818),
    'wear_update': (0x4879AC, 0x487B74),
    'cool_time_default': (0x8CAC89, 0x8CACA5),
    'cool_time_parser': (0x8DBAB6, 0x8DBAD9),
    'cool_time_instance': (0x469E8C, 0x469ECD),
    'equipment_vtable': (0xD29DFC, 0xD29EFC),
    'cool_time_start': (0x483F30, 0x483F6C),
    'cool_time_slot': (0x4F7AB0, 0x4F7BBC),
    'cool_time_remaining': (0x48BEC0, 0x48BEFB),
    'cool_time_reset': (0x484DE1, 0x484E49),
    'local_reset': (0x4EC797, 0x4EC7CE),
    'swordman_cool_time': (0x77D3C0, 0x77D442),
    'default_cool_time': (0x5F0CD0, 0x5F0CD3),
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
    for address in (0xE956A0, 0xE95690, 0xE95670, 0xE9565C, 0xD208B4, 0xE95338):
        start = end = offset(address)
        while raw[end:end+2] != b'\0\0':
            end += 2
        literals.append(dict(va=hex(address), value=raw[start:end].decode('utf-16le'),
            sha256=hashlib.sha256(raw[start:end+2]).hexdigest()))
    report['literals'] = literals
    report['quick_items'] = {
        name: dict(start=hex(start), end=hex(end),
                   sha256=hashlib.sha256(raw[offset(start):offset(end)]).hexdigest())
        for name, (start, end) in QUICK_RANGES.items()
    }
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
