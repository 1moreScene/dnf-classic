"""复核同版本元素属性强化与抗性的声明、品质、来源安装、面板、伤害及 HP 通知边界。"""
import argparse
import hashlib
import json
import sys
import tempfile
from pathlib import Path

from exe_disasm import ROOT, export, load_pe
from item_script_research import lex, registry
from npk_img_probe import EXE_HASH

sys.path.insert(0, str(ROOT / 'tests'))
from reference_elemental_attributes_exe import FIELDS
from reference_pvf import Archive
from test_pvf import decode

TAGS = list(FIELDS)
RANGES = {
    'resistance_parser': (0x8D5ACA, 0x8D5BD8),
    'reinforcement_parser': (0x8D7C04, 0x8D7CDC),
    'equipment_instance_update': (0x46BC10, 0x46BF45),
    'instance_stat_random_variation': (0x45B5B0, 0x45B6BF),
    'equipment_sources': (0x46B7D0, 0x46BBF0),
    'resistance_install': (0x45B969, 0x45BA8D),
    'reinforcement_install': (0x45C357, 0x45C545),
    'integer_add': (0xBD3B00, 0xBD3B73),
    'reinforcement_getter': (0x4FF120, 0x4FF159),
    'damage_constructor': (0x459A50, 0x459C21),
    'element_dispatch': (0x4FD4BA, 0x4FD5CC),
    'element_damage': (0x9373F0, 0x9374C0),
    'direct_hit_hp_and_clear': (0x4C1D43, 0x4C1DBE),
}


def fields(text):
    """按实际结束标记记录包含区间，未闭合的条件效果技能行不会污染外层作用域。"""
    tokens, _, diagnostics = lex(text)
    assert not diagnostics
    starts, spans, result = {}, [], []
    for index, token in enumerate(tokens):
        if token['kind'] != 'tag':
            continue
        tag = token['value'].lower()
        if tag.startswith('[/'):
            begin = starts.pop('[' + tag[2:])
            spans.append((begin, index, '[' + tag[2:]))
            starts = {name: value for name, value in starts.items() if value < begin}
        else:
            starts[tag] = index
            values = []
            for value in tokens[index + 1:]:
                if value['kind'] == 'tag':
                    break
                values.append(value['value'][1:-1] if value['kind'] == 'quoted' else value['value'])
            result.append(dict(index=index, tag=tag, line=token['line'], values=values))
    for record in result:
        record['scope'] = [tag for start, end, tag in sorted(spans) if start < record['index'] < end]
        del record['index']
    return result


def audit(archive):
    """保留每份相关注册 EQU/STK 的哈希及九种字段，声明存在不等于条件效果已经执行。"""
    result = []
    for family, path in [('equ', 'equipment/equipment.lst'), ('stk', 'stackable/stackable.lst')]:
        for row in registry(archive, path):
            raw = archive.read(row['path'])
            if not any(tag.encode() in raw.lower() for tag in TAGS):
                continue
            records = fields(decode(raw)[1])
            relevant = [record for record in records if record['tag'] in TAGS]
            if not relevant:
                continue
            root = {record['tag']: record['values'] for record in records if not record['scope']}
            result.append(dict(id=row['id'], path=row['path'], family=family,
                               sha256=hashlib.sha256(raw).hexdigest(),
                               equipment_type=root.get('[equipment type]', [None])[0],
                               jobs=root.get('[usable job]', []), fields=relevant))
    return result


def build(output):
    """只读原映像与固定归档，生成原 VA、字节摘要、参数偏移及明确的证据范围。"""
    source = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, _ = load_pe(source)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    export(source, list(RANGES.values()), output)
    report = json.loads(output.read_text('utf8'))
    for name, block in zip(RANGES, report['ranges']):
        block['name'] = name
    pvf = ROOT / 'dnf-client/Script.pvf'
    archive = Archive.open(pvf)
    report['pvf_sha256'] = hashlib.sha256(pvf.read_bytes()).hexdigest()
    report['fields'] = {tag: dict(parser=hex(start), offset=hex(offset), reader='0x899580') for tag, (start, offset) in FIELDS.items()}
    report['scripts'] = audit(archive)
    server_paths = [
        'references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs',
        'references/Citris60-Server/src/Citris60.Server/Handlers/PartyPvp/PeerNetworkHandlers.cs',
        'references/Citris60-Server/src/Citris60.Server/Handlers/Dungeon/CombatHandler.cs',
    ]
    report['reference_server_sources'] = [dict(path=path, sha256=hashlib.sha256((ROOT / path).read_bytes()).hexdigest()) for path in server_paths]
    report['scope'] = '九种元素数值的原读取、实例品质、共享整数安装、最终 getter、ATK 筛选封送、元素伤害和既有控制端 HP/通知边界；不包含条件状态施加、普通附魔编号绑定及尚未实现对象的属性所有权。'
    report['chain'] = {
        'order': 'fire/water/dark/light; personal panel uses fire/water/light/dark',
        'parser': '899580 -> resistance +E0..F8, all +100; reinforcement +37C..394',
        'integer_install': '45B969 adds each resistance and all +100; 45C357 adds each reinforcement into +A8..C0; both preserve i32 wrapping before f32 getter',
        'getter': '4FF120: integer -> f32, multiplied by protected f32 +C8..E0, CRT truncate; resistance uses +68..80 and +88..A0',
        'dispatch': '459A50 zeroes resistance lanes; 4FD500 reads target resistance only for enabled ATK elements; 4FD548 queries owner reinforcement independently of element flag or weapon damage apply',
        'consumer': '9373F0 uses PVF elemental base and the greatest enabled-element result; reinforcement does not install an ATK element',
        'hp': 'existing controlled receive path requests HP; 4C1D7C clears +1E78 after ordinary direct hit, so ordinary nonfatal hit does not invent a delayed HP packet; fatal request sends existing 0x0C before assignment',
        'network': 'existing USERINFO1 equipment snapshot and 0x13 hit data; existing 0x0C body is 12 bytes; remote HP assignment does not return a request',
    }
    report['existing_evidence'] = [
        'docs/pvf-script/evidence/equipment-parser-exe.json',
        'docs/pvf-script/evidence/equipment-stats-exe.json',
        'docs/pvf-script/evidence/equipment-sets-exe.json',
        'docs/pvf-script/evidence/equipment-attack-exe.json',
        'docs/resources/evidence/item-hover.json',
        'docs/resources/character-hit-receive.md',
        'docs/resources/character-regeneration.md',
    ]
    report['pending'] = [
        '条件效果、光环和异常状态尚未提供运行时元素数值来源；未把保留声明当常驻能力。',
        '普通附魔编号的实例查表/持久化、尚未实现对象的创建及属性所有权仍须各自闭合。',
        '本测试不运行原完整客户端或远端实机对战，不宣称官方服务器策略已恢复。',
        'Citris60-Server 是用户提供的第三方参考；中继转发保留既有正文，不能据此推断官方元素伤害公式。',
    ]
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf8')


def main():
    """检查模式在临时目录重建，逐字节核对 JSON 和指令正文，不覆盖原证据。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    destination = ROOT / 'docs/pvf-script/evidence/elemental-attributes-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as directory:
            candidate = Path(directory) / destination.name
            build(candidate)
            for suffix in ('.json', '.txt'):
                assert candidate.with_suffix(suffix).read_bytes() == destination.with_suffix(suffix).read_bytes()
    else:
        build(destination)


if __name__ == '__main__':
    main()
