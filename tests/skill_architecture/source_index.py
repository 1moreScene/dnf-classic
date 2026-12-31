"""验证技能源码归属与独立用例挂载，使用 --source 指定已迁移的临时工作树。"""
import argparse
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest.mock import patch

import probe_paths
from run import ROOT

sys.path.insert(0, str(ROOT / 'tools'))
import skill_globals
import skill_members
import skill_sources as rust


class SourceIndexTests(unittest.TestCase):
    def test_boundaries(self):
        """模块之后的业务、结构体字段和局部函数不能互相改变调用范围。"""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            src = root / 'crates/game/src'
            src.mkdir(parents=True)
            (src / 'lib.rs').write_text('''fn Call() {}
#[cfg(test)]
mod tests {
    fn setup() { Call() }
    #[path = "fortress.rs"]
    mod fortress;
    fn another() { Call() }
}
fn work() {
    #[cfg(test)] let event = Call();
    let s = State {
        #[cfg(test)] fixture: Call(),
        value: Call(),
    };
    receiver.only_production();
    /* /* Call() */ Call() */
    let _ = r#"Call() " } // Call()"#;
    let _ = "line \\
        Call()";
}
#[test] fn direct() { Call() }
#[cfg(test)] include!("layer.rs");
fn run_cli() { Call() }
fn only_production() {}
''')
            (src / 'tests').mkdir()
            (src / 'tests/fortress.rs').write_text('fn run() { receiver.only_production(); Call() }')
            (src / 'layer.rs').write_text('fn simulate() { Call() }')
            (src / 'unmounted.rs').write_text('fn ignored() { Call() }')
            file = 'crates/game/src/lib.rs'
            with patch.object(skill_globals, 'ROOT', root), patch.object(skill_members, 'ROOT', root):
                uses = skill_globals.consumers({'Call': (file, 1)})['Call']
                self.assertEqual(uses['业务'], [(file, 13)])
                self.assertEqual(len(uses['测试']), 7)
                self.assertEqual(len(uses['工具']), 1)
                index = rust.sources(root)
                self.assertNotIn(src / 'unmounted.rs', index)
                self.assertEqual(index[src / 'tests/fortress.rs'].targets, rust.TEST)
                self.assertEqual(skill_members.call_sites(index)['only_production'], file)

    def test_target_conditions(self):
        """跨平台公共文件可由测试构建读取，probe 代码与仅测试代码应分开标记。"""
        self.assertEqual(rust.cfg('all(test, not(windows))'), rust.TEST)
        self.assertEqual(rust.cfg('any(test, feature = "probe")'), rust.TOOL | rust.TEST)
        self.assertTrue(rust.cfg('any(test, mobile_platform)') & rust.GAME)
        self.assertFalse(rust.cfg('not(test)') & rust.TEST)
        self.assertFalse(rust.cfg('all(feature="probe", not(test))') & rust.GAME)

    def test_peer_overlay(self):
        """旧文件存在但不再拥有测试模块时，探针只能写进独立测试文件。"""
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            base = home / 'crates/game/src'
            old, new = [base / rel for rel in (probe_paths.PEER.original, probe_paths.PEER.moved)]
            new.parent.mkdir(parents=True)
            old.write_text('mod tests {\n    mod skills_test;\n}\n')
            new.write_text('mod skills_test;\n')
            self.assertEqual(probe_paths.PEER.select(home), old)
            old.write_text('#[cfg(test)] mod tests;\n')
            item = '\nmod probe;\n'
            probe_paths.PEER.append(home, item)
            self.assertNotIn(item, old.read_text())
            self.assertIn(item, new.read_text())
            with self.assertRaises(AssertionError):
                probe_paths.PEER.append(home, item)
            new.write_text('')
            with self.assertRaises(FileNotFoundError):
                probe_paths.PEER.select(home)


def layout(tree):
    """逐个核对 crate 源文件实际可达性。文件名只用于检查迁移结果。"""
    index = rust.sources(tree)
    files = set((tree / 'crates').glob('*/src/**/*.rs'))
    missing = files - index.keys()
    assert files and not missing, ('未挂接的 Rust 文件', sorted(missing))
    tests = 0
    for path in sorted(files):
        unit = index[path]
        dedicated = unit.targets == rust.TEST
        assert dedicated == path.name.endswith('_test.rs'), ('测试文件归属错误', path, unit.targets)
        if dedicated:
            tests += 1
        else:
            assert not re.search(r'#\s*\[\s*test\s*\]', unit.code), ('用例混入业务文件', path)
    print('已挂接源码', len(files), '独立测试文件', tests)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', default=ROOT, type=Path)
    args = parser.parse_args()
    layout(args.source.resolve())
    unittest.main(argv=sys.argv[:1])
