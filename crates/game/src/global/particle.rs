//! 粒子参数由 PVF 供给。区分预载资源、动作的发射器、场景持有的已生成粒子。
use crate::particle_scene::{GraphicSource, MotionEmitter, ParticleScene};
use anyhow::Result;
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::sync::Arc;

/// A1344 从 PVF 的指定路径读取并解析 PTL，返回粒子播放参数。
pub fn GetParticleInfo(archive: &Archive, path: &str) -> Result<ParticleDocument> {
    ParticleDocument::parse_for_playback(&archive.read(path)?)
}
/// A1074 加载粒子发射所需的 PTL 和图层资源，返回可供多个发射器共用的资源。此时尚未发射粒子。
pub fn CreateParticleCreater(archive: &Archive, path: &str) -> Result<Arc<GraphicSource>> {
    GraphicSource::load(archive, path)
}
/// A1068 将已配置的粒子发射器加入当前动作的发射器列表。换动作后，已生成的粒子仍可继续运动。
pub(crate) fn AddParticleObject(emitter: MotionEmitter, emitters: &mut Vec<MotionEmitter>) {
    emitters.push(emitter)
}
/// A1067 设置粒子发射器下一次发射的原点，不移动已生成的粒子。
pub(crate) fn SetCNRDObjectParticlePos(emitter: &mut MotionEmitter, point: [i32; 3]) {
    emitter.SetPos(point);
}
/// A1069 让粒子发射器从指定时刻重新开始计时。
pub(crate) fn RestartParticle(emitter: &mut MotionEmitter, now: i32) {
    emitter.Restart(now);
}
/// A1076 在指定世界位置按给定朝向启动一次独立的粒子发射，无需绑定角色动作。
pub(crate) fn CreateParticle(
    scene: &mut ParticleScene,
    source: &Arc<GraphicSource>,
    point: [i32; 3],
    right: bool,
    now: i32,
) {
    scene.emit_at_position(source, point, right, now);
}

/// A1052 将 PTL 实例指定轴上的第一组速度固定为给定值。
/// 其他轴及第二组速度保持不变，修改前应取得该实例的参数副本。
pub(crate) fn SetSpeedToMoveParticle(doc: &mut ParticleDocument, axis: usize, speed: i32) {
    doc.axes[axis].first = [speed; 2];
}

/// A1345 设置物件落地后再次弹起的垂直初速，返回原落点 X、Y 和起跳高度 1。
/// 只修改第一组垂直速度的起始值。调用方负责计算衰减、应用运动参数及同步。
pub(crate) fn SetObjectBounding(
    doc: &mut ParticleDocument,
    [x, y]: [i32; 2],
    speed: i32,
) -> [i32; 3] {
    doc.axes[2].first[0] = speed;
    [x, y, 1]
}
