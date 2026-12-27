"""用正式入口和临时账号核对 macOS 各页面的垂直同步及成功提交帧率。"""
import argparse
import json
import os
from pathlib import Path
import struct
import subprocess

from benchmark_macos_tutorial import ROOT, characters, summarize
from test_account import WAIT, click
from viewport import check_frame


def measure(fixture, client, out, page, actions, frames, visible, sync=False, background=False):
    """先用回放进入目标页面，再让窗口按墙钟独立运行到计时结束。"""
    name = page + ('-background' if background else '-vsync' if sync else '')
    events = fixture.root / 'events.json'
    events.write_text(json.dumps(actions), encoding='utf-8')
    profile = out / (name + '.json')
    command = [client, '--characters', '--server', f'{fixture.address[0]}:{fixture.address[1]}',
               '--events', events]
    if page not in ('login', 'register'):
        command.extend(['--account', 'test'])
    if not visible:
        command.append('--window-smoke')
    env = {k: v for k, v in os.environ.items() if not k.startswith('DNF_')}
    env.update(DNF_DEV_TLS_DIR=str(characters.TLS_DIR), DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(fixture.root),
               DNF_FRAME_PROFILE=str(profile), DNF_FRAME_PROFILE_FRAMES=str(frames),
               DNF_FRAME_PROFILE_PNG=str(out / (name + '.png')))
    with (out / (name + '.log')).open('wb') as log:
        proc = subprocess.run(command, cwd=ROOT, env=env, stdout=log,
                              stderr=subprocess.STDOUT, timeout=30)
    log = (out / (name + '.log')).read_text()
    # 登录和注册共用选角空场景，回放另核对账号和确认密码输入框。
    path = page if page in ('channel', 'create') else 'select'
    if proc.returncode or 'renderer=Metal' not in log or f'UI character/{path}:' not in log:
        raise RuntimeError(f'{name} 未进入预期的 Metal 页面\n{log[-1000:]}')
    data = json.loads(profile.read_bytes())
    if not data['completed'] or data['presented_frames'] != frames:
        raise RuntimeError(f'{name} 提交不完整')
    check_frame(out / (name + '.png'))
    result = summarize(data, 0)
    result.update(visible=visible, frames=frames, verified='IOSurface verified=' in log)
    expect_sync = sync or background
    if result['vsync'] != (frames if expect_sync else 0) or result['verified'] != (not expect_sync):
        raise RuntimeError(f'{name} 垂直同步或共享纹理验证不符 {result}')
    print(name, result['fps'], result['min_1s'], result['vsync'], flush=True)
    return result


def run(client, out, frames, visible):
    """隔离账号、频道、设置和进程，最后反向验证显式开启的垂直同步。"""
    # 隐藏窗口会收到 AppKit 的异步失焦通知，仅核对初始提交，另用回放明确设置失焦。
    if not visible:
        frames = 1
    out.mkdir(parents=True)
    fixture = characters.CharacterTests()
    fixture.setUp()
    try:
        peer = fixture.peer()
        peer.roster()
        if peer.create('选角实测')[0] != b'\1':
            raise RuntimeError('创建测试角色失败')
        peer.close()
        pages = {
            'login': [dict(type='focus', control='account')],
            'register': [click('open-register'), dict(type='focus', control='confirm-password')],
            'channel': [WAIT, click('choose-channel'), WAIT],
            'select': [WAIT],
            'create': [WAIT, click('create-character')],
        }
        report = {}
        for page, actions in pages.items():
            report[page] = measure(fixture, client, out, page, actions, frames, visible)
        if not visible:
            report['select-background'] = measure(
                fixture, client, out, 'select', [WAIT, dict(type='window_focus', value=False)],
                frames, visible, background=True)
        # SAVE_GAME_OPTION_1 的第 19 项为关闭标记。只修改临时服上的测试账号。
        peer = fixture.peer()
        peer.roster()
        game = bytearray(peer.options[:88])
        struct.pack_into('<I', game, 4 + 19 * 4, 0)
        peer.send(210, bytes(game))
        peer.roster()
        if peer.options[:88] != game:
            raise RuntimeError('临时账号未保存垂直同步选项')
        peer.close()
        report['select-vsync'] = measure(fixture, client, out, 'select', pages['select'],
                                         min(frames, 100), visible, sync=True)
        (out/'summary.json').write_text(json.dumps(report, indent=2) + '\n')
        return report
    finally:
        fixture.tearDown()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--client', type=Path, default=characters.CLIENT)
    parser.add_argument('--frames', type=int, default=10000, help='每个前台页面的提交次数，隐藏测试仅检查首帧')
    parser.add_argument('--visible', action='store_true')
    args = parser.parse_args()
    if args.frames < 2:
        parser.error('至少需要两次提交')
    run(args.client.resolve(), args.output.resolve(), args.frames, args.visible)
