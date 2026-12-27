//! 通过真实触点、两排快捷键和本地状态接收检查续段。保持原 ANI 时钟，不向角色注入动作。
use super::*;
use dnf_game::{
    character::{state::CharacterState, weapon::SwordmanWeapon},
    jobs::player::PlayerCharacter,
};
use dnf_pvf::{Archive, KeyMaterial};

struct Battle {
    player: PlayerCharacter,
    pad: Pad,
    devices: BindingInputContext,
    direct: bool,
    group: usize,
    geometry: [[i32; 3]; ring::GROUPS],
}

impl Battle {
    /// 独立键取普通槽，技能环取扩展槽。两者都从快捷栏读实际技能和键位。
    fn new(a: &Archive, weapon: SwordmanWeapon, skills: &[[u8; 2]], direct: bool) -> Result<Self> {
        let mut player = PlayerCharacter::load_job(a, 0, [0.; 3], weapon.index(), 0, 60, 1)?;
        player.install_skills(a, skills)?;
        player.runtime.network_identity = Some([0x111, 23]);
        let entries = &mut player.runtime.skill_input.entries;
        let slot = entries
            .iter()
            .position(|e| *e == Some(skills[0][0].into()))
            .unwrap();
        let pos = if direct { 0 } else { 8 };
        entries.swap(slot, dnf_protocol::skill::QUICK_SLOTS[pos].into());
        let mut pad = Pad::default();
        pad.layout(Some(layout(Mode::Battle(0))));
        let group = if direct { ring::WHEELS } else { pos / 4 };
        let mut geometry = [[0; 3]; ring::GROUPS];
        geometry[group] = [300, 220, 100];
        let mut battle = Self {
            player,
            pad,
            devices: Default::default(),
            direct,
            group,
            geometry,
        };
        battle.sync();
        assert_eq!(battle.slot().reason, None);
        Ok(battle)
    }

    /// 只读取界面刚同步的那一个槽，不复制职业状态。
    fn slot(&self) -> &ring::Slot {
        self.pad.rings.groups()[self.group].slots[0]
            .as_ref()
            .unwrap()
    }

    /// 采样前与本地收包后都更新控件，复用实际场景的快捷栏同步。
    fn sync(&mut self) {
        self.pad.rings.sync(
            &mut self.player,
            true,
            std::array::from_fn(|i| i as u8),
            self.geometry,
        );
    }

    /// 技能环向上滑动，独立键在原地按下，两者均允许抬手后复用触点编号。
    fn press(&mut self) {
        assert!(self.pad.event(7, Started, Some([300, 220])));
        if !self.direct {
            assert!(self.pad.event(7, Moved, Some([300, 185])));
        }
    }

    /// 保留滑动方向抬手，取消时交付系统的无坐标事件。
    fn release(&mut self, cancel: bool) {
        let point = if self.direct { [300, 220] } else { [300, 185] };
        assert!(self.pad.event(
            7,
            if cancel { Cancelled } else { Ended },
            (!cancel).then_some(point)
        ));
    }

    /// 保存本帧真实状态请求的参数，仍经接收端执行动作切换、计时与冷却。
    fn step(&mut self, now: i32) -> Result<Option<Vec<i32>>> {
        self.sync();
        let p = &mut self.player;
        self.pad
            .sample()
            .bind(&mut self.devices, &p.skill_environment.bindings);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut self.devices, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        let request = p
            .runtime
            .pending_request()
            .filter(|q| q.state != CharacterState::Standing)
            .map(|q| q.arguments.clone());
        p.apply_local_notifications()?;
        self.sync();
        Ok(request)
    }
}

