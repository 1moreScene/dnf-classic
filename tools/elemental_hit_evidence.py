"""从本地固定 EXE 核验命中位、附加层和回收路径，并按 ANI 引用准备增量包。"""
import argparse
import hashlib
import json
import struct
from pathlib import Path

from equipment_effect_evidence import Archive, EXE_HASH, ROOT, load_pe
from pack_damage_number import DEST, EXE, maintain

REPORT = ROOT / 'docs/resources/evidence/elemental-hit.json'
SOURCE = 'ImagePacks2/sprite_common_hiteffect_elementalhiteffect.NPK'
SOURCE_HASH = 'dcf53eed5156fc3ca26f5252a0f904345129fd81268fd220ac4087ca023a18d7'
OUTPUT = 'ImagePacks2/elemental_hit.npk'
RANGES = {
    'weapon': (0x463730, 0x463902), 'install': (0x46b550, 0x46b5c3),
    'receive_13': (0x944608, 0x94483a), 'feedback': (0x4fb830, 0x4fb8e6),
    'attack_gate': (0x4700d0, 0x47010a), 'mask_contact': (0x4fbce0, 0x4fc023),
    'create': (0x4a15d0, 0x4a1678), 'layers': (0x4a0f60, 0x4a15b5),
    'animation': (0x4a0e90, 0x4a0f58), 'ordered_insert': (0x4a8c30, 0x4a8d61),
    'draw': (0x4a6e70, 0x4a72af), 'advance': (0x4a8980, 0x4a8c29),
    'finished': (0x4a8880, 0x4a8965), 'unlink': (0x4a7c50, 0x4a7cb2),
    'free': (0x4a19d0, 0x4a1a04), 'damage': (0x4fd4ba, 0x4fd5c6),
    'passive_ctor': (0x49c040, 0x49c07d), 'collision_defaults': (0x43d840, 0x43d89e),
    'collision_data': (0x43ed10, 0x43ed17), 'check_move': (0x4f81e0, 0x4f8300),
    'map_bounds': (0x4905e0, 0x4908bf), 'move_collision': (0x4ab330, 0x4ab382),
    'star_constructor': (0x5ef730, 0x5ef78d), 'star_setup': (0x6bbdb0, 0x6bbeed),
    'object_warning': (0x46dc60, 0x46dd44), 'flight': (0x6bbc50, 0x6bbeed),
    'explosion': (0x6bc150, 0x6bc2fb),
}


def digest(raw):
    """使用同一摘要算法核验来源和每一段机器码。"""
    return hashlib.sha256(raw).hexdigest()


def collect():
    """从构造器实际 push 的 UTF-16 格式串读取路径，核对 PVF 引用，不按目录猜测。"""
    raw, _, _, off = load_pe(EXE)
    assert digest(raw) == EXE_HASH
    pvf = Archive.open(DEST / 'Script.pvf')
    assert digest(pvf.data) == '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'
    def word(va):
        """按虚拟地址获取小端操作数。"""
        return struct.unpack_from('<I', raw, off(va))[0]
    def string(va):
        """本段格式串均为以零结尾的宽字符串。"""
        return raw[off(va):off(va)+160].decode('utf-16le', 'ignore').split('\0')[0]
    assert word(0xd11a98) == 0x4fbce0 and word(0xd11a98-0x324+0x274) == 0x4fb830
    assert word(0x5ef768) == 0xd52acc
    assert word(0xd52acc + 0xb8) == 0x4f81e0 and word(0xd52acc + 0x35c) == 0x43ed10
    table = word(0x4a0f93)
    slots = {hex(i): hex(word(table+i)) for i in (0, 0x18, 0x20, 0x64, 0x8c, 0x104, 0x108)}
    layers = []
    for address in (0x4a0fd7, 0x4a1008, 0x4a1044, 0x4a1075, 0x4a10a6, 0x4a10e2,
                    0x4a1113, 0x4a1144, 0x4a117d, 0x4a11ae, 0x4a11e7):
        assert raw[off(address)] == raw[off(address-5)] == 0x68
        path = (string(word(address+1)) % string(word(address-4))).lower()
        ani = pvf.read(path)
        length = struct.unpack_from('<I', ani, 4)[0]
        assert struct.unpack_from('<H', ani, 2)[0] == 1
        image = 'sprite/' + ani[8:8+length].decode('ascii').lower().rstrip('\0')
        layers.append(dict(push=hex(address), path=path, sha256=digest(ani), image=image))
    ranges = {name: [hex(x), hex(y), digest(raw[off(x):off(y)])] for name, (x,y) in RANGES.items()}
    return dict(exe=EXE_HASH, pvf=digest(pvf.data), version=pvf.version, vtable=hex(table),
                slots=slots, ranges=ranges, layers=layers, source=SOURCE, source_sha256=SOURCE_HASH)


def prepare(source, data):
    """只把已确认的图层交给本地维护脚本，重复执行时对比每一项正文。"""
    original = maintain('inspect', source / SOURCE)
    assert original['sha256'] == SOURCE_HASH
    paths = [row['image'] for row in data['layers']]
    expected = {row['path']: row['sha256'] for row in original['entries'] if row['path'] in paths}
    assert len(expected) == len(paths)
    out = DEST / OUTPUT
    if not out.exists():
        maintain('repack', source / SOURCE, out, '--expect-sha256', SOURCE_HASH,
                 *(arg for path in paths for arg in ('--include', path)))
    pack = maintain('inspect', out)
    assert {row['path']: row['sha256'] for row in pack['entries']} == expected
    manifest = DEST / 'elemental-hit-resources.json'
    payload = dict(schema_version=1, exe_sha256=EXE_HASH, packages=[dict(
        source=SOURCE, output=OUTPUT, source_sha256=SOURCE_HASH, sha256=pack['sha256'],
        entries=pack['entries'])], files=[])
    if manifest.exists():
        assert json.loads(manifest.read_text('utf8')) == payload
    else:
        manifest.write_text(json.dumps(payload, indent=2)+'\n', encoding='utf8')
    print(len(paths), pack['sha256'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--source', type=Path)
    args = parser.parse_args()
    data = collect()
    if args.check:
        assert json.loads(REPORT.read_text('utf8')) == data
    else:
        REPORT.write_text(json.dumps(data, indent=2)+'\n', encoding='utf8')
    if args.source:
        prepare(args.source, data)
