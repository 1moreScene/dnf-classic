//! 粒子参数由 PVF 供给。区分预载资源、动作的发射器、场景持有的已生成粒子。
use crate::particle_scene::{GraphicSource, MotionEmitter, ParticleScene};
use anyhow::Result;
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::sync::Arc;

/// A1344 450D20、4A2350 读取调用者已解析路径的 PTL，具体类型与缺失资源由各消费者验证。
pub fn GetParticleInfo(archive: &Archive, path: &str) -> Result<ParticleDocument> {
    ParticleDocument::parse_for_playback(&archive.read(path)?)
}
/// A1074 4B07E0、93B340 每次装载 PTL 与图层。缓存命中时可复用资源，发射时钟按实例另建。
pub fn CreateParticleCreater(archive: &Archive, path: &str) -> Result<Arc<GraphicSource>> {
    GraphicSource::load(archive, path)
}
/// A1068 520160 登记已配置的动作发射器。换动作由持有者清理，已生成的粒子独立推进。
pub(crate) fn AddParticleObject(emitter: MotionEmitter, emitters: &mut Vec<MotionEmitter>) {
    emitters.push(emitter)
}
/// A1067 450D40 写入下次发射的原点，不移动已生成的粒子。
pub(crate) fn SetCNRDObjectParticlePos(emitter: &mut MotionEmitter, point: [i32; 3]) {
    emitter.SetPos(point);
}
/// A1069 456910 重置已有时钟。延迟建立的时钟仍以新的起点初始化。
pub(crate) fn RestartParticle(emitter: &mut MotionEmitter, now: i32) {
    emitter.Restart(now);
}
/// A1076 93BDA0、520160 以已加载的图形资源在场景登记独立发射。位置与方向交给原 PTL 运动块。
pub(crate) fn CreateParticle(
    scene: &mut ParticleScene,
    source: &Arc<GraphicSource>,
    point: [i32; 3],
    right: bool,
    now: i32,
) {
    scene.emit_at_position(source, point, right, now);
}

/// A1052 5A3AB9、5A3AD0 与本版 84FF09、84FF63 逐轴设置第一组速度的两个端点。
/// 调用者先取得 PTL 实例副本，第二组运动和其他轴保持原值。
pub(crate) fn SetSpeedToMoveParticle(doc: &mut ParticleDocument, axis: usize, speed: i32) {
    doc.axes[axis].first = [speed; 2];
}

/// A1345 弹跳时沿用落地点 XY，从高度 1 重新起跳。5A55E5 和本版 674BF4 只改 +22。
/// 调用者负责衰减与控制席判定，随后按原路径安装运动或用 09h 同步，保留 +26 的另一端点。
pub(crate) fn SetObjectBounding(
    doc: &mut ParticleDocument,
    [x, y]: [i32; 2],
    speed: i32,
) -> [i32; 3] {
    doc.axes[2].first[0] = speed;
    [x, y, 1]
}
