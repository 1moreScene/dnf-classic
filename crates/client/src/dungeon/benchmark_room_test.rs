pub(super) const LORIEN: (i32, u16) = (1, 1);

/// 跟随先慢后快的目标跨过寻路格边界。检查两轮主体、绘制器实际取得的 IMG 和脚底投影。
#[test]
fn monster_walk_render() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::dungeon::battle::State;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut canvas = Canvas::desktop()?;
    let (mut room, mut active) = setup_monsters(&mut assets, 0, 1, LORIEN)?;
    let mut font = Font::new(assets.font()?)?;
    let battle = &mut room.combat.battle;
    battle.install_control(active.actor_id, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    room.world.follow_world([x, y]);
    // 固定时钟与种子，巡游首次停步，转入模式 4 后连续追击，保留正式选向和攻击检查。
    active.player.runtime.damage.clock = || 0;
    active.player.runtime.damage.random.borrow_mut().seed = 3650;
    active.player.runtime.attack_enabled = false;
    let mut previous = None;
    // 504B74、501865 的敌方首次选敌门。房间时钟连续，行走动画从切换动作时起算。
    let start = (x / 16 + 1) * 16;
    active.player.runtime.physics.axes[0].position = start as f32;
    active.player.runtime.physics.axes[1].position = y as f32;
    // 5018D5 严格超过 333 毫秒才检查模式。666 进入巡游，999 保持，1000 选敌后转追击。
    for now in [0, 666, 999] {
        battle.update(&mut active.player, room.world.collision_map(), now, &[])?;
        assert_eq!(battle.monsters[0].state, State::Waiting, "t={now}");
        assert_eq!(battle.monsters[0].position()[0], x);
    }
    // 第一段与怪物速度接近，短时同格。随后拉开距离，避免触发近身攻击。
    // 84A161 的模式 4 使移速 300 增至 330。Move.ani 六帧各 100 毫秒，ADA280 以 33% 逐帧截断。
    let frame_ms = 10000 / 33;
    let mut same_cell = false;
    for i in 0..=240 {
        let elapsed = i * 1000 / 60;
        let now = 1000 + elapsed;
        let tx = start + elapsed * 43 / 1000 + (elapsed - 300).max(0) / 20;
        let r = &mut active.player.runtime;
        r.physics.axes[0].position = tx as f32;
        r.physics.axes[1].position = y as f32;
        let frame = (elapsed / frame_ms % 6) as usize;
        for _ in 0..2 {
            room.combat.battle.update(&mut active.player, room.world.collision_map(), now, &[])?;
            let m = &room.combat.battle.monsters[0];
            assert_eq!(m.state, State::Moving, "t={now} x={x} target={tx} pos={:?}", m.position());
            assert_eq!(m.animation.frame, Some(frame), "t={now}");
            assert_eq!(m.animation.frame_start_ms + m.animation.frame_elapsed_ms(), elapsed);
        }
        let mut view = room.scene(&mut assets, &mut font, &active)?;
        if let Some(last) = &previous {
            view.inherit_animations(last)?;
        }
        view.render(&mut assets, &mut font, &mut canvas)?;
        let m = &room.combat.battle.monsters[0];
        same_cell |= m.position()[0] / 16 == tx / 16 && m.position()[1] / 12 == y / 12;
        let [owner, id] = m.identity();
        let body = view.find(&format!("mob-{owner}-{id}-{}", m.body_layer()))?;
        let player = view.players[body.index()].as_ref().context("missing body")?;
        assert_eq!(player.state.frame, frame);
        assert_eq!(player.visual().image.unwrap().1, 11 + frame as i32);
        assert_eq!(view.state(body)?.position, room.world.screen_position(m.position(), Layer::Normal));
        previous = Some(view);
    }
    assert!(same_cell, "未覆盖与移动目标短时同格");
    assert!(room.combat.battle.monsters[0].position()[0] > start);
    Ok(())
}
