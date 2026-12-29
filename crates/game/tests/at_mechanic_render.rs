//! 同一帧推进一名或两名女机械师的 79 → 96。采样真实对象和轨迹回调，像素验收另由客户端负责。
use anyhow::Result;
use dnf_game::{
    character::{movement::MovementDirection, state::CharacterState},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_pvf::Archive;
use std::{collections::BTreeSet, time::Instant};

struct Caster {
    player: PlayerCharacter,
    keys: BindingInputContext,
    right: bool,
    trigger: Option<i32>,
    seen: [BTreeSet<u32>; 3],
}

impl Caster {
    /// 让两个独立角色使用不同网络身份和相反朝向。每个角色以真实技能栏和背包发起施放。
    fn new(pvf: &Archive, id: u16, right: bool) -> Result<Self> {
        let mut player = PlayerCharacter::load_job(
            pvf,
            5,
            [if right { 500. } else { 900. }, 300., 0.],
            0,
            0,
            60,
            3,
        )?;
        player.install_skills(pvf, &[[79, 5], [80, 5], [81, 7], [95, 1], [96, 1]])?;
        let owner = [0x111, id];
        player.runtime.network_identity = Some(owner);
        player.skill_environment.network_identity = Some(owner);
        player.runtime.controlling = true;
        player.runtime.physics.locally_controlled = true;
        player.runtime.damage.clock = || 0;
        player.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        player.runtime.skill_input.entries.fill(None);
        player.runtime.skill_input.entries[0] = Some(79);
        player.runtime.skill_input.entries[1] = Some(96);
        player
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        player.particles.set_effect_rate(2);
        player.objects.install_scene(owner, false, [].into());
        Ok(Self {
            player,
            keys: Default::default(),
            right,
            trigger: None,
            seen: Default::default(),
        })
    }

    /// 等待科罗纳创建和站立恢复后再发动 96，两个角色都使用空场的自然锁定超时分支。
    fn update(&mut self, pvf: &Archive, now: i32) -> Result<()> {
        let p = &mut self.player;
        if self.trigger.is_none()
            && p.runtime.action.state == CharacterState::Standing
            && p.objects
                .instances
                .iter()
                .any(|o| o.definition.index == 22247 && !o.dead)
        {
            self.trigger = Some(now + 240);
        }
        for (i, pressed) in [now == 20, self.trigger == Some(now)]
            .into_iter()
            .enumerate()
        {
            self.keys
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[i], pressed);
        }
        let held = p
            .skill_environment
            .bindings
            .sample(&mut self.keys, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        p.objects.advance(now, p.runtime.position(), true)?;
        p.advance_particles(pvf)?;
        Ok(())
    }

    /// 跟随 ActorView 调用真实的 CNDrawFootprint 和 CNDrawTail，读取提交值但不重复生成动画。
    fn gather(&mut self, now: i32, counts: &mut [usize; 7]) -> Result<()> {
        let p = &self.player;
        counts[2] += p.particles.particles.len();
        counts[3] += p.particles.generator_count_with_objects(&p.objects);
        counts[4] += p.objects.effects.len();
        for o in p.objects.instances.iter().filter(|o| !o.dead) {
            counts[0] += 1;
            counts[1] += o.attached.len();
            let slot = match o.definition.index {
                22269 => 0,
                22271 => 1,
                22272 => 2,
                _ => continue,
            };
            self.seen[slot].insert(o.id);
            if slot == 0 {
                assert_eq!(o.motion.right, self.right);
            }
            o.draw_g0_tail(p.particles.quality, now, |_, a| {
                assert!(slot != 0);
                counts[4 + slot] += 1;
                std::hint::black_box((a.position, a.animation.frame, a.animation.rotation));
                Ok(())
            })?;
        }
        Ok(())
    }
}

/// 每帧统计两名角色合计值再取峰值。时间不包含角色初始化、资源加载准备和结果写出。
#[test]
fn at_mechanic_two_casters() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for n in 1..=2 {
        let mut casters = (0..n)
            .map(|i| Caster::new(&pvf, 11 + i, i == 0))
            .collect::<Result<Vec<_>>>()?;
        let mut peak = [0; 7];
        let mut rows = Vec::new();
        for now in (0..=25000).step_by(20) {
            let mut counts = [0; 7];
            let start = Instant::now();
            for caster in &mut casters {
                caster.update(&pvf, now)?;
            }
            let next = Instant::now();
            for caster in &mut casters {
                caster.gather(now, &mut counts)?;
            }
            let draw = next.elapsed().as_nanos();
            let update = next.duration_since(start).as_nanos();
            rows.push((now, counts, update, draw));
            for (high, x) in peak.iter_mut().zip(counts) {
                *high = (*high).max(x);
            }
            if counts == [0; 7] && casters.iter().all(|c| !c.seen[2].is_empty()) {
                break;
            }
        }
        assert_eq!(rows.last().unwrap().1, [0; 7]);
        for c in &casters {
            assert_eq!(c.seen.each_ref().map(BTreeSet::len), [1, 24, 12]);
        }
        assert!(peak.iter().all(|v| *v >= n as usize));
        let update = rows.iter().map(|r| r.2).sum::<u128>() / rows.len() as u128;
        let draw = rows.iter().map(|r| r.3).sum::<u128>() / rows.len() as u128;
        eprintln!(
            "96 x{n} 更新 {} 次，峰值 {peak:?}，平均每帧更新 {update} ns，轨迹和统计 {draw} ns",
            rows.len()
        );
        if let Some(dir) = std::env::var_os("DNF_AT_MECHANIC_STATS") {
            use std::io::{BufWriter, Write};
            let path = std::path::Path::new(&dir);
            std::fs::create_dir_all(path)?;
            let mut out =
                BufWriter::new(std::fs::File::create_new(path.join(format!("96-{n}.csv")))?);
            writeln!(
                out,
                "ms,objects,layers,particles,emitters,effects,smoke,laser,update_ns,callback_ns"
            )?;
            for (now, [a, b, c, d, e, f, g], u, v) in rows {
                writeln!(out, "{now},{a},{b},{c},{d},{e},{f},{g},{u},{v}")?;
            }
            out.flush()?;
        }
    }
    Ok(())
}
