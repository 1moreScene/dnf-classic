"""重跑维波物件原指令，并调用当前工作区的公共物件回放。"""
from pathlib import Path
import json
import subprocess
import unittest
from reference_vapor_objects_exe import collect

ROOT=Path(__file__).resolve().parents[1]


class VaporObjects(unittest.TestCase):
    """固定版本证据、派生状态和实际公共消费者分开核对。"""

    def test_original(self):
        """657 组原始输入的结果逐项一致，不用 Rust 输出覆盖期待文件。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-vapor-objects.json').read_text())
        self.assertEqual(json.loads(json.dumps(collect())),stored)
        self.assertEqual(len(stored['cloud_frames']),240)
        self.assertEqual(len(stored['bubble']['contacts']),48)
        self.assertEqual(len(stored['bubble']['frames']),224)
        self.assertEqual(len(stored['steam_velocity']),112)
        self.assertEqual(len(stored['steam_targets']),12)
        self.assertEqual(len(stored['defenses']),21)
        self.assertEqual(stored['physics_defaults']['current'],stored['physics_defaults']['previous'])
        self.assertEqual(stored['physics_defaults']['current']['remaining'],[-1,-1,-1])

    def test_runtime(self):
        """真实 OBJ、ANI、PTL、警示和 04/05/15 收发都由正式 Rust 模块执行。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','--lib','passive_object::vapor::tests'],cwd=ROOT,check=True)

    def test_battle(self):
        """两席 Battle、真实攻击框与 NUDP 可靠报文由正式入口交付，不直接调用私有阶段回调。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','--lib','noirpera_vapor_'],cwd=ROOT,check=True)

    def test_render(self):
        """正式挂载包的两朝向阶段帧逐对象差分，云闪光和蒸汽两份 PTL 都有实际消费者。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-client','--lib','noirpera_vapor_objects_canvas'],cwd=ROOT,check=True)
        rows=json.loads((ROOT/'artifacts/noirpera/render/vapor/objects.json').read_text())
        self.assertEqual(len(rows),26)
        for row in rows:
            self.assertGreater(row['visible_pixels'],0) if row['phase']!='end' else self.assertEqual(row['visible_pixels'],0)
            if row['index']==30515 and row['phase']!='end':
                self.assertGreater(row['layer_pixels'],0)
                self.assertGreater(row['main_pixels'],0)
        for right in (False,True):
            steam=next(row for row in rows if row['index']==30514 and row['right']==right and row['phase']=='active')
            self.assertTrue(any(path.endswith('/steam2.ani') for path in steam['particle_paths']))
            self.assertTrue(any(path.endswith(('/steam3.ani','/steam3_1.ani')) for path in steam['particle_paths']))


if __name__=='__main__':
    unittest.main()
