//! 50F483 怪物死亡入口和 50E761 的独立计时。结算、实体和纯显示对象各自完成生命周期。
use crate::global::attack::GetCurrentAttackeDamageAct;
use crate::global::object::{IsBoss, IsMyControlObject};
use super::*;
use crate::random::{SeededRandom, interpolate_range};

/// 原版领主和脚本清场走 HP 请求，开发频道的 GM 强制死亡与通知 38 共用倒地入口。
#[derive(Clone, Copy)]
pub(super) enum Sweep {
    Script,
    #[cfg(debug_assertions)]
    Gm,
}

/// 51AE50 的创建参数，拆离怪物后仍能完成整段显示，不再参与碰撞或选敌。
pub struct DeathEffect {
    pub identity: [u16; 2],
    pub at: i32,
    pub position: [i32; 3],
    pub height: i32,
    pub weight: i32,
    pub image: i32,
    pub flags: i32,
    pub action: i32,
}

pub(super) struct Death {
    pub(super) eye: Option<Box<evil_eye::Dying>>,
    pub(super) at: i32,
    pub(super) origin: [i32; 3],
    pub(super) right: bool,
    duration: i32,
    pub(super) action: i32,
    pub(super) finished: bool,
    removed: bool,
    pub(super) last_started: bool,
}

/// 取网络实例号而非模板索引，同一只怪物的每个副本使用相同淡出时长。
pub(super) fn duration(hp: i32, uid: u16) -> i32 {
    let mut random = SeededRandom {
        seed: (hp as u32).wrapping_mul(uid.into()),
    };
    interpolate_range(100., 250., (random.next_value() % 101) as i32, 100) as i32
}

impl Death {
    /// 50B870 的频道外 +170 已完成注销，不进入倒地 ANI；保留 +168 的一次领取位。
    pub(super) fn retired(m:&Monster,now:i32)->Self {
        Self {eye:None,at:now,origin:m.position(),right:m.right,duration:0,action:0,
            finished:true,removed:false,last_started:true}
    }

    /// 50F5D3 取最大生命乘网络实例号作为显式种子，92B830 取余后由 BC7400 插值。
    pub(super) fn new(m: &Monster, now: i32) -> Self {
        let duration = duration(m.max_hp(), m.identity()[1]);
        Self {
            eye: None,
            at: now,
            origin: m.position(),
            right: m.right,
            duration,
            // 4CCBCB 倒地恢复传 1，4CBF49 无倒地动作的怪物传 2。
            action: if m.data.down.is_some() { 1 } else { 2 },
            finished: false,
            removed: false,
            last_started: false,
        }
    }

    /// 4BE55D…4BE5D1 由 ATK 决定直接死亡参数，方向仍沿用实际碰撞源的 +338。
    pub(super) fn hit(&mut self, attack: &AttackInfo, direction: MovementDirection) {
        if GetCurrentAttackeDamageAct(attack) != 0 {
            self.action = if attack.push_aside >= 150 || attack.knuck_back == 1 {
                if direction == MovementDirection::Left {
                    4
                } else {
                    3
                }
            } else if attack.lift_up >= 400 {
                5
            } else {
                2
            };
        }
    }

    /// 50E886 按死亡时钟的最后 100 毫秒改变主体与所有装备层的不透明度。
    fn alpha(&self, now: i32) -> u8 {
        if self.eye.is_some() {
            // 7FFE46 的颜色只写第二次绘制，主体仍使用原帧颜色。
            return 255;
        }
        let left = self.duration.saturating_sub(now.wrapping_sub(self.at));
        interpolate_range(0., 255., left, 100) as u8
    }
}

