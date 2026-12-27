"""用同版 748835 的装备枚举和实际 IMG 复核圆舞棍的取图位置。"""
import hashlib
import json
import re
import struct
from functools import lru_cache

from reference_game_windows_exe import ROOT
from test_monster_height import NativeHeight, signed
from npk_img_probe import filename_key, read_index
from reference_ani import parse
from reference_npk import parse_img, resolve
import battle_mage_resources as bm

EVIDENCE = ROOT / 'docs/pvf-script/evidence/battle-mage-weapon.json'
SAMPLES = (33023, 33033, 33072, 33300, 33324, 33356, 33361, 33622, 33925, 33964, 34236)


class NativePokeThrow(NativeHeight):
    """真实调用 46EDF0、45E2F0、AD8030 和 AD61F0，装备虚表 +154 直接交回预载后的向量。"""

    def extent(self, layers, initial=0):
        """把每份 ANI 的第六帧放在 0x8c 步长的帧向量中，执行至挂接 Try.ani 的参数压栈前。"""
        equip, vtable, vector, sets = (self.manager + x for x in (0x9000, 0xa000, 0xb000, 0xc000))
        self.write(self.manager + 0x3538, initial)
        self.write(self.manager + 0x1dd4, equip if layers is not None else 0)
        self.write(equip, vtable)
        self.write(vtable + 0x154, self.stop + 0x50)
        self.cpu.mem_write(self.stop + 0x50, b'\xb8' + struct.pack('<I', vector) + b'\xc3')
        self.write(vector + 4, sets, sets + 0x8c * len(layers or []))
        for i, values in enumerate(layers or []):
            motion = self.manager + 0xe000 + i * 0x1000
            slots = motion + 0x600
            self.write(sets + i * 0x8c + 0x3c, slots, slots + 7 * 4)
            self.write(slots + 6 * 4, motion if values is not None else 0)
            if values is not None:
                self.frame(motion, **values)
                self.write(motion + 0x60, motion + 0x200 - 5 * 0x8c)
        self.execute(0x748835, 0x7488d3, self.manager)
        return signed(self.read(self.manager + 0x3538))


def images():
    """独立读取三个武器来源清单与目录，按 IMG 名索引，不解压像素。"""
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    result = {}
    for name in ('equipment-runtime', 'default-weapon-resources', 'job-resources'):
        for package in json.loads((bm.ROOT_DIR / (name + '.json')).read_bytes())['packages']:
            if '/mage/equipment/weapon/' not in str(package['entries']):
                continue
            file = bm.ROOT_DIR / package['output']
            with file.open('rb') as stream:
                for row in read_index(stream, file.stat().st_size, key):
                    path = bm.npk.normalize(row['path'])
                    if '/mage/equipment/weapon/' in path:
                        result[path] = (file, row['offset'], row['bytes'])
    return result


def report(pvf):
    """从全部魔法师 EQU 展开图号、调色板、层和同号动作，逐件用原指令读图，缺失的 A/B 层分列。"""
    sources = images()
    machine = NativePokeThrow()
    absent, measured, samples = {}, {}, []

    @lru_cache(maxsize=None)
    def layer(path, variation):
        """解出源图链接、裁剪边与 ANI 帧参数，额外保留原攻击框右端供对照。"""
        clip = parse(pvf.read(path))
        frame = clip['frames'][5]
        pattern = clip['image_paths'][frame['image_path_index']]['text']
        name = 'sprite/' + bm.npk.normalize(pattern % variation)
        file, offset, size = sources[name]
        with file.open('rb') as stream:
            stream.seek(offset)
            index, sprite = resolve(parse_img(stream.read(size)), frame['image_frame'])
        params = {p['code']: p['value']['value'] for p in frame['parameters']}
        scale = [struct.unpack('<f', struct.pack('<I', x))[0] for x in params.get(7, [0x3f800000] * 2)]
        args = dict(xy=frame['image_position'], trim=[sprite['trim_x'], sprite['trim_y']],
                    size=[sprite['width'], sprite['height']], canvas=sprite['canvas_width'],
                    scale=scale, flip=params.get(24, 0))
        boxes = [box['value']['value'] for box in frame['boxes'] if box['code'] == 15]
        return dict(ani=path, image=name, frame=frame['image_frame'], resolved=index,
                    geometry=args, attack_right=max((b[0] + b[3] for b in boxes), default=0))

    for item in bm.item_registry(pvf, 'equipment/equipment.lst'):
        path, number = item['path'], item['id']
        if not path.startswith('equipment/character/mage/weapon/'):
            continue
        text = pvf.read(path).decode('cp949')
        layers = []
        for folder, lay in re.findall(r'\[layer variation\]\s*\d+\s*`([^`]+)`\s*<include>\s*`([^`]+)`', text):
            motion = bm.section(pvf.read(lay).decode('cp949'), 'etc motion')
            ani = bm.relative(path, re.findall(r'`([^`]*)`', motion)[6] % folder)
            if ani not in pvf.by_path:
                absent.setdefault(str(number), []).append(ani)
                continue
            variation = re.search(r'\[variation\]\s*(\d+)\s+(\d+)', text)
            layers.append(layer(ani, tuple(map(int, variation.groups()))))
        if str(number) in absent:
            continue
        value = machine.extent([row['geometry'] for row in layers])
        measured[str(number)] = value
        if number in SAMPLES:
            samples.append(dict(id=number, right=value, layers=layers))
    return dict(exe_sha256=bm.npk.EXE_SHA256, pvf_sha256=hashlib.sha256((bm.ROOT_DIR / 'Script.pvf').read_bytes()).hexdigest(),
                code=['748835..7488D3', '46EDF0', '45E2F0', 'AD8030', 'AD61F0'],
                boundary='替代武器虚表 +154 的向量返回，注入真实第六帧，执行至挂接参数压栈前。',
                samples=samples, measured=measured, missing=absent)


if __name__ == '__main__':
    archive = bm.Archive.open(bm.ROOT_DIR / 'Script.pvf')
    EVIDENCE.write_text(json.dumps(report(archive), ensure_ascii=False, indent=2) + '\n', encoding='utf8')