/// 连按须逐段消费，持续按住或在开放帧之前点按不能自动续段，最后一段不能越界。
#[test]
fn triple_slash_touch() -> Result<()> {
    use SwordmanWeapon::{Katana, ShortSword};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for direct in [true, false] {
        for (kind, count) in [(ShortSword, 3), (Katana, 5)] {
            let mut b = Battle::new(&a, kind, &[[8, 1], [27, 1], [13, 7]], direct)?;
            let mut phases = vec![];
            let mut last = 0;
            for now in (10_000..16_000).step_by(16) {
                let open = b
                    .player
                    .runtime
                    .resources
                    .current_motion()
                    .is_some_and(|(_, m)| m.frame.is_some_and(|frame| frame >= 3));
                if phases.is_empty() || (open && phases.len() < count && now - last > 16) {
                    if !phases.is_empty() {
                        assert!(!b.player.runtime.skills.skills[&8].enabled_for_state);
                        assert_eq!(b.slot().reason, None);
                    }
                    b.press();
                    b.release(false);
                    last = now;
                }
                if let Some(args) = b.step(now)? {
                    phases.push(args[0]);
                    assert_eq!(b.slot().remaining_ms, 0);
                }
                if b.player.runtime.action.state == CharacterState::Standing {
                    break;
                }
            }
            assert_eq!(phases, (0..count as i32).collect::<Vec<_>>());
            assert_eq!(b.slot().reason, Some("cooldown"));
            assert_eq!(b.player.usage.counted_skill_uses, count as i32);
        }
        let mut b = Battle::new(&a, ShortSword, &[[8, 1]], direct)?;
        b.press();
        if !direct {
            b.release(false);
        }
        for now in (10_000..12_000).step_by(16) {
            if !direct && now == 10_016 {
                b.press();
                b.release(false);
            }
            if now == 10_320 && !direct {
                b.press();
                b.release(true);
            }
            b.step(now)?;
        }
        assert_eq!(b.player.usage.counted_skill_uses, 1);
        assert_eq!(b.slot().reason, Some("cooldown"));
    }
    Ok(())
}

/// 先测点按自然结束的时间，再在上挑结束前两帧重新按住。不得额外等待技能环首次选技的时间。
#[test]
fn charge_crash_repress() -> Result<()> {
    use SwordmanWeapon::{Blunt, GreatSword};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (kind, mastery) in [(GreatSword, 14), (Blunt, 15)] {
        for direct in [true, false] {
            let mut natural_end = None;
            for (again, early) in [(false, false), (true, true), (true, false)] {
                let mut b = Battle::new(&a, kind, &[[68, 1], [27, 1], [mastery, 7]], direct)?;
                let mut phases = vec![];
                let mut charged = None;
                let mut wave = false;
                assert!(b.slot().charge);
                b.press();
                b.release(false);
                for now in (10_000..15_000).step_by(16) {
                    if again && natural_end == Some(now + 32) {
                        assert_eq!(phases, [0, 1]);
                        assert_eq!(b.slot().reason, None);
                        b.press();
                    }
                    if early && charged == Some(now - 48) {
                        b.release(false);
                    }
                    if let Some(args) = b.step(now)? {
                        phases.push(args[0]);
                        if args[0] == 2 {
                            charged = Some(now);
                        }
                        if args[0] == 3 {
                            assert_eq!(args[1], now - charged.unwrap());
                            if early {
                                assert_eq!(args[1], 48);
                            }
                            assert_eq!(b.slot().reason, Some("cooldown"));
                        }
                    }
                    b.player.advance_particles(&a)?;
                    wave |= b
                        .player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 20030);
                    if b.player.runtime.action.state == CharacterState::Standing {
                        if !again {
                            natural_end = Some(now);
                        }
                        break;
                    }
                }
                assert_eq!(b.player.runtime.action.state, CharacterState::Standing);
                assert_eq!(b.player.usage.counted_skill_uses, 1);
                assert_eq!(wave, again && !early);
                if again {
                    assert_eq!(phases, [0, 1, 2, 3]);
                } else {
                    assert_eq!(phases, [0, 1]);
                }
            }
        }
    }
    Ok(())
}
