"""为默认武器、装备常驻数值和战斗消费者建立可复查的固定版本索引。"""
import hashlib
import json
import sys
from exe_disasm import ROOT, load_pe
from npk_img_probe import EXE_HASH

sys.path.insert(0, str(ROOT / 'tests'))
from reference_equipment_stats_exe import OriginalEquipment
from reference_pvf import Archive


def evidence():
    """按 VA 左闭右开区间摘要映像并对每个职业执行空武器槽查询。"""
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('DNF.exe version mismatch')
    ranges = {}
    for label, start, end in [
        ('default', 0x4DABF0, 0x4DADFE), ('appearance', 0x4B1490, 0x4B1551),
        ('create', 0x4DEBA0, 0x4DECA1), ('durability', 0x4F7A10, 0x4F7A3C),
        ('fallback', 0x46B7D0, 0x46B858), ('instance', 0x46BC10, 0x46BF33),
        ('parameters', 0x45AFD0, 0x45B260), ('grade', 0x8DB65D, 0x8DB680),
        ('upgrade', 0x469016, 0x4693EA), ('upgrade_table', 0x8B54E0, 0x8B6200),
        ('upgrade_rate', 0x8B3660, 0x8B3908), ('weapon_rate', 0x908497, 0x908520),
        ('amplify_tables', 0x485470, 0x485522), ('amplify_options', 0x8B8693, 0x8B8930),
        ('amplify', 0x45FDF0, 0x45FF98), ('amplify_apply', 0x46BADE, 0x46BBED),
        ('bonuses', 0x45B7C0, 0x45C948), ('stuck', 0x463902, 0x463914),
        ('stuck_on_attack', 0x45F34F, 0x45F383), ('panel', 0x4BCCC0, 0x4BCE18),
        ('anti_evil', 0x493700, 0x493755), ('display', 0xA07D33, 0xA07F60), ('dispatch', 0x4FD500, 0x4FD5C6),
        ('element', 0x4FF120, 0x4FF159), ('rigidity', 0x46FD20, 0x46FD53),
        ('hit', 0x4C1FEF, 0x4C2086),
    ]:
        code = raw[offset(start):offset(end-1)+1]
        ranges[label] = [hex(start), hex(end), hashlib.sha256(code).hexdigest()]
    archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
    native = OriginalEquipment(archive)
    weapons = [native.call(0x4DABF0, [job, 9]) for job in range(6)]
    paths = ['etc/upgrade.etc', 'etc/amplifyupgrade.etc', 'etc/amplifyitem.etc',
             'equipment/equipment.lst'] + [native.paths[i] for i in weapons]
    return dict(exe_sha256=EXE_HASH, image_base=hex(base), ranges=ranges,
                default_weapons=weapons, scripts={path: hashlib.sha256(archive.read(path)).hexdigest()
                                                 for path in paths})


if __name__ == '__main__':
    output = ROOT / 'docs/pvf-script/evidence/equipment-stats-exe.json'
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(evidence(), indent=2)+'\n', encoding='utf8', newline='\n')
