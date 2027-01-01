//! CNAuraMasterATDFSPEEDUpFather 和 CNAuraMasterChilling 的挂接、扫描与绘制。
use crate::global::animation::{IsEnd, ProcAnimation};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::character::equipment_effects::{AuraActor, scan_members};
use crate::passive_object::EffectClip;
use std::collections::BTreeSet;

pub(in crate::dungeon::battle) enum Definition {
    Father(EffectClip),
    Minion([EffectClip; 3]),
    Chilling([EffectClip; 2]),
}

impl Definition {
    /// D4AAE8、D4AD10/D4AD70/D4ACB0 和 E79440。后两份冰盾动画按 5E5CFE 的格式串取得。
    pub(in crate::dungeon::battle) fn load(pvf: &Archive, id: u16) -> Result<Option<Box<Self>>> {
        let clip = |path| EffectClip::load(pvf, path);
        Ok(Some(Box::new(if native_rtti::zealot_father(id) {
            Self::Father(clip("common/etc/animation/aura/battleauramaster.ani")?)
        } else if matches!(id, 260 | 264) {
            Self::Minion([
                clip("common/etc/animation/aura/battleauraminions.ani")?,
                clip("common/etc/animation/aura/battleauraminion.ani")?,
                clip("common/etc/animation/aura/battleauraminione.ani")?,
            ])
        } else if native_rtti::sharedo(id) {
            Self::Chilling([
                clip("monster/goblin/animation_islandgoblin/chillingaura.ani")?,
                clip("monster/goblin/animation_islandgoblin/chillingauradamage.ani")?,
            ])
        } else if matches!(id, 50009 | 56414) {
            Self::Chilling([
                clip("monster/soceress/animation_keraha/chillingaura.ani")?,
                clip("monster/soceress/animation_keraha/chillingauradamage.ani")?,
            ])
        } else {
            return Ok(None);
        })))
    }
}

