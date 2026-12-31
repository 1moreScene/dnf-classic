//! 真实战斗帧与隔离输入回放。房间使用洛兰 MAP 的首个怪物摆放行。
use super::*;
use dnf_game::dungeon::MapCatalog;

/// 对等消息保留本帧发布顺序和完整正文。
fn packets(out: Vec<PeerMessage>) -> Value {
    json!(
        out.into_iter()
            .map(|m| (m.opcode, m.body))
            .collect::<Vec<_>>()
    )
}

/// 由脚本指定地图和原摆放点，固定创建种子，保留怪物真实 AI、命中和死亡。
pub(super) fn room(a: &Archive, maps: &MapCatalog, c: &Case) -> Result<Vec<Value>> {
    const LORIEN: u16 = 3;
    let (room, mut b, party) = super::super::placement_with_maps(a, maps, LORIEN, 0, 60)?;
    b.install_control(OWNER[1], Some(party), 0);
    for m in &mut b.monsters {
        m.reaction.runtime.clock = || 0;
        m.reaction.runtime.random.borrow_mut().seed = INITIAL_GLOBAL_RANDOM_SEED;
    }
    let [x, y, _] = b.monsters[0].position();
    let mut p = c.player(a, [x + if c.left { 65 } else { -65 }, y, 0], false)?;
    let mut keys = BindingInputContext::default();
    let mut particles = dnf_game::particle_scene::ParticleScene::default();
    let mut trace = vec![];
    for t in (0..=c.end).step_by(c.step) {
        let mut out = vec![];
        let input = tick(c, &mut p, t, &mut keys, Some(&room.collision), &mut out)?;
        b.resolve_monster_summons(a, &room.collision, &mut p, &mut particles, t)?;
        b.update(&mut p, &room.collision, t, &[])?;
        p.objects.publish_creations(CONTROL_SEAT, &mut out)?;
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        let mut actors = vec![];
        b.append_aura_actors(&mut actors);
        let changes = b.object_aura_changes(t, &actors, std::iter::once(&mut p));
        b.collect_peer(OWNER, room.start.position, t, &mut out)?;
        let mut row = snapshot(c, &mut p, t);
        row["input"] = input;
        row["messages"] = packets(out);
        row["aura"] = json!(
            changes
                .iter()
                .map(|(id, e)| (id, e.kind, e.value))
                .collect::<Vec<_>>()
        );
        row["targets"] = json!(
            b.monsters
                .iter()
                .map(|m| json!([
                    m.identity(),
                    m.hp,
                    m.position(),
                    format!("{:?}", m.state),
                    m.animation.frame
                ]))
                .collect::<Vec<_>>()
        );
        p.runtime.resources.drain_outputs();

        trace.push(row);
    }
    Ok(trace)
}

/// 独立角色输入和状态切换，用于精确选择中断时刻。
pub(super) fn action(a: &Archive, c: &Case) -> Result<Vec<Value>> {
    let mut p = c.player(a, [450, 300, 0], false)?;
    let mut keys = BindingInputContext::default();
    let mut trace = vec![];
    for t in (0..=c.end).step_by(c.step) {
        let mut out = vec![];
        let input = tick(c, &mut p, t, &mut keys, None, &mut out)?;
        p.objects.publish_creations(CONTROL_SEAT, &mut out)?;
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        let mut row = snapshot(c, &mut p, t);
        row["input"] = input;
        row["messages"] = packets(out);
        p.runtime.resources.drain_outputs();
        trace.push(row);
    }
    Ok(trace)
}
