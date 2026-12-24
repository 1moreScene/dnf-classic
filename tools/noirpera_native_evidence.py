"""从固定 EXE 工厂、RTTI 和完整虚表差异核查诺伊佩拉的原生条件成员。"""
import hashlib
import json
import sys
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tools'), str(ROOT / 'tests')]
from monster_reaction_evidence import Constructors
from test_monster_slot_evidence import dispatch
from reference_pvf import Archive
from audit_death_actions import registry
from unicorn.x86_const import UC_X86_REG_ESP
from reference_cosmofiend_exe import aura_relations, darksteel_frames, resource_paths, cosmofiend_feedback, vapor_armor, auxo_root, poison_bug_ticks, monster_flower_frames, monster_flower_levels, object_update_order, cosmofiend_regeneration
from passive_lifecycle_evidence import registered_constructors
import reference_sunken_exe
import reference_aim_exe
import reference_azuriness_exe
import reference_vapor_exe
import reference_overgrowth_exe
import reference_ghoul_goliath_exe

MONSTERS = (409, 413, 1006, 1050, 1051, 1052, 1053, 610, 905, 1060, 1061)
PASSIVES = (30022, 30495, 30496, 30497, 30498, 30499, 30500, 30501, 30502,
            30503, 30505, 30506, 30513, 30514, 30515, 30516, 30520, 30521,
            30522, 30525, 30527, 40008, 48037)
BASE_TABLE = 0xDF41B4


def appendage_profiles(machine, pvf):
    """沿已定位的构造与附加虚表补齐独立更新、进入、离开和特殊回调的证据入口。"""
    monsters = registry(pvf, 'monster')
    objects = registry(pvf, 'passiveobject')
    rows = {}
    for constructor, table, owners in (
        (0x5E4930, 0xD4B174, [monsters[1050], monsters[1051], monsters[1052], monsters[1053]]),
        (0x5E6DA0, 0xD4BB44, [monsters[1050]]),
        (0x5E6860, 0xD4BA24, [monsters[1050]]),
        (0x4776F0, 0xD2028C, [monsters[1050]]),
        (0x5E5770, 0xD4B4CC, [monsters[1051], monsters[1052]]),
        (0x872AB0, 0xE7DA44, [monsters[1050]]),
        (0x6C6DF0, 0xDCB9B4, [objects[30502]]),
        (0x4729C0, 0xD1FF8C, [monsters[1051]]),
    ):
        name_at = machine.read(machine.read(table - 4) + 12) + 8
        name = bytes(machine.cpu.mem_read(name_at, 160)).split(b'\0')[0].decode('ascii')
        methods = {f'{o:X}': f'{machine.read(table + o):X}' for o in range(0, 0x98, 4)
                   if machine.read(table + o) != machine.read(0xD1FDAC + o)}
        interfaces = {}
        for _, op, args in machine.code(constructor):
            if op == 'mov' and (match := re.fullmatch(r'dword ptr \[esi \+ (0x[0-9a-f]+)\], (0x[0-9a-f]+)', args)):
                offset, candidate = (int(v, 16) for v in match.groups())
                if 0xD00000 <= candidate < 0x1000000:
                    interfaces[f'{offset:X}'] = {'vtable': f'{candidate:X}',
                        'methods': {f'{slot:X}': f'{machine.read(candidate + slot):X}' for slot in range(0, 0x24, 4)}}
        rows[name] = {'owners': owners, 'constructor': f'{constructor:X}', 'vtable': f'{table:X}',
                      'overrides': methods, 'interfaces': interfaces}
    return rows


def passive_profiles(machine, pvf, indices):
    """从实际被动对象工厂取构造器，再按原 RTTI 和虚表登记派生方法，不用文件名推测类。"""
    constructors = registered_constructors()
    selected = {i: key for key, ids in constructors.items() for i in ids if i in indices}
    paths = registry(pvf, 'passiveobject')
    rows = {}
    for index in indices:
        descriptor = selected[index]
        ctor = int(descriptor.split('/')[0], 16)
        table = next(int(args.split(', ')[1], 16) for _, op, args in machine.code(ctor)
                     if op == 'mov' and re.match(r'dword ptr \[(?:esi|edi)\], 0x', args))
        name_at = machine.read(machine.read(table - 4) + 12) + 8
        name = bytes(machine.cpu.mem_read(name_at, 128)).split(b'\0')[0].decode('ascii')
        overrides = {}
        for offset in range(0, 0x38C, 4):
            method = machine.read(table + offset)
            parent = machine.read(0xD4CB04 + offset)
            if method != parent and 0x401000 <= method < 0xD00000:
                overrides[f'{offset:X}'] = f'{method:X}'
        interfaces = {}
        for _, op, args in machine.code(ctor):
            if op == 'mov' and (match := re.fullmatch(r'dword ptr \[esi \+ (0x[0-9a-f]+)\], (0x[0-9a-f]+)', args)):
                offset, candidate = (int(v, 16) for v in match.groups())
                if 0xD00000 <= candidate < 0x1000000:
                    interfaces[offset] = candidate
        rows[index] = {'path': paths[index], 'class': name, 'factory_descriptor': descriptor,
                       'registered_aliases': constructors[descriptor],
                       'constructor': f'{ctor:X}', 'vtable': f'{table:X}', 'overrides': overrides,
                       'interfaces': {f'{offset:X}': {'vtable': f'{candidate:X}',
                           'methods': {f'{slot:X}': f'{machine.read(candidate + slot):X}'
                                       for slot in range(0, 0x24, 4)}}
                           for offset, candidate in sorted(interfaces.items())},
                       'obj_sha256': hashlib.sha256(pvf.read(paths[index])).hexdigest()}
    return rows


