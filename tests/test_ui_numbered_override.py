"""用隔离资源目录核对中文编号词条的加载顺序、覆盖和出错位置。"""
import json
import os
from pathlib import Path
import subprocess
import unittest

import test_characters as chars
from test_options import ENTER, click, pointer, save


class NumberedOverrides(unittest.TestCase):
    """仅修改临时目录中的覆盖表，原生 STR 和其他素材只读复用。"""
    setUp = chars.CharacterTests.setUp
    start = chars.CharacterTests.start
    stop = chars.CharacterTests.stop
    tearDown = chars.CharacterTests.tearDown
    peer = chars.CharacterTests.peer

    def test_local_overrides(self):
        """同一二进制读取两个版本。保留中文回退、换行、百分号和正文中的大于号。"""
        user = self.peer()
        user.roster()
        self.assertEqual(user.create('词条测试')[0], bytes([1]))
        user.close()
        src = chars.ROOT / 'dnf-client'
        assets = self.root / 'dnf-client'
        assets.mkdir()
        override = Path('native/ui-numbered-override.str')
        # 只读资源使用同卷硬链接，单独新建要写入的覆盖表，不复制本地配置。
        for directory in ('', 'native', 'Fonts', 'Strings', 'ImagePacks2', 'SoundPacks', 'Music'):
            (assets / directory).mkdir(exist_ok=True)
            for path in (src / directory).iterdir():
                if not path.is_file() or path.relative_to(src) == override:
                    continue
                if not directory and path.suffix.lower() not in ('.pvf', '.json', '.xml'):
                    continue
                target = assets / path.relative_to(src)
                if path.suffix == '.str':
                    target.write_bytes(path.read_bytes())
                else:
                    os.link(path, target)

        events = self.root / 'strings.json'
        events.write_text(json.dumps(ENTER + [
            pointer(320,475), save('normal'), pointer(603,477), save('sp'),
            click('hud:level-toggle'), pointer(320,475), save('duel'),
        ]), encoding='utf8')
        command = [str(chars.CLIENT), '--characters', '--assets', str(assets), '--server',
                   '%s:%d' % self.address, '--account', 'test', '--events', str(events), '--inspect']

        def run(text):
            """每次重新启动同一客户端，检查运行时磁盘内容。"""
            (assets / override).write_text(text, encoding='utf-8-sig')
            return subprocess.run(command, cwd=chars.ROOT, capture_output=True, timeout=45,
                                  env=dict(os.environ, DNF_PASSWORD=chars.FIXTURE_PASSWORD,
                                           DNF_CONFIG_DIR=str(self.root)))

        base = (src / override).read_text('utf8')
        custom = '# 验证覆盖顺序\n191>进度>%d/%d (%3.2f%%%%)\n194>SP=%d\\n第二行\n'
        for text, sp, duel in [
            (base, 'SP : 0\n(升级时获得)', '决斗经验值 : 0/2000 (0.00%)'),
            (custom, 'SP=0\n第二行', '进度>0/2000 (0.00%)'),
        ]:
            result = run(text)
            self.assertEqual(result.returncode, 0, result.stderr.decode('utf8', 'replace')[-1200:])
            points = json.loads(result.stdout)['checkpoints']
            for key, value in [('normal', '经验值 : 0/1000(0.00%)'), ('sp', sp), ('duel', duel)]:
                self.assertEqual(points[key]['ui']['help']['text'], value)

        for bad in ['194>重复', '194没有分隔符', '99999999>不存在']:
            result = run('194>SP : %d\n' + bad)
            self.assertNotEqual(result.returncode, 0)
            error = result.stderr.decode('utf8', 'replace')
            self.assertIn(override.name, error)
            self.assertIn('第 2 行', error)

        # 只损坏测试目录内独立写出的副本。覆盖表不能绕过原有的清单校验。
        for name in ('ui-numbered.str', 'ui-numbered-zh.str'):
            copy = assets / 'native' / name
            original = copy.read_bytes()
            copy.write_bytes(original + b'\n')
            result = run(base)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('asset SHA256 mismatch: native/' + name, result.stderr.decode('utf8', 'replace'))
            copy.write_bytes(original)


if __name__ == '__main__':
    unittest.main()