#[derive(Default)]
pub(in crate::dungeon::battle) struct Instance {
    last: Option<i32>,
    members: BTreeSet<[u16; 2]>,
    body: Option<(&'static str, CNRDAnimation)>,
    damage: Option<(&'static str, CNRDAnimation)>,
    stage: usize,
    chilling: bool,
    sharedo: Option<Sharedo>,
}

/// +3020 与 +3054 是独立计时器。冰盾被再次施加时保留首次开启的周期。
struct Sharedo {
    cycle: i32,
    attached: i32,
    looping: bool,
}
impl Instance {
    /// 577CF0 以起手、持续、结束三支 ANI 轮换，只有退出动画结束才使附加失效。
    fn minion(&mut self, clips: &[EffectClip; 3], now: i32) -> Result<bool> {
        if let Some((_, clock)) = &self.body
            && IsEnd(clock)
        {
            if self.stage == 2 {
                self.body = None;
                return Ok(false);
            }
            if self.stage == 0 {
                self.start(&clips[1], 1, now)?
            }
        }
        Ok(true)
    }
    /// 每个实例自行持有动画时钟，换攻击动作不重播。
    fn start(&mut self, clip: &EffectClip, stage: usize, now: i32) -> Result<()> {
        self.body = Some((clip.path, clip.start(now)?));
        self.stage = stage;
        Ok(())
    }
}

impl Monster {
    /// 8334E0 仅在第二项切入零时替换自己施加的附加，+6E0 对该类是空函数。
    pub(in crate::dungeon::battle) fn zealot_condition(&mut self, columns: [i32; 2]) {
        if columns[1] == 0 && native_rtti::keraha(self.info.monster_index) {
            // 83A235、83A271 的第二列切入零。83A321 直接请求，随后固定重开 1E91 音组。
            self.request_speech(24, Some(2), false);
            self.chilling_sound(0x1e91);
            self.native.keraha_loop = true;
            return;
        }
        if columns[1] != 0 || !matches!(self.info.monster_index, 50009 | 56414) {
            return;
        }
        self.native.aura = Some(Box::new(Instance {
            chilling: true,
            ..Default::default()
        }));
        self.chilling_sound(0xaa);
    }

    /// 8334E0 与 84FC9F 同样先播放开启声，再停止并重启自身音组。
    fn chilling_sound(&mut self, group: i32) {
        self.native.sounds.push("SHIELD_ICE");
        self.native.sound_groups.extend([(group, None), (group, Some("WINDSHIELD_LOOP"))]);
    }

    /// 84FBB0 只首次启动周期。84EFD5 定时重开时，两个时钟一起从本次更新时间起算。
    pub(in crate::dungeon::battle) fn start_sharedo_chilling(&mut self, now: i32, renew: bool) {
        let aura = self.native.aura.get_or_insert_with(Default::default);
        let cycle = aura.sharedo.as_ref().filter(|_| !renew).map_or(now, |s| s.cycle);
        aura.sharedo = Some(Sharedo { cycle, attached: now, looping: true });
        aura.chilling = true;
        aura.body = None;
        aura.damage = None;
        self.request_speech(24, Some(2), false);
        self.chilling_sound(0xdbd);
    }

    /// 84EF09、84F00C 严格超过周期才重挂或停声。+3C 的 10000 毫秒只限制附加本身。
    fn advance_sharedo_chilling(&mut self, now: i32) {
        let Some(aura) = self.native.aura.as_mut() else { return };
        let Some(timer) = &mut aura.sharedo else { return };
        if now.wrapping_sub(timer.cycle) > 15000 {
            self.start_sharedo_chilling(now, true);
            return;
        }
        let age = now.wrapping_sub(timer.attached);
        if age >= 10000 {
            aura.chilling = false;
            aura.body = None;
            aura.damage = None;
        }
        if timer.looping && age > 5000 {
            timer.looping = false;
            self.request_speech(24, Some(3), false);
            self.native.sound_groups.push((0xdbd, None));
        }
    }

    /// 834B48、83329B 在死亡和自身移除两条路径停止第 170 组。
    pub(in crate::dungeon::battle) fn stop_chilling(&mut self) {
        if std::mem::take(&mut self.native.keraha_loop) {
            self.native.sound_groups.push((0x1e91, None));
        }
        if self.native.aura.as_ref().is_some_and(|a| a.sharedo.is_some()) {
            // 84F50F、84E7F6 在死亡和自身注销时停止同一音组。
            self.native.sound_groups.push((0xdbd, None));
            self.native.aura = None;
        } else if self.chilling() {
            self.native.sound_groups.push((0xaa, None));
            self.native.aura = None;
        }
    }

    /// 578200 的 21h 将施术者自身加入范围，5E5BE0 的两个防御倍率同时增加 2−1。
    pub(in crate::dungeon::battle) fn chilling(&self) -> bool {
        self.native.aura.as_ref().is_some_and(|s| s.chilling)
    }

    /// 9447B5 → 946D55 → 5E5AF0。接触必重播受击动画，冰冻只在两侧控制权均在本机时抽取。
    pub(in crate::dungeon::battle) fn chilling_contact(
        &mut self,
        now: i32,
        controlled: bool,
        target: Option<u32>,
        player: &PlayerCharacter,
    ) -> Result<Option<crate::attack::AttackActiveStatus>> {
        if !self.chilling() {
            return Ok(None);
        }
        let Some(Definition::Chilling(clips)) =
            self.data.native_aura.as_deref()
        else {
            return Ok(None);
        };
        if let Some(aura) = &mut self.native.aura {
            aura.damage = Some((clips[1].path, clips[1].start(now)?));
        }
        let Some(flags) = target.filter(|_| controlled) else {
            return Ok(None);
        };
        let mut slot = crate::character::active_status::ActiveStatus::Freeze.parameters(
            &player.runtime.resources.statuses.table,
            7,
            flags,
        );
        slot.probability = 7.;
        Ok(Some(slot))
    }

    /// 833E23 到 833E6E 在第五次受击时停掉 +3010，即使还有狂暴，BC3B90 也返回零。
    pub(in crate::dungeon::battle) fn barrier_hit(&mut self) {
        if self.native.barrier > 0 {
            self.native.barrier -= 1;
            if self.native.barrier == 0 {
                self.native.tint_since = None;
            }
        }
    }

    /// 832EA0 先写狂暴色，再写屏障色。两种状态共用 +3010，只影响主体。
    pub(in crate::dungeon::battle) fn zealot_color(&self) -> Option<[u8; 4]> {
        if !self.native.berserk && self.native.barrier == 0 {
            return None;
        }
        let elapsed = self.native.tint_since.map_or(0, |t| {
            self.last.unwrap_or(self.created).wrapping_sub(t).max(0)
        });
        let phase = crate::animation::triangle_phase(elapsed as u64, 500).ok()?;
        let alpha = GetUniformVelocity(50., 150., phase as i32, 500) as u8;
        Some(if self.native.barrier > 0 {
            [0, 0, 255, alpha]
        } else {
            [255, 0, 0, alpha]
        })
    }

    /// 577BD0 和 5E5B70 的主体与受击动画共享场景坐标，但不生成额外判交框。
    pub(in crate::dungeon::battle) fn zealot_layers(
        &self,
    ) -> impl Iterator<Item = (&str, &CNRDAnimation)> {
        self.native
            .aura
            .iter()
            .flat_map(|a| a.body.iter().chain(a.damage.iter()))
            .filter(|(_, c)| !IsEnd(c))
            .map(|(p, c)| (*p, c))
    }
}

impl Battle {
    /// 834180 的 12h 范围只允许 5E39A0 确认的两个同队模板。退出用成员表差集，注销立即撤销。
    pub(in crate::dungeon::battle) fn advance_zealot_auras(&mut self, now: i32) -> Result<()> {
        if !self
            .monsters
            .iter()
            .any(|m| m.native.aura.is_some() || native_rtti::zealot_father(m.info.monster_index))
        {
            return Ok(());
        }
        let actor = |m: &Monster| AuraActor {
            identity: m.identity(),
            team: m.team(),
            position: m.position(),
            excluded: m.hp <= 0,
        };
        let actors: Vec<_> = self
            .monsters
            .iter()
            .filter(|m| m.active() && !m.acknowledged && matches!(m.info.monster_index, 260 | 264))
            .map(actor)
            .collect();
        let mut events = vec![];
        for m in &mut self.monsters {
            let here = actor(m);
            let active = m.active() && !m.acknowledged && m.hp > 0;
            if !active {
                m.stop_chilling();
            } else if m.native.aura.is_some() {
                m.advance_sharedo_chilling(now);
            }
            let Some(def) = m.data.native_aura.as_deref() else {
                continue;
            };
            if let Definition::Father(clip) = def {
                if active && m.native.aura.is_none() {
                    let mut state = Box::<Instance>::default();
                    state.start(clip, 0, now)?;
                    m.native.aura = Some(state);
                }
                if let Some(s) = &mut m.native.aura {
                    let old = s.members.clone();
                    if active {
                        scan_members(
                            &mut s.last,
                            &mut s.members,
                            now,
                            500,
                            300,
                            here,
                            &actors,
                            false,
                        );
                    } else {
                        s.members.clear();
                    }
                    events.extend(old.difference(&s.members).map(|id| (*id, false)));
                    events.extend(s.members.difference(&old).map(|id| (*id, true)));
                    if !active {
                        m.native.aura = None;
                    }
                }
            }
            let Some(s) = &mut m.native.aura else {
                continue;
            };
            if let Definition::Chilling(clips) = def
                && s.chilling && s.body.is_none()
            {
                s.start(&clips[0], 0, now)?;
            }
            for (_, clock) in s.body.iter_mut().chain(s.damage.iter_mut()) {
                ProcAnimation(clock, now)?;
            }
            if let Definition::Minion(clips) = def
                && (!active || !s.minion(clips, now)?)
            {
                m.native.battle_aura = false;
                m.native.aura = None;
            }
        }
        for (id, enter) in events {
            let Some(m) = self
                .monsters
                .iter_mut()
                .find(|m| m.identity() == id && !m.acknowledged && m.hp > 0)
            else {
                continue;
            };
            let Some(Definition::Minion(clips)) =
                m.data.native_aura.as_deref()
            else {
                continue;
            };
            if enter && !m.native.battle_aura {
                let mut state = Box::<Instance>::default();
                state.start(&clips[0], 0, now)?;
                m.native.aura = Some(state);
                m.native.battle_aura = true;
                m.native.sounds.push("AURA_POWER_SET");
            } else if !enter
                && let Some(s) = &mut m.native.aura
                && s.stage != 2
            {
                s.start(&clips[2], 2, now)?;
            }
        }
        Ok(())
    }
}