def collect():
    """原构造器之前读取实参，区分同类的不同创建模式，不把虚表指针当作完整行为证明。"""
    machine = Constructors()
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    # 闭包含地图家具、障碍、机关及原生创建对象；不能只核查手工挑出的派生对象。
    closure = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
    passive_indices = sorted(set(PASSIVES) | set(map(int, closure['objects'])))
    paths = registry(pvf, 'monster')
    monsters = {}
    selected = {}
    for index in MONSTERS:
        fields = dispatch(machine, index)
        constructor, table = map(lambda v: int(v, 16), fields[1:3])
        selected[constructor] = fields[0]
        overrides = {}
        for offset in range(0, 0x6EC, 4):
            method = machine.read(table + offset)
            parent = machine.read(BASE_TABLE + offset)
            if method != parent and 0x401000 <= method < 0xD00000:
                overrides[f'{offset:X}'] = f'{method:X}'
        monsters[index] = {
            'path': paths[index],
            'mob_sha256': hashlib.sha256(pvf.read(paths[index])).hexdigest(),
            'class': fields[0], 'constructor': f'{constructor:X}',
            'vtable': f'{table:X}', 'base_vtable': f'{BASE_TABLE:X}',
            'overrides': overrides,
        }
    aliases = {}
    for index in sorted(paths):
        machine.selected = None
        machine.call(0x7C22C0, 0, index, 58, 0, 0)
        if not machine.selected or machine.selected[1] not in selected:
            continue
        site, constructor = machine.selected
        sp = machine.cpu.reg_read(UC_X86_REG_ESP)
        count = 3 if selected[constructor] in ('CNGhoul', 'CNMonsterFlower') else 2
        aliases[index] = {'class': selected[constructor], 'factory_call': f'{site:X}',
                          'constructor': f'{constructor:X}',
                          'constructor_arguments': [machine.read(sp + 4 * n) for n in range(count)]}
    return {
        'exe_sha256': hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        'pvf_sha256': hashlib.sha256(pvf.data).hexdigest(),
        'scope': '原工厂创建实参、RTTI、虚表差异及隔离执行的队伍/帧比较；不等同于全部派生行为已实现或原客户端实测',
        'monsters': monsters, 'registered_aliases': aliases,
        'passive_objects': passive_profiles(machine, pvf, passive_indices),
        'appendages': appendage_profiles(machine, pvf),
        'original_aura_relations': aura_relations(),
        'original_darksteel_frames': darksteel_frames(),
        'original_resource_paths': resource_paths(),
        'original_cosmofiend_feedback': cosmofiend_feedback(),
        'original_cosmofiend_regeneration': cosmofiend_regeneration(),
        'original_vapor_armor': vapor_armor(),
        'original_auxo_root': auxo_root(),
        'original_poison_bug_ticks': poison_bug_ticks(),
        'original_monster_flower_frames': monster_flower_frames(),
        'original_monster_flower_levels': monster_flower_levels(),
        'original_object_update_order': object_update_order(),
        'original_aim':reference_aim_exe.collect(),
        'original_azuriness':reference_azuriness_exe.frames(),
        'original_vapor_frames':reference_vapor_exe.frames(),
        'original_vapor_gates':reference_vapor_exe.gates(),
        'original_overgrowth_frames':reference_overgrowth_exe.frames(),
        'original_overgrowth_plants':reference_overgrowth_exe.plant_frames(),
        'original_overgrowth_gates':reference_overgrowth_exe.gates(),
        'original_temporary_hit_data':reference_overgrowth_exe.temporary_data(),
        'original_mistylime_damage':reference_overgrowth_exe.mistylime_damage(),
        'original_flower_transform':reference_overgrowth_exe.flower_transform(),
        'original_succubus_ai_modes':reference_overgrowth_exe.succubus_ai_modes(),
        'original_succubus_birth':reference_overgrowth_exe.succubus_birth(),
        'original_ai_mode_cadence':reference_overgrowth_exe.ai_mode_cadence(),
        'original_ai_mode_directions':reference_overgrowth_exe.ai_mode_directions(),
        'original_ai_mode_source':reference_overgrowth_exe.ai_mode_source(),
        'original_ghoul_goliath_ai':reference_ghoul_goliath_exe.ai_modes(),
        'original_goliath_condition':reference_ghoul_goliath_exe.goliath_condition(),
        'original_goliath_feedback':reference_ghoul_goliath_exe.goliath_feedback(),
        'original_sunken_rock': {'frames':reference_sunken_exe.frames(),
                                 'initialization':reference_sunken_exe.initialization(),
                                 'overlays':reference_sunken_exe.overlays()},
    }


def main():
    """输出可复查的派生类与同类登记号，不修改原始 EXE 或 PVF。"""
    report = collect()
    path = ROOT / 'docs/pvf-script/evidence/noirpera-native.json'
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(len(report['monsters']), '种原生怪物（含召唤），', len(report['registered_aliases']), '个同类登记号')


if __name__ == '__main__':
    main()