impl Battle {
    /// 51F313 → 504B7A…504CDD。在登记新怪时检查生命，不依赖控制权分配和 127 清场时序。
    pub(super) fn check_spawn_after_boss(&self, monster: &mut Monster) -> Result<()> {
        if !self.boss_room || monster.team() == 0 || IsBoss(monster.info.monster_type) {
            return Ok(());
        }
        // +400 查死亡标志。领主仍在淡出或等待频道 38 时已经不再保护新怪。
        if self.monsters.iter().any(|m| {
            IsBoss(m.info.monster_type) && m.hp > 0 && m.death.is_none() && !m.acknowledged
        }) || self.apcs.iter().any(|a| {
            IsBoss(a.info.monster_type) && !a.player.runtime.hp.dead && !a.acknowledged
        }) {
            return Ok(());
        }
        // 7AE9D0 沿人物来源回溯。地图机关本身没有人物归属，控制席位不能代替来源。
        if let Some(owner) = monster.source().and_then(|id| self.attack_owner(id)) {
            let team = self.roster.group(owner).or_else(|| {
                self.apcs.iter().find(|a| a.identity() == [0x111, owner]).map(|a| a.team)
            });
            if team == Some(0) {
                return Ok(());
            }
        }
        if monster.master() == Some(self.roster.local) {
            let hp = monster.requested_hp(0, monster.last.unwrap_or(monster.created))?;
            if hp > 0 {monster.hp=hp; return Ok(())}
        } else if !monster.resurrected && monster.data.resurrection_blast.is_some() {
            return Ok(());
        }
        monster.die()?;
        // +410 的第二项是本机角色。只有地图登记行由实际控制者提交 42。
        if monster.is_map_monster() && monster.master() == Some(self.roster.local) {
            monster.killer = Some(self.roster.local);
        }
        Ok(())
    }

    /// 4C3F1A 只在最后一个敌对领主死亡时启动。远端先收到 38 时用对象坐标补足未收到的接触点。
    pub fn final_strike(&self, now: i32) -> Option<[i32; 3]> {
        let mut last = None;
        for m in self.monsters.iter().filter(|m| m.map_boss()) {
            if m.hp > 0 {
                return None;
            }
            let age = now.wrapping_sub(m.death.as_ref()?.at);
            if last.is_none_or(|(previous, _)| age <= previous) {
                last = Some((age, m.contact.unwrap_or_else(|| m.position())));
            }
        }
        last.map(|(_, position)| position)
    }

    /// 4350A6 → 51D230。最后一个领主通过频道校验后，各控制端各自驱动敌方存活对象死亡。
    pub fn boss_checked(&mut self, uid: u16, last: bool) -> Result<()> {
        ensure!(
            self.monsters
                .iter()
                .any(|m| m.map_boss() && m.info.monster_unique_id == uid)
                ||self.apcs.iter().any(|a|a.hostile()&&crate::combat::is_boss(a.info.monster_type) && a.info.monster_unique_id==uid),
            "unknown boss check"
        );
        if last {
            self.sweep(Sweep::Script)?;
            // 435152 → 422D80 把当前房间全部领主死亡标志送到 6FF2D0 和 7076B9。
            for m in &mut self.monsters {
                m.boss_checked_desperado();
            }
            for a in &mut self.apcs {
                a.player.runtime.close_desperado_actor();
            }
        }
        Ok(())
    }

    /// 已释放的条件怪才在场景中。保留未打开的容器、后续深渊波次和友方召唤。
    #[cfg(debug_assertions)]
    pub fn gm_clear_enemies(&mut self) -> Result<()> {
        self.sweep(Sweep::Gm)
    }

