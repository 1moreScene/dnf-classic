"""仅在独立目录构建离屏探针，项目源码、游戏资源及原有可执行文件均只读。"""
from pathlib import Path
import shutil
import subprocess
import os

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
WORK = ROOT / 'target' / 'wide_audit'
SRC = WORK / 'crates/client/src'


def replace(path, old, new):
    """严格校验探针插入点，源码变化后必须重新核对。"""
    data = path.read_text(encoding='utf8')
    assert data.count(old) == 1, (path, old)
    path.write_text(data.replace(old, new), encoding='utf8')


def build():
    """快照与资源分开存储，仅调整探针的画布边界、检测底色和试铺列。"""
    WORK.mkdir(exist_ok=True, parents=True)
    for name in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'):
        shutil.copy2(ROOT / name, WORK)
    shutil.copytree(ROOT / 'crates', WORK / 'crates', dirs_exist_ok=True)
    replace(SRC / 'map_objects.rs', 'fn gravity_change_back(', 'pub(crate) fn gravity_change_back(')
    replace(SRC / 'town/tile_layer.rs', 'VIEW_WIDTH + TILE_WIDTH', 'audit::width() + TILE_WIDTH')
    replace(SRC / 'controls.rs', 'anchor + offset < view.left + view.width',
            'anchor + offset < view.left + crate::town::audit::width()')
    replace(SRC / 'controls.rs', '0x27232b', 'crate::town::audit::color()')
    replace(SRC / 'town/tile_layer.rs', 'scene.tile_controls = first..scene.states.len();\n        scene.tile_camera = self.camera;', """
        // 仅在独立的试铺轮次左右各追加一列，绝不移动原列和物件。
        if audit::trial() {
            for (column, dx) in [(0, -TILE_WIDTH), (self.tile_columns.len()-1, TILE_WIDTH)] {
                for (control, spec) in &self.tile_columns[column].images {
                    let mut instance = control.clone();
                    instance.position[0] += dx - x;
                    instance.position[1] -= y;
                    scene.add_prepared(instance, spec.clone(), assets)?;
                }
            }
        }
        scene.tile_controls = first..scene.states.len();
        scene.tile_camera = self.camera;""")
    # 只在隔离副本将测试挂载改成审计入口，防止同一套资源读取方法被追加两次。
    marker = '#[cfg(test)]\ninclude!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/wide_audit/source_test.rs"));'
    replace(SRC / 'assets.rs', marker, (HERE / 'source_test.rs').read_text(encoding='utf-8-sig'))
    with (SRC / 'town.rs').open('a', encoding='utf8') as stream:
        stream.write('\npub mod audit;\n')
    shutil.copy2(HERE / 'probe.rs', SRC / 'town/audit.rs')
    (SRC / 'bin').mkdir(exist_ok=True)
    (SRC / 'bin/wide_audit.rs').write_text('/// 运行离屏审计。\nfn main() -> anyhow::Result<()> { dnf_client::town::audit::run() }\n', encoding='utf8')
    subprocess.run(['cargo', 'build', '--release', '--locked', '--offline', '-p', 'dnf-client',
                    '--bin', 'wide_audit', '-p', 'dnf-game', '--example', 'dungeon_catalog'],
                   env=dict(os.environ, CARGO_TARGET_DIR=str(WORK / 'target')), cwd=WORK, check=True)


if __name__ == '__main__':
    build()



