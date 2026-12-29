"""真实组队回放的触点驱动。由上一帧移动端 HUD 返回实际按键与环位。"""
import json

from test_mobile_touch import touch


class TouchReplay:
    """双端均启用移动 HUD，只有施放端发出触点，不走游戏键盘入口。"""

    def __init__(self, skills):
        """登记本轮的快捷键意图和此前真实触控状态。"""
        self.skills = dict(zip(('Key' + k for k in 'QWERTY'), skills))
        self.pad = self.current = self.stick = None
        self.presses = {i: 0 for i in skills}
        self.charged = set()
        self.direction = 0
        self.multitouch = False
        self.log = []
        self.elapsed = 0
        self.cooldowns = {sid: [] for sid in skills}

    def sample(self, keys):
        """方向指使用摇杆，第二指从相应环中心向技能滑动，持有时只发送一次按下。"""
        requested = [s for k, s in self.skills.items() if keys.get(k)]
        dx = int(keys.get('ArrowRight', False)) - int(keys.get('ArrowLeft', False))
        dy = int(keys.get('ArrowDown', False)) - int(keys.get('ArrowUp', False))
        if dx:
            self.direction = dx
        if requested == [39]:
            dx = self.direction
        changes = []
        if dx or dy:
            x, y = self.pad['center']
            if self.stick is None:
                changes.append(touch(1, 'start', (x, y)))
            point = (x + dx * 45, y + dy * 45)
            if self.stick != point:
                changes.append(touch(1, 'move', point))
            self.stick = point
        elif self.stick is not None:
            changes.append(touch(1, 'cancel', self.stick))
            self.stick = None
        if not requested and self.current:
            changes.append(touch(2, 'end', self.current))
            self.current = None
        elif requested and not self.current:
            sid, = requested
            assert self.pad and not self.pad['blocked'], (sid, self.pad)
            ring, index, slot = next((r, i, s) for r in self.pad['rings']
                                      for i, s in enumerate(r['slots']) if s and s['id'] == sid)
            assert slot['reason'] is None, (sid, slot)
            x, y, size = ring['geometry']
            ux, uy = ((0, -1), (1, 0), (0, 1), (-1, 0))[index]
            self.current = (x + ux * (size // 3), y + uy * (size // 3))
            changes.extend((touch(2, 'start', (x, y)), touch(2, 'move', self.current)))
            self.presses[sid] += 1
        if changes:
            self.log.append(changes)
        return changes

    def observe(self, rows, elapsed_ms):
        """只采集正式技能环暴露的选中、锁定和满蓄，确认队友没有输入。"""
        self.elapsed += elapsed_ms
        for i, row in enumerate(rows):
            if row and row.get('touch_pad'):
                pad = row['touch_pad']
                if i == 0:
                    assert all(not r['pressed'] for r in pad['rings'])
                    continue
                self.pad = pad
                for ring in pad['rings']:
                    for slot in ring['slots']:
                        if slot and slot['id'] in self.cooldowns:
                            rows_for_skill = self.cooldowns[slot['id']]
                            left = slot['remaining_ms']
                            if left > 0 or rows_for_skill and rows_for_skill[-1][1] > 0:
                                rows_for_skill.append([self.elapsed, left])
                    if ring['locked'] and ring['selected'] is not None:
                        sid = ring['slots'][ring['selected']]['id']
                        if ring['full']:
                            self.charged.add(sid)
                        if sid == 39 and ring['pressed'] and pad['mode'] != 'idle':
                            self.multitouch = True

    def finish(self, folder, limit):
        """核实连发次数、摇杆取消后的归位、持续施放的冷却和全部释放。"""
        report = dict(presses=self.presses, charged=sorted(self.charged), simultaneous=self.multitouch,
                      last=self.pad, events=self.log, cooldowns=self.cooldowns)
        (folder / 'touch.json').write_text(json.dumps(report, ensure_ascii=False, indent=2))
        assert self.presses == {97: limit + 1, 39: 1, 75: 1}
        assert self.multitouch and 39 in self.charged, report['charged']
        assert self.pad['mode'] == 'idle'
        assert all(not r['pressed'] and not r['locked'] for r in self.pad['rings'])
        cooldown = {s['id']: s['remaining_ms'] for r in self.pad['rings'] for s in r['slots'] if s}
        # 其余技能演出和对端收件期间，先施放的技能可能已经转好。逐帧核对起算和到期。
        for sid, values in self.cooldowns.items():
            assert len(values) >= 2 and values[0][1] > values[-1][1], (sid, values[:2], values[-2:])
            for (t, left), (now, after) in zip(values, values[1:]):
                assert max(0, left - (now - t)) <= after <= left, (sid, t, left, now, after)
            assert cooldown[sid] == values[-1][1], (sid, cooldown, values[-1])