    /// 51D2C7 按队伍筛选，510BE8 创建的敌方召唤物也有 211h 类型位。
    fn sweep(&mut self, cause: Sweep) -> Result<()> {
        let local = self.roster.local;
        for a in &mut self.apcs {
            if !a.hostile()
                || !IsMyControlObject(&a.player.runtime)
                || a.acknowledged
                || a.player.runtime.hp.dead
            {
                continue;
            }
            let killer = match cause {
                Sweep::Script if !IsBoss(a.info.monster_type) => u16::MAX,
                #[cfg(debug_assertions)]
                Sweep::Gm if a.summoned.is_some() || a.info.is_box_monster != 0 => local,
                _ => continue,
            };
            a.player.runtime.assign_hp(0, true);
            a.killer = Some(killer);
        }
        for m in &mut self.monsters {
            let target = match cause {
                Sweep::Script => m.team() == 100 && !m.map_boss(),
                #[cfg(debug_assertions)]
                Sweep::Gm => m.hostile && (!m.is_map_monster() || m.info.is_box_monster != 0),
            };
            if target && m.hp > 0 && !m.acknowledged {
                m.control.pending_sweep = Some(cause);
                if m.master() == Some(local) {
                    m.finish_sweep()?;
                }
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 4C1650、50165C、50B9CF。控制端实际扣到零时，地图行没有角色归属也须提交一次 42。
    /// None 仍用于未发生本地击杀或无需频道确认的无主召唤物。FFFF 不参与伤害和评分计算。
    pub(super) fn record_lethal_hit(&mut self, owner: Option<u16>) {
        self.killer = owner.or(self.control.attacker).or_else(|| self.is_map_monster().then_some(u16::MAX));
    }

    /// 原频道外立即移除不生成死亡动作、死亡特效或末动作，独立发射物继续由原世界推进。
    pub(super) fn retire_immediately(&mut self,now:i32)->Result<()> {
        ensure!(!self.is_map_monster(),"immediate removal requires a non-channel monster");
        if self.acknowledged {return Ok(())}
        self.death=Some(Death::retired(self,now));
        self.hp=0;self.acknowledged=true;self.consumed=true;self.killer=None;
        self.act_movement=None;self.last=Some(now);
        Ok(())
    }

    /// 51D2E8 先标记，51D46B 再查控制权。交接期间收到的清场在首次接管时执行。
    pub(super) fn finish_sweep(&mut self) -> Result<()> {
        if let Some(cause) = self.control.pending_sweep.take()
            && self.hp > 0 && !self.acknowledged
        {
            let killer = match cause {
                Sweep::Script => {
                    let hp = self.requested_hp(0, self.last.unwrap_or(self.created))?;
                    if hp > 0 {
                        self.hp = hp;
                        return Ok(());
                    }
                    u16::MAX
                }
                // 条件怪仍须由控制席提交 42。频道按本房的成员、归属和存活表核验。
                #[cfg(debug_assertions)]
                Sweep::Gm => self.master().context("missing GM sweep controller")?,
            };
            self.die()?;
            // 只有地图登记对象上报频道 42，召唤物仍由 finish_summons 发 17。
            if self.is_map_monster() {
                self.killer = Some(killer);
            }
        }
        Ok(())
    }

    /// 当前普通 MAP 的领主判断与房间生成、频道登记共用类型三。
    pub fn map_boss(&self) -> bool {
        self.is_map_monster() && self.hostile && IsBoss(self.info.monster_type)
    }

    /// 4C3EB0 在死亡开始时发起检查，不等 50E979 淡出结束。
    pub fn needs_boss_check(&self) -> bool {
        self.map_boss() && self.hp == 0 && self.killer.is_some() && !self.acknowledged
    }

    /// 50E979 到期只触发一次，0C、05、38 的任意到达顺序都不能重启该时钟。
    pub(super) fn advance_death(&mut self, now: i32, events: &mut Vec<DeathEffect>) {
        let Some(d) = &mut self.death else { return };
        if d.finished || d.eye.is_some() || self.hp > 0 || now.wrapping_sub(d.at) < d.duration {
            return;
        }
        d.finished = true;
        if let Some([_, image, disabled]) = self.data.die_effect
            && d.action != 0
        {
            let (at, action) = (d.at.wrapping_add(d.duration), d.action);
            events.push(DeathEffect {
                at,
                position: self.position.map(|x| x as i32),
                height: self.hit_height(),
                weight: self.data.weight,
                image,
                flags: !disabled,
                action,
                identity: self.identity(),
            });
        }
    }

    /// 42D406 请求移除后，51DB25 先向本体派发 +168。地图行保留用于频道查询，回调只能领取一次。
    pub(super) fn take_removal(&mut self) -> bool {
        if !self.acknowledged || self.hp > 0 {
            return false;
        }
        let Some(death) = &mut self.death else { return false };
        let removed=death.finished && !std::mem::replace(&mut death.removed, true);
        if removed {
            self.doll_removed();
            // 824B90 仅在通知参数等于自身时额外发声，重复的 38 不得重放。
            if crate::passive_object::native_rtti::naias_shisuke(self.info.monster_index.into()) {
                self.native.sound_groups.push((-1, Some("WATERSOUL_DIE")));
            }
            if self.golem.is_some(){self.native.sounds.push("STONE_DIE");}
        }
        removed
    }

    /// 50F61D 参数零跳过效果。状态 13 的主动注销独立于普通击杀。
    pub(super) fn death_ready(&self) -> bool {
        !self.held_by_desperado() && self.death.as_ref().is_none_or(|d| d.finished)
    }

    /// 死亡不透明度只影响绘制，门和掉落仍等频道的 38。
    pub fn alpha(&self) -> u8 {
        // 82B270 进入状态 5 后将主体置空，另交给场景播放独立死亡动画。
        if self.state == State::Down && (self.data.lower_spirit.is_some() || self.data.spirit_death.is_some()) {return 0;}
        match &self.death {
            Some(d) if d.finished => 0,
            Some(d) => d.alpha(self.last.unwrap_or(d.at)),
            None => self.camouflage_alpha(),
        }
    }
}

use crate::particle_scene::{GraphicSource, ParticleScene};
pub(super) const SMOKE: &str = "monster/common/particle/monsterdiesmoke.ptl";

/// 8002BA 和 880E84 从同一重量区间插值发射频率与创建范围，首帧延迟由各创建者提供。
pub(super) fn smoke_source(base: &GraphicSource, weight: i32, delay: i32) -> Arc<GraphicSource> {
    let mut smoke = base.clone();
    let weight = weight.clamp(30_000, 170_000) - 30_000;
    let width = interpolate_range(50., 150., weight, 140_000) as i32;
    let d = smoke.parameters();
    d.area = [width, width * 2, width];
    d.frequency = Some(interpolate_range(20., 60., weight, 140_000) as f32);
    smoke.first_delay(delay);
    Arc::new(smoke)
}

const FLASH: &str = "monster/common/animation/monsterdieflash.ani";

/// 44EF81 和 880FF2 取公共素材，房间拥有所有已分离的粒子及其独立时间轴。
pub struct DeathScene {
    piece: Arc<GraphicSource>,
    blood: Arc<GraphicSource>,
    smoke: Arc<GraphicSource>,
    flash: Arc<AnimationClip>,
    pub scene: ParticleScene,
}

impl DeathScene {
    /// 普通显示分支的三份 PTL 及一次性闪光共用 PVF。复用原 PTL 的重力、落地与生存期。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self {
            piece: crate::global::particle::CreateParticleCreater(pvf, "monster/common/particle/monsterdiepiece.ptl")?,
            blood: crate::global::particle::CreateParticleCreater(pvf, "monster/common/particle/monsterdieblood.ptl")?,
            smoke: crate::global::particle::CreateParticleCreater(pvf, SMOKE)?,
            flash: Arc::new(AnimationClip::from_animation(&Animation::parse(
                &pvf.read(FLASH)?,
            )?)?),
            scene: ParticleScene::default(),
        })
    }

