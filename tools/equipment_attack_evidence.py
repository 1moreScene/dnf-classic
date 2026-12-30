"""重建同版本装备元素与命中修正的解析、攻击安装、命中及控制端消费证据。"""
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
from reference_pvf import Archive
from test_pvf import decode

RANGES = {
    'element_parser': (0x8D61F6, 0x8D6235),
    'shared_element_enum': (0x899A30, 0x899A9A),
    'instance_element_copy': (0x47BE6A, 0x47BE82),
    'character_attack_install': (0x4DECC0, 0x4DEE8C),
    'equipment_slots_install': (0x4BEBD0, 0x4BEC2A),
    'attack_copy_and_history_reset': (0x4FD250, 0x4FD28C),
    'equipment_attack_sources': (0x46B550, 0x46B7B8),
    'equipment_attack_consumer': (0x463730, 0x463A29),
    'element_set_insert': (0x477040, 0x4770A7),
    'float_add': (0x46F370, 0x46F404),
    'damage_elements': (0x9373F0, 0x9374C0),
    'attack_stuck_read': (0x4FAFC2, 0x4FAFEB),
}


def equipment_elements(archive):
    """独立词法审计注册 EQU，保存元素声明的作用域、职业、部位和正文哈希。"""
    result = []
    for row in registry(archive, 'equipment/equipment.lst'):
        raw = archive.read(row['path'])
        if b'[elemental property]' not in raw.lower():
            continue
        _, text = decode(raw)
        tokens, _, diagnostics = lex(text)
        assert not diagnostics, row['path']
        fields, scope = {}, []
        closed = {token['value'][2:-1].lower() for token in tokens
                  if token['kind'] == 'tag' and token['value'].startswith('[/')}
        elements = []
        for index, token in enumerate(tokens):
            if token['kind'] != 'tag':
                continue
            tag = token['value'].lower()
            if tag.startswith('[/'):
                assert scope and scope.pop() == tag[2:-1], (row['path'], tag)
                continue
            values = []
            for value in tokens[index + 1:]:
                if value['kind'] == 'tag':
                    break
                values.append(value['value'])
            if not scope:
                fields[tag] = values
            if tag == '[elemental property]':
                elements.append(dict(line=token['line'], scope=scope.copy(), values=values))
            if tag[1:-1] in closed:
                scope.append(tag[1:-1])
        result.append(dict(id=row['id'], path=row['path'], sha256=hashlib.sha256(raw).hexdigest(),
                           equipment_type=fields['[equipment type]'][0][1:-1],
                           jobs=[value[1:-1] for value in fields['[usable job]']],
                           elements=elements))
    return result


def build(output, pvf=ROOT / 'dnf-client/Script.pvf'):
    """原始映像只读，导出固定 VA 区间，并链接已经完成的伤害、HP 与通知证据。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, _ = load_pe(exe)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    export(exe, list(RANGES.values()), output)
    report = json.loads(output.read_text('utf8'))
    for name, block in zip(RANGES, report['ranges']):
        block['name'] = name
    archive = Archive.open(pvf)
    report['pvf_sha256'] = hashlib.sha256(pvf.read_bytes()).hexdigest()
    report['equipment'] = equipment_elements(archive)
    report['scope'] = 'EQU 根/套装公共能力中的元素与 stuck，到本体 ATK 安装和既有命中、伤害、HP 控制端消费者。条件赋予元素见 equipment-effects-exe.json。'
    report['chain'] = {
        'parser': '8D622A -> ability +200; 899A30 returns fire/water/dark/light = 0/1/2/3, all other strings = 4',
        'install': '4DECC0 fills CHR defaults before 4BEBD0 -> 4FD250; then 23 equipment slots -> virtual +B8 = 46B550',
        'sources': '46B550: damaged item delegates to default item; own +170, enabled exact set key, avatar sockets and enchant lookup',
        'elements': '463736 requires slot 9; 463752 reads ATK +1C; 463765 skips 4; 477040 inserts into ATK +3C tree',
        'stuck': '463902 outside weapon gates -> 46F370 adds each source +2FC to ATK +108 with f32 writeback',
        'damage': '4FD500 subtracts elemental reinforcement from resistance; 9373F0 chooses greatest enabled-element damage, then existing HP control path',
        'lifecycle': 'each attack copies ATK anew and clears history; subsequent attacks use latest worn snapshot, existing independent object ATK is not rewritten',
        'network': 'existing MOVE_ITEMSPACE/USERINFO1 updates equipment; existing hit notification carries identities/contact/stuck/seed, no element field; existing control endpoint calculates HP',
    }
    report['existing_evidence'] = [
        'docs/pvf-script/evidence/equipment-stats-exe.json',
        'docs/pvf-script/evidence/equipment-sets-exe.json',
        'docs/resources/character-damage.md',
        'docs/resources/hit-feedback.md',
        'docs/resources/item-drag.md',
    ]
    report['pending'] = [
        '属性异常、附魔编号绑定及被动对象属性继承仍未完成。'
        '动态夹具运行原 ATK 枚举、完整 463730 和元素树；原完整客户端和远端对等网络会话未在本测试中启动。',
        'Citris60-Server 是用户提供的第三方参照，不能据其推断官方服务器内部策略。',
    ]
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf8')


def main():
    """临时重建后逐字节比较，检查模式不改动归档证据。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    destination = ROOT / 'docs/pvf-script/evidence/equipment-attack-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as directory:
            candidate = Path(directory) / destination.name
            build(candidate)
            current = json.loads(candidate.read_bytes())
            if current['pvf_sha256'] != json.loads(destination.read_bytes())['pvf_sha256']:
                # 工作包还承载其他系统的修改。逐项比对本次装备资料，并用同版原包重建完整字节证据。
                from version_manifest import load_sources
                build(candidate, load_sources()['client'] / 'Script.pvf')
                original = json.loads(candidate.read_bytes())
                assert current == dict(original, pvf_sha256=current['pvf_sha256']), '项目装备元素或 EXE 区间已变化'
            for suffix in ('.json', '.txt'):
                assert candidate.with_suffix(suffix).read_bytes() == destination.with_suffix(suffix).read_bytes()
    else:
        build(destination)


if __name__ == '__main__':
    main()
