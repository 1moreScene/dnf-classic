"""从正式命令行入口验证宽屏，避免单个脚本设置了尺寸而默认回放仍使用旧画幅。"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_ui_runtime import CLIENT, ROOT, png
from viewport import INSET, SIZE, check_frame


class DesktopView(unittest.TestCase):
    """使用临时配置和离线事件文件运行离屏客户端，不连接频道。"""

    def test_default_frames(self):
        """窗口、回放和探测命令应使用相同画布，真实场景两侧都有内容。"""
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            events = folder / 'events.json'
            env = dict(os.environ, DNF_CONFIG_DIR=directory)
            env.pop('DNF_WIDE_DESKTOP', None)
            for name, args in (
                ('select', ['--characters', '--offline']),
                ('replay', ['--characters', '--offline', '--events', events]),
                ('town', ['--town']),
                ('action', ['--action-test', '--events', events]),
                ('hit', ['--hit-test', '--events', events]),
            ):
                with self.subTest(page=name):
                    path = folder / (name + '.png')
                    output = ['--screenshot', path]
                    if name == 'replay':
                        events.write_text(json.dumps([dict(type='checkpoint', name=name, screenshot=str(path))]), encoding='utf8')
                        output = ['--inspect']
                    else:
                        events.write_text('[]', encoding='utf8')
                    subprocess.run([CLIENT, *args, *output],
                                   check=True, cwd=ROOT, env=env, stdout=subprocess.DEVNULL, timeout=90)
                    check_frame(path)
                    width, height, rows = png(path)
                    self.assertEqual((width, height), SIZE)
                    for x in (*range(INSET), *range(width - INSET, width)):
                        column = {line[3*x:3*x+3] for line in rows}
                        self.assertGreater(len(column), 1, f'{name} 第 {x} 列没有场景内容')


if __name__ == '__main__':
    unittest.main()
