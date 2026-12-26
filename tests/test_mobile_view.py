"""按上次审计的独立结果验收移动端宽屏，不需要启动模拟器或操作账号。"""
import csv
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
AUDIT = ROOT / 'artifacts/wide-audit'


def run():
    """原始审计可用时逐张验证副本，否则使用 Rust 内置宽、窄、保留三组样例。"""
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        env = dict(os.environ)
        if (AUDIT / 'all.csv').is_file():
            with (AUDIT / 'all.csv').open(encoding='utf-8-sig') as fp:
                maps = [r for r in csv.DictReader(fp) if r['范围'] in ('常规', '任务增量')]
            allowed = [int(r['实测逻辑宽度']) + 2 * 224 >= 1067 for r in maps]
            assert len(maps) == 974 and all(allowed)
            cases = ''.join(f"{int(ok)}\t{row['地图路径']}\n" for row, ok in zip(maps, allowed))
            (folder / 'cases.txt').write_text(cases, encoding='utf8')
            shutil.copyfile(AUDIT / 'packs.txt', folder / 'packs.txt')
            env['DNF_WIDE_CASES'] = str(folder)
        result = subprocess.run(['cargo','test','--offline','--locked','-p','dnf-client','--lib',
                                 '--','town::mobile::tests::','canvas::native_text::tests::',
                                 'dungeon::gauge::tests::render_monsters','--nocapture'],env=env,cwd=ROOT)
        for path in folder.glob('*.png'):
            output = ROOT / 'artifacts/mobile-view'
            output.mkdir(exist_ok=True)
            shutil.copyfile(path, output / path.name)
        result.check_returncode()


class MobileViewTests(unittest.TestCase):
    """脚本单独运行与项目 unittest 发现共用同一个入口。"""

    def test_map_view(self):
        """对照原版坐标、地图像素和窄图审计清单。"""
        run()


if __name__ == '__main__':
    unittest.main()