    /// 50F77F 读取退出前保存的 +15C。50F6EB 对禁用掩码取反，四个分支互相独立。
    pub fn emit(&mut self, event: &DeathEffect) -> Result<()> {
        let mut center = event.position;
        center[2] += event.height / 2;
        // 880E84…880F18 限制重量。BC7400 使用首末端点之间的线性插值。
        let weight = event.weight.clamp(30_000, 170_000) - 30_000;
        let value = |a, b| interpolate_range(a, b, weight, 140_000);
        let width = value(50., 150.) as i32;
        let area = [width, width * 2, width];
        if event.flags & 8 != 0 {
            self.scene.animation(FLASH, &self.flash, center, event.at)?;
        }
        if event.flags & 2 != 0 {
            let mut blood = (*self.blood).clone();
            let d = blood.parameters();
            d.area = area;
            d.max_count = value(8., 20.) as i32;
            self.scene.emit_graphics(Arc::new(blood), center, event.at);
        }
        if event.flags & 1 != 0 && event.image > 0 {
            let mut piece = (*self.piece).clone();
            let d = piece.parameters();
            d.area = area;
            d.max_count = value(10., 30.) as i32;
            // 8815B4…88163C 对应向两侧、沿命中方向、垂直向上的三种发射方式。
            let (speed, tilt, angle) = match event.action {
                1 | 2 => (400, 0, 100),
                3 => (700, 70, 40),
                4 => (700, -70, 40),
                5 => (800, 0, 10),
                _ => anyhow::bail!("unknown monster death action"),
            };
            crate::global::particle::SetSpeedToMoveParticle(d, 2, speed);
            d.rotation[1] = tilt;
            d.angle = [angle; 2];
            piece.replace_images(
                format!("Monster/Common/m{:04}.img", event.image),
                4,
                value(0.5, 1.) as f32,
            );
            self.scene.emit_graphics(Arc::new(piece), center, event.at);
        }
        if event.flags & 4 != 0 {
            let smoke = smoke_source(&self.smoke, event.weight, value(1000., 2000.) as i32);
            center[2] = 30;
            self.scene
                .emit_graphics(smoke, center, event.at.wrapping_add(100));
        }
        Ok(())
    }

