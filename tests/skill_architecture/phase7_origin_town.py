"""在独立副本跟踪入场前的城镇可见角色、动作、PTL 时钟和随机状态。"""
from pathlib import Path
from unittest.mock import patch
import difflib
import phase7_origin as o
from phase7_control import run,phase7


def inputs():
    """保留探针清单，增加这份控制器的摘要。"""
    return o.inputs()|run.manifest(run.ROOT,[str(Path(__file__).relative_to(run.ROOT))])


def entries(root):
    """为两个快照登记相同的入场事件。仅记录客户端本来会更新的显示实例。"""
    edits,_=o.entries(root)
    obs='dnf_protocol::nudp::observe_test::note'
    def before(path,key,code):
        """只增加一段观测，保持原逻辑位置。"""
        p='crates/'+path+'.rs'
        data=edits.setdefault(p,(root/p).read_text())
        assert data.count(key)==1,(path,key)
        start=data.rindex('\n',0,data.index(key))+1
        edits[p]=data[:start]+code.replace('NOTE',obs)+'\n'+data[start:]
    before('client/src/town','let area = town.area(entry.area)?;',
        'NOTE("area",format_args!("{} {} {}",entry.actor_id,entry.town,entry.area));')
    before('client/src/town','let [x, y] = player.position();\n            changed |= attached.emit_change',
        'NOTE("visible",format_args!("{} {} {} {} {:?} {}",self.entry.actor_id,self.entry.town,self.entry.area,now,player.position(),motion.moving));')
    before('client/src/town/presence','let id = row.actor_id;\n        if id == self.entry.actor_id',
        'NOTE("user",format_args!("{} {} {} {} {} {}",self.entry.actor_id,row.actor_id,row.town,row.area,snapshot,now_ms));')
    before('client/src/town/presence','self.identities.remove(&id);\n        self.players.remove',
        'NOTE("left",id);')
    before('client/src/appearance/career','let emitter = clock.get_or_insert_with(|| particles.emitter(now));',
        'NOTE("appearance",format_args!("{:?} {} {} {} {} {}",self.career,now,x,y,z,clock.is_none()));')
    before('client/src/appearance/career','particles.emit_attached(source, emitter, point, now, &self.parent)?;',
        'NOTE("attach",now);')
    before('client/src/appearance/career','let old = (self.alpha, self.bob, self.front);',
        'if self.source.is_some(){NOTE("finish",now);}')
    before('game/src/particle_scene','let factory = matches!(index, 1..=9 | 13..=21 | 51 | 52);',
        'NOTE("map",format_args!("{} {} {:?}",path,index,position));')
    before('game/src/particle_scene','// 450D40 直接覆盖创建位置',
        'NOTE("ptl",format_args!("{} {} {:?} {:?} {:?} {:?}",now,clock.origin_ms,d.area,d.frequency,d.order,d.objects));')
    before('game/src/particle_scene','next_time_random(None, &mut self.state.borrow_mut(), &mut self.clock)',
        'NOTE("rng",self.state.borrow().seed);')
    before('client/src/characters','self.dirty |= town.receive(assets, frame, now_ms)?;',
        'NOTE("channel",format_args!("{} {} {}",frame.kind,frame.opcode,now_ms));')
    diff=''.join(''.join(difflib.unified_diff((root/p).read_text().splitlines(True),v.splitlines(True),p,p)) for p,v in edits.items())
    return edits,diff


def main():
    """控制构建仍使用原首房和输入，分开核实两版来源及差异。"""
    o.c.C=o.Q/'town'
    with patch.object(o.c.phase7_followup,'sources',o.sources),patch.object(o.c,'inputs',inputs),patch.object(o.c,'entries',entries):
        o.c.main()


if __name__=='__main__':
    main()
