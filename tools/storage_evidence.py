"""复核本地版本的个人金库、CNRDStackNumberSet 与 CNEquipmentGravity。"""
import argparse
import csv
import json
from pathlib import Path
from npk_img_probe import filename_key, read_index

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EIP
from booster_evidence import Archive, EXE_HASH, ROOT, digest, load_pe, parse_groups

RANGES = [
    (0x8FA924, 0x8FA943), (0x4A2FC7, 0x4A3000), (0x4A3AB6, 0x4A3B75),
    (0xA6BC30, 0xA6BFD0), (0x992B14, 0x992B58), (0xA26730, 0xA28CEF),
    (0xCFC750, 0xCFC990), (0xA749D0, 0xA75C40), (0x4277D7, 0x427820),
    (0x430A8D, 0x430AD1), (0x488560, 0x488A20), (0x489260, 0x48936E),
    (0x412A5D, 0x413070), (0x44E936, 0x44EA2C), (0x486980, 0x486CAA),
    (0x4C6E10, 0x4C6E5A), (0x597059, 0x59C2C0), (0x5A5560, 0x5A58AD),
    (0xD3E974, 0xD3EB64), (0x43FBB0, 0x43FBE0), (0x45B8FD, 0x45B90B),
]
FILES = ['Pvf/PvfScriptHelpers.cs', 'Handlers/Items/CargoHandlers.cs', 'Handlers/Items/InventoryHandlers.cs',
         'Data/Inventory/CharacterStore.Cargo.cs', 'Data/Inventory/CharacterStore.Inventory.cs',
         'Rules/Items/ItemRewardAndSpecialGrants.cs', 'Rules/Items/CashShopAndPackageRules.cs']


def factory(raw, off):
    """用原装备工厂按普通 EQU 编号分派，进入构造或调用分配器前停止。"""
    vm = Uc(UC_ARCH_X86, UC_MODE_32)
    vm.mem_map(0x597000, 0x8000)
    vm.mem_write(0x597000, raw[off(0x597000):off(0x59F000)])
    vm.mem_map(0x10000, 0x10000)
    vm.reg_write(UC_X86_REG_EBP, 0x18000)
    vm.reg_write(UC_X86_REG_ESP, 0x17000)

    def stop(cpu, pc, size, data):
        """只执行编号的比较、跳转及取表。"""
        if pc == 0x598593 or raw[off(pc)] in (0x68, 0xE8, 0xC3, 0x6A):
            cpu.emu_stop()

    vm.hook_add(UC_HOOK_CODE, stop)
    ids = []
    with (ROOT/'docs/pvf-script/items/files.tsv').open(encoding='utf-8-sig') as stream:
        for row in csv.DictReader(stream, delimiter='\t'):
            if not row['ids'].isdigit() or not row['path'].endswith('.equ') or 'avatar/' in row['path']:
                continue
            key = int(row['ids'])
            vm.reg_write(UC_X86_REG_EAX, key)
            vm.reg_write(UC_X86_REG_ECX, 0)
            vm.emu_start(0x597059, 0x59C29E, count=100)
            if vm.reg_read(UC_X86_REG_EIP) == 0x59C29E:
                ids.append(key)
    assert len(ids) == 20
    return sorted(ids)


def main():
    """比较原地址、当前 PVF、参考服和重打包清单，生成结果不参与运行时分派。"""
    parser = argparse.ArgumentParser()
    parser.add_argument('--server', type=Path)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    exe, _, _, off = load_pe(ROOT/'raw-exe/DNF.exe')
    assert digest(exe) == EXE_HASH
    ptr = off(0xD3E974 + 0x1EC)
    assert int.from_bytes(exe[ptr:ptr+4], 'little') == 0x5A5590
    folder = ROOT/'dnf-client'
    raw = (folder/'Script.pvf').read_bytes()
    pvf = Archive(raw)
    packages = json.loads((folder/'storage-resources.json').read_bytes())['packages']
    audio = json.loads((folder/'storage-audio.json').read_bytes())['packages']
    key = filename_key(ROOT/'raw-exe/DNF.exe')
    for pkg in packages + audio:
        path = folder/(pkg.get('output') or pkg['path'])
        assert digest(path.read_bytes()) == pkg['sha256']
        with path.open('rb') as stream:
            entries = read_index(stream, path.stat().st_size, key)
        assert sorted(r['path'] for r in entries) == sorted(
            r['path'] if isinstance(r, dict) else r for r in pkg['entries'])
    report = dict(exe=EXE_HASH, pvf=digest(raw), npc=digest(pvf.read('npc/storage.npc')),
                  ranges={f'{a:08X}..{b:08X}': digest(exe[off(a):off(b)]) for a, b in RANGES},
                  images={pkg['output']: pkg['sha256'] for pkg in packages},
                  audio={pkg['path']: pkg['sha256'] for pkg in audio},
                  gravity=factory(exe, off), rewards={})
    with (ROOT/'docs/pvf-script/items/boosters.tsv').open(encoding='utf8') as stream:
        for row in csv.DictReader(stream, delimiter='\t'):
            if 7331 <= int(row['编号']) <= 7335:
                assert row['状态'] == '开放'
                report['rewards'][row['编号']] = [c for group in parse_groups(pvf.read(row['路径']))['groups']
                                                   for c in group['choices']]
    assert len(report['rewards']) == 5
    doc = ROOT/'docs/resources/evidence/storage.json'
    if args.server:
        report['Citris60-Server'] = {p: digest((args.server/'src/Citris60.Server'/p).read_bytes()) for p in FILES}
    elif args.check:
        report['Citris60-Server'] = json.loads(doc.read_bytes())['Citris60-Server']
    else:
        parser.error('首次生成请用 --server 指定本地 Citris60-Server')
    if args.check:
        assert report == json.loads(doc.read_bytes())
    else:
        doc.write_text(json.dumps(report, indent=2, ensure_ascii=False)+'\n', encoding='utf8', newline='\n')
    print(report['gravity'])


if __name__ == '__main__':
    main()
