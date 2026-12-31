//! 70F621…70F899 的直射弹与 67B020 的延时火焰爆炸分属不同的 15。
use crate::jobs::constants::job;
use crate::global::object::{GetDirection, IsMyControlObject, getJob};
use crate::global::skill::{GetIntData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::passive_object::{AimCone, AimTarget, Projectile, heavy::SteyrClips};
use dnf_protocol::peer::ParticleMovement;

pub(in crate::jobs) struct Steyr {
    female: bool,
    gun: Projectile,
    clips: Arc<SteyrClips>,
    pub(in crate::jobs) targets: Vec<AimTarget>,
    pub(in crate::jobs) pending: std::sync::atomic::AtomicBool,
}

impl Steyr {
    /// 70F795 的 15 保留 PTL 的落地方式。与普通装备投射物共用完整运动资料，不接受其它席位或第二发。
    pub(in crate::jobs) fn receive(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.network_identity != Some(p.owner)
            || u32::from(p.index) != self.gun.definition.index
            || p.identity[0] != dnf_protocol::peer::passive_network(seat)
            || p.identity[1] == u16::MAX
            || !self.pending.load(std::sync::atomic::Ordering::Relaxed)
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        self.create(r, m, w, Some(p))?;
        Ok(true)
    }

    /// 70F68E 只用本次的 PTL，目标修正由原 4E43F0 另算。
    pub(super) fn load(a: &Archive, female: bool) -> Result<Self> {
        Ok(Self {
            female,
            gun: Projectile::load(a, super::STEYR_SHELL.into(), "character/gunner/particle/subweapon/steyr.ptl")?,
            clips: SteyrClips::load(a, female)?,
            targets: Vec::new(),
            pending: Default::default(),
        })
    }

    /// 70F720…70F76F 射程取 PTL 横速乘寿命，两个角度上限由技能静态列提供。
    fn cone(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<AimCone> {
        let s = GetSkill(&r.skills, STEYR)
            .filter(|s| s.level > 0)
            .context("Steyr skill missing")?;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let [x, y, z] = r.position();
        let life = self.gun.lifetime().context("Steyr PTL lifetime")?;
        // 70F69D…70F70A 从同一枪口计算瞄准和 15 的运动起点。朝向只决定横轴符号。
        let [dx, dz] = if self.female { [146, 57] } else { [170, 65] };
        Ok(AimCone {
            origin: [x + if right { dx } else { -dx }, y, z + dz],
            right,
            base: [0, 0],
            limits: [GetIntData(s, 0, Some(m)), GetIntData(s, 1, Some(m))],
            range: self.gun.range(life),
            size: [34, 30, 100],
        })
    }
    /// 4FA610、94500B 的同一构造入口。接收方只验证已采样运动，不重新瞄准。
    pub(in crate::jobs) fn create(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        packet: Option<PassiveObjectPacket<ParticleMovement>>,
    ) -> Result<()> {
        let cone = self.cone(r, m)?;
        let life = self.gun.lifetime().context("Steyr lifetime")?;
        let (pos, angles) = if let Some(p) = &packet {
            let angles = [
                i32::from(p.motion.rotation[0]),
                i32::from(p.motion.rotation[1]),
            ];
            ensure!(
                self.pending.load(std::sync::atomic::Ordering::Relaxed)
                    && p.parameter == 0
                    && p.data.is_empty()
                    && p.secondary == [u16::MAX, 0]
                    && (0..2).all(|i| angles[i].unsigned_abs() <= cone.limits[i] as u32),
                "invalid Steyr shot"
            );
            (p.motion.position, angles)
        } else {
            (cone.origin, crate::global::projectile::FindShootingTarget(&self.targets, &cone).1)
        };
        // 70F720…70F795 只覆盖偏航和俯仰。保留 +5D 的落地方式和 +59 的 PTL 寿命。
        let mut motion = self.gun.movement(pos, cone.right, angles[0].try_into()?)?;
        motion.rotation[1] = angles[1].try_into()?;
        if let Some(p) = &packet {
            ensure!(p.motion == motion, "invalid Steyr movement");
        }
        let now = r.resources.now_ms;
        let o = self.gun.fire(w, now, pos, cone.right, life, angles)?;
        let s = &r.skills.skills[&STEYR];
        Heavy::damage(r, o, s, m)?;
        o.start_steyr(self.clips.clone(), s, m, now)?;
        if let Some(p) = packet {
            o.receive_projectile(p.identity);
            self.pending
                .store(false, std::sync::atomic::Ordering::Relaxed);
        } else if let Some(owner) = r.network_identity {
            o.particle_creation = Some(Box::new(PassiveObjectPacket {
                owner,
                secondary: [u16::MAX, 0],
                motion,
                parameter: 0,
                data: vec![],
                index: o.definition.index.try_into()?,
                identity: o.local_identity(),
            }));
        }
        Ok(())
    }
}
impl Heavy {
    /// 05 到 15 之间的发射资格和瞄准对象只在本房间有效。已发射弹体仍由 ObjectWorld 回收。
    pub(in crate::jobs) fn clear_steyr(&mut self) {
        self.steyr
            .pending
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.steyr.targets.clear();
    }

    /// 只在反坦克炮拔枪阶段收集敌人。05、15 到达先后不影响首个 15 的唯一资格。
    pub(in crate::jobs) fn steyr_aim(&self) -> bool {
        self.stage == Stage::Draw && self.skill == STEYR
    }
    /// 70F79D…70F803 请求共用状态 30，发射完毕的 22203 继续由自身时钟推进。
    pub(super) fn launch_steyr(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.steyr
            .pending
            .store(!IsMyControlObject(r), std::sync::atomic::Ordering::Relaxed);
        if IsMyControlObject(r) {
            if w.permits_creation(
                r.network_identity.map(crate::action::Key::Character),
                self.steyr.gun.definition.index,
            ) {
                self.steyr.create(r, m, w, None)?;
            }
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::for_job(GunnerState::SubWeaponRecoil),
                vec![STEYR, 0, 0],
                0,
                true,
            );
        }
        Ok(())
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 22218 与 22262 有 36 字节附加资料，须先匹配角色席位，再核销源弹的爆炸次数。
    pub fn receive_steyr_explosion(
        &mut self,
        p: StationaryObjectPacket<36>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !job::is_gunner(getJob(&self.skill_environment))
        {
            return Ok(false);
        }
        self.objects
            .receive_steyr(&self.runtime, &mut self.skill_environment.modifier, p, now)
    }
}