    /// 纯显示粒子没有战斗对象或命中消费者，换房时连同场景一起释放。
    pub fn advance(&mut self, now: i32, quality: usize) -> Result<()> {
        self.scene.quality = quality;
        self.scene
            .advance_instances(&mut ObjectWorld::default(), now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 对照 Python 在原映像执行出的时长、发射范围、速度、倾角和单精度缩放。
    #[test]
    fn native_death_samples() -> Result<()> {
        let samples: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../docs/resources/evidence/monster-death.json"
        ))?;
        for row in samples["delay"].as_array().unwrap() {
            let [hp, uid, expected]: [i32; 3] = serde_json::from_value(row.clone())?;
            assert_eq!(duration(hp, uid as u16), expected);
            let death = Death {
                eye: None,
                at: 0,
                origin: [0; 3],
                right: false,
                duration: expected,
                action: 1,
                finished: false,
                removed: false,
                last_started: false,
            };
            assert_eq!(death.alpha(expected - 50), 127);
            assert_eq!(death.alpha(expected), 0);
        }
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        for (i, row) in samples["pieces"].as_array().unwrap().iter().enumerate() {
            let [action, weight, speed, tilt, count, area, spread, scale]: [i32; 8] =
                serde_json::from_value(row.clone())?;
            let event = DeathEffect {
                identity: [0; 2],
                at: 0,
                position: [500, 180, 0],
                height: 60,
                weight,
                image: 1,
                flags: 1,
                action,
            };
            let mut effects = DeathScene::load(&pvf)?;
            effects.emit(&event)?;
            effects.advance(0, 2)?;
            assert_eq!(effects.scene.particles.len(), count as usize);
            for p in &effects.scene.particles {
                let d = &p.document;
                assert_eq!(d.axes[2].first, [speed; 2]);
                assert_eq!(d.rotation[1], tilt);
                assert_eq!(d.area, [area, area * 2, area]);
                assert_eq!(d.angle, [spread; 2]);
                assert_eq!(p.scale.to_bits(), scale as u32);
                assert!(
                    p.image
                        .as_ref()
                        .is_some_and(|(path, index)| path == "Monster/Common/m0001.img"
                            && (0..4).contains(index))
                );
            }
            let life = effects.scene.particles[0].document.life.unwrap();
            effects.advance(life, 2)?;
            assert!(effects.scene.particles.is_empty());
            // 首行是洛兰哥布林，按与原映像相同的评分逐批核对实际替换图像的数量。
            if i == 0 {
                for sample in samples["piece_bursts"].as_array().unwrap() {
                    let (grade, score, expected): (usize, f32, usize) =
                        serde_json::from_value(sample.clone())?;
                    let mut effects = DeathScene::load(&pvf)?;
                    let frame = crate::particle_quality::EffectFrame {
                        grade,
                        score,
                        origins: Some([[0; 2]; 4]),
                        ..Default::default()
                    };
                    effects.scene.configure(frame, &Default::default());
                    effects.emit(&event)?;
                    effects.advance(0, grade)?;
                    assert_eq!(effects.scene.particles.iter().filter(|p| p.image.is_some()).count(), expected);
                }
            }
        }
        Ok(())
    }
}
