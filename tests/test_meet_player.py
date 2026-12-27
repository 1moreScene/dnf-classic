"""比较 Citris-60 原指令与地图物件透明度，再以真实洛兰和角色资源核对合成。"""
import json
import os
from pathlib import Path
import random
import subprocess
import tempfile
import unittest

from reference_meet_player import MeetPlayer, creation_trace, factory_ids
from reference_pvf import Archive
from viewport import check_frame

ROOT = Path(__file__).resolve().parents[1]


class ObjectVisibility(unittest.TestCase):
    """覆盖脚本缺省值、工厂、帧裁剪、严格边界、反向、数量和遮挡恢复。"""

    def test_creation(self):
        """真实工厂调用链中，273 在脚本赋值后再置位，5000 只由脚本决定。"""
        for tag in (None, 0, 1, 2):
            initial = [(0x4AC1A9, 0)]
            if tag is not None:
                initial.append((0x4ACF26, int(tag != 0)))
            self.assertEqual(creation_trace(273, tag), initial + [(0x61086D, 1)])
            self.assertEqual(creation_trace(5000, tag), initial)

    def test_meet_player(self):
        """在相同输入下逐帧比对原程序写入的颜色高字节，包含多个物件及计时回绕。"""
        tree = [669, 289, 0, -40, -90, 2, 18, 97, 104, 1, 1, 0]
        actor = [669, 260, 0, -20, -95, 0, 0, 40, 95, 1, 1, 0]
        away = [820, *actor[1:]]
        cases = []
        for n in range(1, 9):
            steps = [(t, actor) for t in range(201)] + [(t, away) for t in range(201, 402)]
            cases.append(dict(objects=[tree]*n, steps=steps))
        cases.append(dict(objects=[tree, [704, *tree[1:]]], steps=[
            (0xfffffff0, actor), (50, away), (190, away), (191, away), (200, actor),
            (410, actor), (420, actor), (620, actor), (621, [640, *actor[1:]]), (700, away)]))
        # 保留端点相等的情况，矩形相交的普通写法和原程序的严格三分支有区别。
        steps = []
        for y in [231, 232, 233, 320, 321, 322]:
            for x in [625, 626, 627, 666, 667, 668, 692, 693, 694, 732, 733, 734]:
                steps.append((len(steps)*200, [x, y, *actor[2:]]))
        steps.append((len(steps)*200, [646, 260, 0, 0, 0, 0, 0, 67, 1, 1, 1, 0]))
        cases.append(dict(objects=[tree], steps=steps))
        rng = random.Random(273)
        for _ in range(8):
            variants = [[*tree[:9], rng.choice([0.6, 1, 1.2]), 1.25, flip] for flip in range(4)]
            steps = [(t*17, [rng.randrange(570, 770), rng.randrange(190, 340), rng.randrange(70),
                              -33, -91, 5, 2, 51, 100, 0.8, 1.25, rng.randrange(4)]) for t in range(80)]
            cases.append(dict(objects=variants, steps=steps))
        raw = subprocess.check_output(['cargo', 'run', '--quiet', '--locked', '-p', 'dnf-game',
                                       '--example', 'meet_player_probe'], cwd=ROOT, input=json.dumps(cases).encode())
        result = json.loads(raw)
        self.assertEqual(result['enabled'], factory_ids())
        self.assertEqual(result['tags'], [[None, True, False], [False, True, False], [True, True, True], [True, True, True]])
        exe = MeetPlayer()
        for i, (case, actual) in enumerate(zip(cases, result['results'], strict=True)):
            exe.start(case['objects'])
            for j, ((time, player), row) in enumerate(zip(case['steps'], actual, strict=True)):
                self.assertEqual(exe.step(time, player), row, (i, j, time, player))

    def test_lorien_pixels(self):
        """验证洛兰双树、普通和 ACT 物件的像素，以及动作生成对象与附件的透明度。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        tree = archive.read('passiveobject/mapobject/obstacle/burnttree0.obj')
        self.assertNotIn(b'[transparent on meet player]', tree)
        self.assertIn(b'BurntTree0.ani', tree)
        barrels = archive.read('passiveobject/mapobject/obstacle/barrels.obj')
        self.assertRegex(barrels, rb'\[transparent on meet player\]\s+1')
        totem = archive.read('passiveobject/actionobject/breakableobject/pvp_totem.obj')
        self.assertRegex(totem, rb'\[transparent on meet player\]\s+1')
        self.assertRegex(totem, rb'\[basic action\]')
        folder = ROOT / 'artifacts/dungeon/meet-player'
        folder.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory() as directory:
            subprocess.run(['cargo', 'test', '--locked', '-p', 'dnf-client', '--lib',
                            'action_test::visibility::'], cwd=ROOT,
                           env=dict(os.environ, DNF_MEET_PLAYER_DIR=directory), check=True)
            names = ['barrels.png', 'totem.png', 'off.png', 'missing.png']
            names.extend(f'tree-{t}.png' for t in range(0, 501, 100))
            for name in names:
                check_frame(Path(directory) / name)
                (folder / name).write_bytes((Path(directory) / name).read_bytes())

            self.assertEqual((folder / 'off.png').read_bytes(), (folder / 'missing.png').read_bytes())
            self.assertNotEqual((folder / 'off.png').read_bytes(), (folder / 'barrels.png').read_bytes())
