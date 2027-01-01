"""执行 Citris-60 的灼伤计时、前景分派和 CNImagePackEx::GetImage，独立核对塔内用图。"""
import hashlib
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_ani import parse
from reference_npk import ROOT, decode_pixels, filename_key, parse_img, read_index
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills
from test_status_projection import Projection


def image(pack, path):
    """按实际重包路径查询原 IMG，以逐条 SHA-256 对照 Citris-60 的同名条目。"""
    source = ROOT / 'dnf-client' / 'ImagePacks2' / pack
    with source.open('rb') as stream:
        index = read_index(stream, source.stat().st_size, filename_key(ROOT / 'raw-exe/DNF.exe'))
        entry, = (row for row in index if row['path'].lower() == path)
        stream.seek(entry['offset'])
        return stream.read(entry['bytes'])


class TowerActorFrames(unittest.TestCase):
    """保留原比较、跳转、图像选择和帧记录读取，使用受控时钟与内存中图像指针。"""

    def test_burn(self):
        """高抗跳过宿主伤害仍处理传播和到期，两个朝向都只在前景交一层。"""
        exe = Projection()
        for left in (False, True):
            self.assertEqual(exe.draw(9, False, left), [])
            self.assertEqual(exe.draw(9, True, left), [(420, 277, 0)])

        entry = exe.allocate(0xec)
        exe.write_i(exe.status + 0x38, entry)
        exe.write_i(exe.status + 0x3c, entry + 0xec)
        exe.protect(entry + 0x28, 3000)
        exe.write_i(exe.status, exe.actor_table)
        exe.constant(8, 1)
        exe.constant(0x16c, 0)
        for offset in (0x88, 0x1b8):
            exe.cpu.mem_write(exe.attributes + offset, struct.pack('<f', 1.))
        visits = []

        def visit(cpu, address, size, data):
            """记录传播和公共时限比较。宿主扣血和擦除实例分别停在分支入口。"""
            visits.append(address)
            if address in (0x5280c3, 0x529c23):
                cpu.emu_stop()

        for at in (0x5280c3, 0x5274a0, 0x529bf2, 0x529c23):
            exe.cpu.hook_add(UC_HOOK_CODE, visit, begin=at, end=at)
        for fire, burn in ((149, 99), (150, 99), (149, 100), (1500, 1500)):
            exe.protect(exe.attributes + 0x68, fire)
            exe.protect(exe.attributes + 0x130, burn)
            for elapsed in (2999, 3000):
                visits.clear()
                exe.write_i(0x20c7020, elapsed)
                exe.write_i(0, 0)
                exe.call(0x529810, [], receiver=exe.status)
                if fire == 149 and burn == 99:
                    self.assertEqual(visits, [0x5280c3])
                else:
                    expiry = [0x529c23] if elapsed == 3000 else []
                    self.assertEqual(visits, [0x5274a0, 0x529bf2, *expiry])

    def test_burn_scale(self):
        """将待机帧交给原倍率计算和 AD7B20 写回。分别覆盖横轴、纵轴限幅及非单位体型。"""
        exe = Projection()
        exe.constant(0x394, exe.damage)
        for size, scale, expected in [
            ((47, 107), (1., 1.), (0x3f347ae1, 0x3f800000)),
            ((66, 94), (1., 1.), (0x3f7d70a3, 0x3f7fffff)),
            ((110, 220), (0.5, 0.25), (0x3f533333, 0x3f15c988)),
            ((100, 100), (1., 1.), (0x3f800000, 0x3f800000)),
        ]:
            # 复用原冰层夹具安装带有裁剪宽高和帧比例的动作，+394 返回这套待机样本。
            exe.freeze(*size, *scale)
            exe.cpu.reg_write(UC_X86_REG_EBP, 0x200e000)
            exe.cpu.reg_write(UC_X86_REG_ESP, 0x200d000)
            exe.cpu.reg_write(UC_X86_REG_EDI, 0)
            exe.cpu.reg_write(UC_X86_REG_ESI, exe.status)
            exe.cpu.emu_start(0x52a3ab, 0x52a48c, count=2000)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), 0x52a48c)
            axes = [exe.frames[0] + offset for offset in (0x10, 0x14)]
            self.assertEqual(tuple(((exe.read_i(p) - p) & 0xffffffff) ^ exe.key for p in axes), expected)

    def test_burn_art(self):
        """按 PVF 的实际帧序解码打包图片，排除同一像素层或错误链接。"""
        root = 'common/activestatus/'
        effect = 'activestatus_burndamage_effect'
        pvf = Archive.open(ROOT / 'dnf-client' / 'Script.pvf')
        ani = parse(pvf.read(f'{root}animation/{effect}.ani'))
        path = 'sprite/' + ani['image_paths'][0]['text'].lower()
        body = image('active_status_sprite_common_activestatus.npk', path)
        self.assertEqual(hashlib.sha256(body).hexdigest(),
                         '86a46d17cf0de4e34de30666660d2a42b96f59989d7c87bf069086c53c3b47a2')
        self.assertEqual(body, image('dungeon_monster_actions.npk', path))
        img = parse_img(body)
        pixels = set()
        for number, frame in enumerate(ani['frames']):
            self.assertEqual(frame['image_frame'], number)
            parameters = {p['code']: p['value']['value'] for p in frame['parameters'] if p['code'] == 12}
            self.assertEqual(parameters[12], 100)
            pixels.add(decode_pixels(body, img, number)[1])
        self.assertEqual(len(pixels), 6)
        self.assertNotIn(None, pixels)

    def test_get_image(self):
        """以原始帧表长度检查 145、146 和其余越界号，执行 40E0BF 初始化及完整 GetImage。"""
        cap = image('avatar_equ_sprite_character_mage_equipment_avatar_cap.npk',
                    'sprite/character/mage/equipment/avatar/cap/mg_cap0400c.img')
        self.assertEqual(hashlib.sha256(cap).hexdigest(),
                         '208649d24e9e0d22dd7c092c66260fd2c9325cd7a6a38bd21a7741d6bea39e80')
        base = image('town_player_sprite_interface1.npk', 'sprite/interface/base.img')
        self.assertEqual(hashlib.sha256(base).hexdigest(),
                         '5e6a3534fe754814dc7c8bf56f9f454d475778a3d09a432f3dfa1bff2b72ed9e')
        exe = OriginalSkills()
        manager = exe.allocate(0xf8)
        exe.write_i(0x1087280, manager)
        exe.write_i(0x116b2b4, manager)
        # 原 BB0130 遇到驻留的纹理无需读盘，外部临界区接口不接入操作系统。
        for address in (0xd01264, 0xd01268):
            exe.write_i(address, exe.code + 0x1800)
        exe.cpu.mem_write(exe.code + 0x1800, bytes.fromhex('c20400'))

        def pack(data):
            """每条有效记录用独立图像指针，检测错用上一帧、模运算或索引零的情况。"""
            count = len(parse_img(data)['frames'])
            obj = exe.allocate(0xa0)
            frames = exe.allocate(count * 16)
            exe.write_i(obj + 0x54, frames)
            exe.write_i(obj + 0x58, frames + count * 16)
            pointers = []
            for i in range(count):
                pointer = exe.allocate(0x40)
                exe.write_i(pointer + 0x3c, 1)
                exe.write_i(frames + 16 * i, pointer)
                pointers.append(pointer)
            return obj, pointers

        base_pack, icons = pack(base)
        cap_pack, frames = pack(cap)
        self.assertEqual(len(frames), 146)
        pvf = Archive.open(ROOT / 'dnf-client' / 'Script.pvf')
        missing = {}
        for path in pvf.by_path:
            if not path.startswith('equipment/character/mage/avatar/cap/cap_c/') or not path.endswith('.ani'):
                continue
            ani = parse(pvf.read(path))
            for frame in ani['frames']:
                if frame['image_path_index'] < 0:
                    continue
                template = ani['image_paths'][frame['image_path_index']]['text']
                if template.lower().endswith('mg_cap%02d%02dc.img') and frame['image_frame'] >= len(frames):
                    missing.setdefault(path.rsplit('/', 1)[1], []).append(frame['image_frame'])
        self.assertEqual(missing, {'buff.ani': [146], 'changebellatrixcast.ani': [146, 146],
                                   'whip.ani': list(range(148, 155)), 'wink2.ani': [146]})
        table = exe.allocate(16)
        exe.write_i(manager + 0x24, table)
        exe.write_i(manager + 0x28, table + 16)
        exe.write_i(table + 12, base_pack)
        exe.cpu.reg_write(UC_X86_REG_EBP, 0x200e000)
        exe.cpu.reg_write(UC_X86_REG_ESP, 0x200d000)
        exe.cpu.emu_start(0x40e0bf, 0x40e108, count=2000)
        self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), 0x40e108)
        self.assertEqual(exe.read_i(manager + 0x98), icons[91])
        record = exe.allocate(0x8c)
        for i in (144, 145, 146, 148, 154, -1, 145):
            expected = frames[i] if 0 <= i < 146 else icons[91]
            self.assertEqual(exe.call(0xbac6e0, [i], receiver=cap_pack), expected)
            # ADBE26 对二进制 ANI 的普通绑定将返回值写入帧首指针，保留后续几何与时间字段。
            exe.cpu.reg_write(UC_X86_REG_EBP, 0x200e000)
            exe.cpu.reg_write(UC_X86_REG_ESP, 0x200d000)
            exe.cpu.reg_write(UC_X86_REG_EDI, cap_pack)
            exe.cpu.reg_write(UC_X86_REG_ESI, record)
            exe.write_i(0x200e00c, i)
            exe.cpu.emu_start(0xadbe26, 0xadbe36, count=100)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), 0xadbe36)
            self.assertEqual(exe.read_i(record), expected)


if __name__ == '__main__':
    unittest.main()
