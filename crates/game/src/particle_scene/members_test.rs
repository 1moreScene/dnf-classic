//! 发射参数、发射时钟和已生成实例分开检查。
use super::*;

/// 同一个 PTL 分配两个发射器。定位与重启只作用于目标，延迟创建时钟的起点仍然生效。
#[test]
fn shared_document_and_local_emission() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let source = crate::global::particle::CreateParticleCreater(
        &archive,
        "passiveobject/character/swordman/particle/waveeyefinishflash.ptl",
    )?;
    let mut first = MotionEmitter::new(&source, [0; 3], 1., 10);
    let second = MotionEmitter::new(&source, [0; 3], 1., 10);
    crate::global::particle::SetCNRDObjectParticlePos(&mut first, [-3, 4, 5]);
    crate::global::particle::RestartParticle(&mut first, 40);
    assert_eq!(first.point, [-3, 4, 5]);
    assert_eq!(second.point, [0; 3]);
    assert_eq!((first.start, second.start), (40, 10));
    assert!(std::ptr::eq(first.getParticleInfo(), second.getParticleInfo()));
    Ok(())
}
