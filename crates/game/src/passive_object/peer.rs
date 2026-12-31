//! 610710 按 OBJ 编号选择已装载的工厂。运动和身份来自创建消息，伤害配置由对象所属的工厂解释。
mod publication;
mod receive;
pub(super) mod state;
use super::{ObjectEmitter, ObjectWorld, PassiveObject, Projectile};
use crate::{
    character::runtime::CharacterRuntime, particle::Spawn, physics::round_coordinate,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{PassiveObjectPacket, StraightParticle};

pub(crate) trait ObjectFactory {
    /// 只匹配当前角色已加载的模板，不能按远端给出的路径加载资源。
    fn supports(&self, index: u16) -> bool;
    /// 94500B 由本对象的消费者解析附加参数并安装实例。
    fn receive(
        &self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: PassiveObjectPacket,
    ) -> Result<()>;
}
impl PassiveObject {
    /// 4FA610 与 93BA69 都以实际实例登记待发送的 15，网络席位在交给场景时写入。
    pub(crate) fn register_creation(
        &mut self,
        owner: [u16; 2],
        secondary: [u16; 2],
        motion: StraightParticle,
        parameter: i32,
        data: Vec<u8>,
    ) -> Result<()> {
        ensure!(
            self.creation.is_none() && self.peer_id.is_none(),
            "duplicate passive creation"
        );
        if !data.is_empty() && matches!(self.definition.class,super::factory::Class::Void | super::factory::Class::MountSub(_) | super::factory::Class::FireExplosion(_)) {
            self.apply_creation_data(&data)?;
        }
        self.creation = Some(PassiveObjectPacket {
            owner,
            secondary,
            motion,
            parameter,
            data,
            identity: self.local_identity(),
            index: self.definition.index.try_into()?,
        });
        Ok(())
    }
}

impl ObjectEmitter {
    /// 发射器与怪物投掷物共用 PTL 直线运动参数。
    fn motion(
        &self,
        position: [i32; 3],
        right: bool,
        angles: [i16; 3],
    ) -> Result<StraightParticle> {
        straight_motion(&self.particle, position, right, angles)
    }
}

/// 93B790 在 PTL 取样之后发送实际的方向和角度。接收者不会再抽一次随机数。
fn straight_motion(
    d: &dnf_pvf::particle::ParticleDocument,
    position: [i32; 3],
    right: bool,
    [yaw, pitch, roll]: [i16; 3],
) -> Result<StraightParticle> {
    ensure!(
        matches!(d.axes[0].kind.as_str(), "" | "[straight line]")
            && d.axes[1..]
                .iter()
                .all(|a| a.kind.is_empty() && a.first == [0; 2])
            && d.axes.iter().all(|a| a.second == [0; 2])
            && d.gravity == 0
            && d.changing_term == 0
            && d.random_range == 0,
        "unsupported PTL motion"
    );
    let [a, b] = d.transparency.unwrap_or([100; 2]);
    Ok(StraightParticle {
        position,
        right,
        straight_x: !d.axes[0].kind.is_empty(),
        speed: d.axes[0].first,
        yaw,
        pitch,
        roll,
        life: d.life.context("missing PTL lifetime")?,
        alpha: [a.try_into()?, b.try_into()?],
    })
}
impl Projectile {
    /// 实际投掷帧的 15 记录投掷者、投射物自己的席位标识、OBJ 编号和 PTL 初始运动。
    pub(crate) fn packet(
        &self,
        owner: [u16; 2],
        identity: [u16; 2],
        position: [i32; 3],
        right: bool,
    ) -> Result<PassiveObjectPacket> {
        Ok(PassiveObjectPacket {
            owner,
            identity,
            secondary: [u16::MAX; 2],
            index: self.definition.index.try_into()?,
            parameter: 0,
            data: Vec::new(),
            motion: straight_motion(&self.particle, position, right, [0; 3])?,
        })
    }
}

impl ObjectEmitter {
    /// 93B820 的普通发射分支没有第二归属或附加数据。两端用相同的有符号短角度积分。
    pub(crate) fn register_emission(
        &self,
        object: &mut PassiveObject,
        owner: [u16; 2],
    ) -> Result<()> {
        let spawn = object.motion.spawn;
        let [x, y, z] = spawn.rotation.map(round_coordinate);
        let angles = [x.try_into()?, y.try_into()?, z.try_into()?];
        let motion = self.motion(
            spawn.position.map(round_coordinate),
            object.motion.right,
            angles,
        )?;
        object.motion.spawn.rotation = angles.map(f32::from);
        object.register_creation(owner, [u16::MAX; 2], motion, 0, Vec::new())
    }
    /// 发射表中可以有多个 OBJ，身份和运动不能用作表下标。
    pub(crate) fn template(&self, index: u16) -> Option<usize> {
        self.definitions
            .iter()
            .position(|v| v.index == u32::from(index))
    }
    /// 用同一个 PTL 验证运动与角度范围，再走本机的实例构造和贯穿力初始化。
    pub(crate) fn receive_emission<'a>(
        &self,
        world: &'a mut ObjectWorld,
        now: i32,
        p: PassiveObjectPacket,
    ) -> Result<&'a mut PassiveObject> {
        self.receive_aimed_emission(world,now,p,[0;2])
    }

    /// 4E43F0 返回的逐轴整数修正先加到 PTL 初始旋转，再采样离散分布。观察席不重新选敌。
    pub(crate) fn receive_aimed_emission<'a>(&self,world:&'a mut ObjectWorld,now:i32,
        p:PassiveObjectPacket,limits:[i16;2])->Result<&'a mut PassiveObject>{
        let object = self.template(p.index).context("unexpected PTL template")?;
        let m = p.motion;
        let angles = [m.yaw, m.pitch, m.roll];
        let d = &self.particle;
        ensure!(
            (-limits[0]..=limits[0]).any(|x|(-limits[1]..=limits[1]).any(|y| {
                let Some(yaw)=angles[0].checked_sub(x) else{return false};
                let Some(pitch)=angles[1].checked_sub(y) else{return false};
                crate::particle::valid_rotation(d,[yaw,pitch,angles[2]])
            }))
                && m == self.motion(m.position, m.right, angles)?
                && p.data.is_empty()
                && p.parameter == 0
                && (p.secondary == [u16::MAX; 2] || p.secondary == p.owner),
            "invalid PTL emission"
        );
        let spawn = Spawn {
            object,
            at: now,
            position: m.position.map(|v| v as f32),
            rotation: angles.map(f32::from),
            variation: Default::default(),
        };
        self.spawn_objects(world, vec![spawn], m.right)?;
        let created = world.instances.last_mut().context("missing PTL object")?;
        created.receive_projectile(p.identity);
        Ok(created)
    }
}
