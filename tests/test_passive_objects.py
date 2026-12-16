"""对工作区实际归档执行全量解析和独立对象回放，不操作窗口。"""
import json
from pathlib import Path
import re
import subprocess
import unittest
from reference_ani import parse as parse_ani
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


def run_probe(package, name):
    """编译当前树的探针，避免读取先前构建留下的统计。"""
    proc = subprocess.run(['cargo', 'run', '--locked', '-p', package, '--example', name],
                          cwd=ROOT, capture_output=True, timeout=180)
    if proc.returncode:
        raise RuntimeError(proc.stderr.decode())
    return json.loads(proc.stdout)


class PassiveObjects(unittest.TestCase):
    """声明覆盖、运行结果和逐文件阻塞清单各自核对。"""

    @classmethod
    def setUpClass(cls):
        """同一轮扫描与定向回放共用新构建的运行时，参考端不读取生成报告。"""
        cls.data = run_probe('dnf-game', 'object_runtime')
        cls.actions = cls.data['action_states']
        cls.archive = Archive.open(ROOT/'dnf-client/Script.pvf')

    def test_current_archive(self):
        """标签总数变化和新增异常文件都要求重新检查。"""
        archive = run_probe('dnf-tools', 'object_inventory')
        self.assertEqual(archive['files'], dict(act=7568, obj=4044, ptl=2321))
        self.assertEqual({k:len(v) for k,v in archive['tags'].items()}, dict(act=373,obj=74,ptl=56))
        self.assertEqual(archive['tags']['obj']['[basic action]'],2167)
        self.assertEqual(archive['tags']['obj']['[homing]'],119)
        self.assertEqual(archive['tags']['obj']['[add particles]'],29)
        self.assertFalse(any('unrecognized' in issue or 'unknown PTL' in issue
                             for issues in archive['diagnostics'].values() for issue in issues))
        self.assertEqual(len(archive['diagnostics']),6)

    def test_actual_objects(self):
        """验证实例状态隔离、攻击历史、计时边界和跨脚本创建。"""
        data = self.data
        self.assertEqual(data['survivors'],[[8752,[250,0,0]]])
        self.assertEqual(data['timer'],[1,0])
        self.assertTrue(data['spawned'])
        self.assertTrue(data['animated'])
        wagon = 'monster/newmonsters/goblinkingdom/golgo/action/wagondestroy.act'
        declaration = b' '.join(self.archive.read(wagon).split())
        self.assertEqual(declaration.count(b'[FIX DIRECTION] [RANDOM]'), 6)
        self.assertNotIn(wagon, data['errors'])
        self.assertEqual(data['programs'], 6938)
        self.assertEqual(data['definitions'],3984)
        self.assertEqual(data['advanced'],3983)
        self.assertEqual(len(data['no_basic_motion']),400)
        errors={p:v for p,v in data['errors'].items() if p.endswith('.obj')}
        self.assertEqual(data['advanced']+len(errors),4044)
        report=json.loads((ROOT/'docs/pvf-script/generated/object-gaps.json').read_text(encoding='utf-8'))
        self.assertEqual(errors,report['first_error'])
        self.assertEqual(data['missing_effects'],report['missing_effects'])
        listing=self.archive.read('passiveobject/passiveobject.lst').decode('cp949', errors='replace')
        registered={i:'passiveobject/'+path.replace(chr(92),'/').lower()
                    for i,path in re.findall(r'(\d+)\s*\x60([^\x60]+)\x60',listing,re.I)}
        self.assertEqual(len(registered),2254)
        self.assertEqual({i:p for i,p in registered.items() if p not in self.archive.by_path},
                         report['missing_registered_paths'])
        self.assertEqual(registered['30261'], 'passiveobject/monster/tau/metacowsmalleyelaser')
        self.assertEqual({i:p for i,p in registered.items() if p in errors},report['registered_failures'])
        self.assertEqual(data['missing_effects'], {
            'passiveobject/common/gorecrossattack.obj': ['passiveobject/common/animation/gorecross2.ani']})
        self.assertEqual(data['strict_references'],report['strict_act_errors'])
        self.assertTrue(any('unsupported ACT check [IS IN POS]' in v
                            for v in data['strict_references'].values()))
        for path, issue in errors.items():
            if issue.startswith('PVF path not found: '):
                self.assertNotIn(issue.split(': ', 1)[1], self.archive.by_path)
            elif '.ani: ANI ' in issue:
                name, problem = issue.split(': ANI ', 1)
                self.assertIn(name, self.archive.by_path)
                self.assertTrue(problem.startswith(('truncated', 'image path index out of range')))
            else:
                self.assertEqual((path, issue), ('passiveobject/actionobject/common/throw_wp.obj',
                                                  'advance: path leaves PVF'))
        self.assertEqual(data['advanced'],report['summary']['advanced'])
        self.assertFalse(any('character/gunner/upbulletrevolver.obj' in key for key in errors))

        archive = self.archive
        self.assertEqual(archive.version, 50325)
        objects = {path for path in archive.by_path if path.endswith('.obj')}
        self.assertTrue(errors.keys() <= objects)
        self.assertEqual(len(objects - errors.keys()), data['advanced'])

    def test_waterdrop(self):
        """原点触发与空中命中分别请求同一空表，原主体和历史都应继续保留。"""
        archive = self.archive
        directory = 'passiveobject/actionobject/monster/'
        path = directory+'waterdrop.obj'
        paths = {int(i): 'passiveobject/'+p.decode('ascii').lower()
                 for i, p in re.findall(rb'(\d+)\s+`([^`]+)`', archive.read('passiveobject/passiveobject.lst'))
                 if int(i) in (8513, 814)}
        self.assertEqual(paths, {8513: path, 814: 'passiveobject/mapobject/obstacle/act4waterdrop.obj'})
        self.assertEqual(PassiveActionMachine().factory(8513), 0x610bea)
        self.assertEqual(PassiveActionMachine().factory(814), 0x6111aa)
        obj = b' '.join(archive.read(path).lower().split())
        self.assertIn(b'[basic action] `action/waterdrop.act`', obj)
        self.assertIn(b'[last action] `action/waterdrop2.act`', obj)
        self.assertNotIn(b'[etc action]', obj)
        act = b' '.join(archive.read(directory+'action/waterdrop.act').split())
        self.assertIn(b'[ZPOS] [<=] 0 [/CHECKUP] [DO BEHAVIOR] [CHECKUP OBJECT] 0', act)
        self.assertIn(b'[ON ATTACKSUCCESS] [DO BEHAVIOR] [ME] 1', act)
        self.assertEqual(act.count(b'[BEHAVIOR] [SET ACTION] [CUSTOM] 0 [NOW]'), 2)
        self.assertNotIn(b'[object destroy condition]', obj)
        self.assertNotIn(path, self.data['errors'])
        packet = PassiveActionMachine().request(0)
        self.assertEqual(packet, [5, 2, 0xf001, 7, 2, 0])
        self.assertEqual(PassiveActionMachine().waterdrop(17), [])
        self.assertEqual(PassiveActionMachine().waterdrop(0, controlling=False), [])
        self.assertEqual(PassiveActionMachine().waterdrop(17, hit=True, controlling=False), [])
        for z, hit, index in [(0, False, 0), (-1, False, 0), (17, True, 1)]:
            machine = PassiveActionMachine()
            behavior = [0x33, 1, 0xf001, 7, 0, 0, index, index, 1, 0xf001, 7]
            self.assertEqual(machine.waterdrop(z, hit=hit), behavior + packet)
        state = packet[4]
        self.assertEqual(machine.receive(state, []),
                         (machine.action, machine.read(machine.action+0x20), state, [state]))
        ani = directory+'animation/waterdrop1.ani'
        clip = parse_ani(archive.read(ani))
        self.assertTrue(any(p['tag'] == '[LOOP]' and p['value']['value'] for p in clip['global_parameters']))
        self.assertEqual(delays(clip), [100]*3)
        above, landed = self.actions['falling']
        self.assertEqual([above['state'], landed['state']], [None, state])
        self.assertEqual([above['frame'], landed['frame']], [1, 2])
        self.assertEqual(landed['path'], ani)
        water = self.actions['water']
        self.assertEqual(len(water), 4)
        for tick, (air, ground) in enumerate(water):
            self.assertEqual(air['state'], state if tick else None)
            self.assertEqual(ground['state'], state)
            self.assertEqual(air['position'], [19, 88, 17])
            self.assertEqual(ground['position'], [0, 0, 0])
            frame = tick % len(clip['frames'])
            boxes = [b['value']['value'] for b in clip['frames'][frame]['boxes'] if b['code'] == 15]
            self.assertTrue(boxes)
            for current in (air, ground):
                self.assertEqual((current['path'], current['frame']), (ani, frame))
                self.assertTrue(current['attack'])
                self.assertEqual(current['boxes'], boxes)
                self.assertEqual(current['history'], tick > 0)

    def test_last_action(self):
        """重复销毁仅派生一个独立实例，播完后另一滴仍在原位循环。"""
        air, ground = self.actions['water'][-1]
        born, before, after = self.actions['removed']
        self.assertEqual([len(born), len(before), len(after)], [2, 2, 1])
        last = born[1]
        self.assertNotIn(last['id'], [air['id'], ground['id']])
        self.assertEqual(last['position'], air['position'])
        self.assertEqual(last['right'], air['right'])
        self.assertFalse(last['right'])
        self.assertEqual(PassiveActionMachine().remove(last['position'], int(last['right'])), [1, 0])
        self.assertEqual(last['path'], 'passiveobject/actionobject/monster/animation/waterdrop2.ani')
        self.assertEqual(sum(delays(parse_ani(self.archive.read(last['path'])))), 1500)
        self.assertEqual([last['frame'], before[1]['frame']], [0, 5])
        self.assertEqual(before[1]['id'], last['id'])
        self.assertIsNone(last['state'])
        self.assertFalse(last['attack'] or last['boxes'] or last['history'])
        self.assertEqual(after, [ground])

    def test_action_table(self):
        """对照有效、越界、空槽、重复 CUSTOM 和重复 STAND 是否实际调用动作进入函数。"""
        machine = PassiveActionMachine()
        start, custom, playing, *changes = self.actions['switches']
        self.assertTrue(start['path'].endswith('/blood_start_dodge.ani'))
        self.assertTrue(custom['path'].endswith('/blood_normal.ani'))
        self.assertEqual([start['frame'], custom['frame'], playing['frame']], [3, 0, 1])
        self.assertGreater(playing['attached'], 0)
        self.assertEqual([o['state'] for o in (start, custom, playing, *changes)], [None, 2, 2, 3, 2, 0, 0])
        paths = {machine.action: start['path'], machine.custom: custom['path']}
        for obj in [custom, *changes]:
            action, animation, state, messages = machine.receive(obj['state'], [machine.custom])
            self.assertEqual((paths[action], state), (obj['path'], obj['state']))
            self.assertEqual(animation, machine.read(action+0x20))
            self.assertEqual(messages, [3] if state == 3 else [])
            entered = any(pc == 0xae6c30 for pc, _, _ in machine.log)
            self.assertEqual(entered, not obj['history'])
        self.assertEqual(changes[0], dict(playing, state=3, history=True))
        self.assertEqual(changes[1], custom)
        for obj, state in zip(self.actions['sparse'], [2, 3], strict=True):
            action, _, received, messages = machine.receive(state, [0, machine.custom])
            self.assertEqual((obj['path'], obj['state']), (paths[action], received))
            self.assertEqual(messages, [2] if state == 2 else [])
            self.assertEqual(obj['history'], state == 2)

    def test_deferred_action(self):
        """原指令检查控制权、循环、完成和 AUTOEND，8241 在第六帧播完才返回。"""
        self.assertEqual(PassiveActionMachine().request(0, controlling=False), [])
        for flags, enabled in [(0, True), (0x22, True), (0x20, False)]:
            self.assertEqual(PassiveActionMachine().request(1, True, flags=flags, auto_end=enabled), [])
        self.assertEqual(PassiveActionMachine().request(1, True), [5, 2, 0xf001, 7, 3, 0])
        stand = PassiveActionMachine().request(None, True)
        self.assertEqual(stand, [5, 2, 0xf001, 7, 0, 0])
        wall = self.actions['deferred']
        self.assertEqual([o['state'] for o in wall], [4, 4, 4, stand[4]])
        self.assertEqual([o['frame'] for o in wall], [0, 5, 5, 0])
        self.assertTrue(all(o['path'].endswith('/barricade02_down.ani') for o in wall[:-1]))
        self.assertEqual(delays(parse_ani(self.archive.read(wall[0]['path']))), [100]*6)
        self.assertTrue(wall[-1]['path'].endswith('/barricade02_stay.ani'))
        self.assertEqual(self.actions['basic_end'], dict(wall[-2], state=None))


def delays(clip):
    """从独立读取的原始 ANI 逐帧取得 DELAY。"""
    return [next(p['value']['value'] for p in frame['parameters'] if p['tag'] == '[DELAY]')
            for frame in clip['frames']]
