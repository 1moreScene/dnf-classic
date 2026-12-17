"""逐组核对 Citris-60 礼包、负重、命令和本机完整参考服，输出可复查的禁用清单。"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess

from consumable_research import Archive, ROOT, REGISTRIES, declarations, decode, digest, lex, load_pe, load_sources, registry
from ui_resources import EXE_HASH

RANGES = [
    (0x8D5FA4, 0x8D5FDA), (0x991360, 0x9913E8), (0xD29E28, 0xD29E2C), (0xD20D38, 0xD20D3C),
    (0x8D8B9E, 0x8D8BCA), (0x8D8FF3, 0x8D91BC), (0x8CFC30, 0x8CFD2E),
    (0x59DFB0, 0x59E090), (0x595280, 0x5952D6), (0xD37704, 0xD377CC),
    (0x48A400, 0x48A711), (0x4C73F0, 0x4C767C), (0x47D840, 0x47D9BC),
    (0x58A490, 0x58A5CF), (0x486370, 0x486422), (0x41D9F6, 0x41DB7D),
    (0x992577, 0x9925A1), (0x996420, 0x9964BE), (0x9D1260, 0x9D1F35),
    (0x44E936, 0x44EA2C), (0x8D82EF, 0x8D831E), (0x8DB801, 0x8DB830),
    (0x48BF10, 0x48BF2F), (0x486980, 0x486D18), (0xA6C8A0, 0xA6CA53),
    (0x4C6E10, 0x4C6E5A), (0x4DEB40, 0x4DEB94), (0x4E85B3, 0x4E85CA),
    (0x4E87D0, 0x4E87F5), (0x486D70, 0x486E62), (0x487400, 0x487445),
    (0x975D50, 0x975E49), (0x977653, 0x97774F), (0x9716B9, 0x971736),
    (0x972155, 0x972240), (0xD161C0, 0xD161C4), (0xD35BE8, 0xD35C18),
]
FILES = ['Proto/PacketIds.cs', 'Handlers/Items/BoosterHandlers.cs',
         'Rules/Items/CashShopAndPackageRules.cs', 'Rules/Items/ItemRewardAndSpecialGrants.cs',
         'Rules/Items/CreaturePremiumAndMiscRules.cs', 'Data/Inventory/CharacterStore.Trade.cs']


def parse_groups(raw):
    """按物品原始标签流独立恢复重复组，核对每条累计权重和数量。"""
    tokens, _, errors = lex(decode(raw)[1])
    assert not errors
    values = [t['value'] for t in tokens]
    if '[/booster info]' not in values:
        return None
    pos = values.index('[booster info]') + 1
    groups = []
    while values[pos] != '[/booster info]':
        tag = values[pos]
        end = values.index('[/' + tag[1:], pos)
        draws, *rows = map(int, values[pos+1:end])
        width = 5 if tag in ('[avatar]', '[special avatar]') else 3
        if width == 3 and len(rows) % 3 == 2:
            rows.append(1)
        assert len(rows) % width == 0
        total, choices = 0, []
        for i in range(0, len(rows), width):
            item, weight, count, *avatar = rows[i:i+width]
            total += weight
            choices.append(dict(item=item, cumulative=total, count=count, avatar=avatar or None))
        groups.append(dict(tag=tag, draws=draws, total=total, choices=choices))
        pos = end+1
    material = declarations(raw).get('[need material]')
    return dict(groups=groups, need_material=list(map(int, material)) if material else None)


def main():
    """固定版本哈希及回复跳表，读取原始和项目 PVF，清单仅用于审计。"""
    parser = argparse.ArgumentParser()
    parser.add_argument('--server', type=Path)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--assets', action='store_true')
    parser.add_argument('--probe', type=Path, default=ROOT/'target/debug/examples/booster_catalog')
    args = parser.parse_args()
    source = load_sources()['client']
    exe, _, _, off = load_pe(ROOT/'raw-exe/DNF.exe')
    assert digest(exe) == EXE_HASH
    reply = off(0x41FFF0+4*exe[off(0x4202B8+169)])
    assert int.from_bytes(exe[reply:reply+4], 'little') == 0x41D9F6
    path = ROOT/'dnf-client/Script.pvf'
    raw = path.read_bytes()
    original = Archive((source/'Script.pvf').read_bytes())
    archive = Archive(raw)
    assert registry(archive, REGISTRIES['stk']) == registry(original, REGISTRIES['stk'])
    table = (ROOT/'dnf-client/Strings/stackable.txt').read_bytes()
    assert table == (source/'Strings/stackable.txt').read_bytes()
    names = dict(re.findall(r'(?m)^(\w+)>([^\r\n]*)', table.decode('gbk')))
    cmd = subprocess.check_output([args.probe, path], cwd=ROOT)
    rust = {i: (reason, groups) for i, reason, groups in map(json.loads, cmd.splitlines())}
    rows = ['编号\t中文名\t类型\t状态\t首个阻断原因\t组数\t抽取次数\t路径\t正文 SHA-256']
    counts = Counter()
    differences = {}
    for entry in registry(archive, REGISTRIES['stk']):
        data = archive.read(entry['path'])
        fields = declarations(data)
        kind = fields['[stackable type]'][0]
        if kind not in ('[booster]', '[booster random]'):
            continue
        other = original.read(entry['path'])
        if data != other:
            differences[entry['path']] = dict(source=digest(other), project=digest(data),
                changes=[[a['item'], b['item']] for ga, gb in zip(parse_groups(other)['groups'], parse_groups(data)['groups'], strict=True)
                         for a, b in zip(ga['choices'], gb['choices'], strict=True) if a != b])
        i = entry['id']
        reason, info = rust.pop(i)
        assert info == parse_groups(data), i
        groups = info['groups'] if info else []
        status = '禁用' if reason else '开放'
        counts[status] += 1
        key = fields['[name]'][0]
        name = names.get(key[5:-1], key)
        rows.append('\t'.join(map(str, (i, name, kind, status, reason or '', len(groups),
                                      sum(g['draws'] for g in groups), entry['path'], digest(data)))))
    assert not rust
    doc = ROOT/'docs/resources/evidence/booster.json'
    report = dict(exe=EXE_HASH, source_pvf=digest((source/'Script.pvf').read_bytes()), pvf=digest(raw), strings=digest(table), counts=counts, differences=differences,
                  ranges={f'{a:08X}..{b:08X}': digest(exe[off(a):off(b)]) for a, b in RANGES})
    if args.server:
        report['Citris60-Server'] = {p: digest((args.server/'src/Citris60.Server'/p).read_bytes()) for p in FILES}
    elif args.check:
        report['Citris60-Server'] = json.loads(doc.read_bytes())['Citris60-Server']
    else:
        parser.error('生成证据需要 --server 指向完整参考服')
    for dest, content in [(doc, json.dumps(report, indent=2, ensure_ascii=False)+'\n'),
                          (ROOT/'docs/pvf-script/items/boosters.tsv', '\n'.join(rows)+'\n')]:
        if args.check:
            assert dest.read_text('utf8') == content, dest
        else:
            dest.write_text(content, encoding='utf8', newline='\n')
    if args.assets:
        from audio_resources import build
        build(source, ROOT/'dnf-client', args.check, breakables={'GIFT_OPEN'}, breakable_group='booster')
    print(counts)


if __name__ == '__main__':
    main()
