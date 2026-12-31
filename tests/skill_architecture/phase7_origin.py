"""仅修改临时编译输入。复用第七阶段的两份封存源码和既有的轨迹、按键及离线构建。"""
import os,sys,difflib
from pathlib import Path
from unittest.mock import patch
import phase7_control as c
import run,phase7

Q=phase7.P/'origin'
F=phase7.P/'result'
S='tests/skill_architecture/phase7_origin/observe_test.rs'
base_inputs=c.inputs
base_entries=c.entries
def sources(tag):
    """只使用首次开工和最终验收时的源码副本，实际工作树后续改动不并入。"""
    src=phase7.BASE.parent/'original' if tag=='before' else F/'final/source'
    expected=phase7.baseline()['sources'] if tag=='before' else run.compare.read(F/'final-bin/identity.json')['sources']
    assert expected==run.manifest(src,phase7.CODE)
    return src,expected

def inputs():
    """固定源探针和临时编译驱动。"""
    return base_inputs()|run.manifest(run.ROOT,[S,'tests/skill_architecture/phase7_origin.py'])

def entries(src):
    """在副本登记观测点，生产树、原动作、粒子和 NUDP 时间判定均保持原样。"""
    edits,_=base_entries(src)
    ch='crates/client/src/characters.rs'
    pt='crates/game/src/particle_scene.rs'
    nu='crates/protocol/src/nudp.rs'
    pn='crates/protocol/src/peer_network.rs'
    for path in [ch,pt,nu,pn]:edits[path]=(src/path).read_text()
    def add(path,old,mark,after=False):
        """只能在唯一匹配行前后插入，不替换原调用。"""
        assert edits[path].count(old)==1,(path,old)
        line=edits[path].index(old)
        if after:
            at=edits[path].index('\n',line)+1
        else:
            at=edits[path].rindex('\n',0,line)+1
        edits[path]=edits[path][:at]+mark+'\n'+edits[path][at:]
    edits[nu]+='\npub mod observe_test {\n'+(run.ROOT/S).read_text()+'\n}\n'
    obs='dnf_protocol::nudp::observe_test::'
    add(pt,'next_time_random(None, &mut self.state.borrow_mut(), &mut self.clock)',obs+'particle(self.state.borrow().seed);')
    add(pt,'let elapsed = now.wrapping_sub(self.clock.origin_ms);',obs+'emitter(now,self.clock.origin_ms,self.position,doc.objects.iter().map(|(v,_)|v).collect::<Vec<_>>());'.replace('doc.objects','(match &self.source { Source::Graphics(g)=>&g.document,Source::Passive(o)=>&o.particle }).objects'))
    add(ch,'let event: serde_json::Value = serde_json::from_str(&line?)?;',obs+'step();')
    add(ch,'serde_json::to_writer(std::io::stdout(), &state)?;',obs+'note("end",state.as_ref().and_then(|s|s.get("phase")).and_then(|v|v.as_str()).unwrap_or("-"));')
    add(ch,'let mut responses = responses.into_iter().peekable();',obs+'note("snapshot",responses.len());')
    add(ch,'for (sender, packet) in packets.ordered() {',obs+'packet("consume",&packet,sender as u32);',True)
    add(ch,'if let Err(error) = peers.broadcast(&packet, now_ms)',obs+'packet("broadcast",&packet,now_ms);')
    add(ch,'room.submit_frame(active, &mut packets)?;', 'for p in &packets { '+obs+'packet("submit",p,0); }',True)
    add(ch,'if sender.send(Response::Peer(packets)).is_err() {',obs+'note("publish",now_ms);')
    add(c.build.CLIENT,'let accepted = self.receive_inner(sender, message, local, pvf)?;',obs+'packet("receive",&message,sender as u32);')
    add(c.build.CLIENT,'let accepted = self.receive_inner(sender, message, local, pvf)?;',obs+'note("accepted",accepted);',True)
    add(nu,'peer.batch.extend(message);','if message[0]==2 {observe_test::note("queued",format_args!("{} {} {} {}",now_ms,self.flushed_ms,peer.send_reliable,message[1]));}',True)
    add(nu,'if flush && !peer.batch.is_empty() {','if !peer.batch.is_empty() {observe_test::note("poll",format_args!("{} {} {} {}",now_ms,self.flushed_ms,peer.send_reliable,flush));}')
    add(nu,'let payload = std::mem::take(&mut self.batch);','observe_test::note("flush",format_args!("{} {} {}",now_ms,sequence,payload.len()));',True)
    add(pn,'result.push((aggregate, slot, self.connections[&slot].address.actor_id, message));','crate::nudp::observe_test::packet("inbox",&message,now_ms);')
    diff=''.join(''.join(difflib.unified_diff((src/path).read_text().splitlines(True),data.splitlines(True),path,path)) for path,data in edits.items())
    return edits,diff

def main():
    """按同一来源构建改前和改后程序并核对源码、编译日志和二进制。"""
    c.C=Q/'probe'
    with patch.object(c.phase7_followup,'sources',sources),patch.object(c,'inputs',inputs),patch.object(c,'entries',entries):
        c.main()

if __name__=='__main__':
    main()
