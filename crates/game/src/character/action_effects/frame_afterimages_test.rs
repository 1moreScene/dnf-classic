use super::*;

/// 公共取样器与原 5BA570 的三档、停止、初次时间和等号边界逐项核对。
#[test]
fn noirpera_apc_frame_afterimages_native_sampling()->Result<()> {
    use crate::jobs::player::PlayerCharacter;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=dnf_pvf::Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/gunner-melee.json"))?)?;
    let mut actor=PlayerCharacter::load_job(&pvf,2,[300.,300.,0.],0,0,60,0)?;
    actor.update(0,&Default::default(),None)?;
    for row in evidence["afterimage_sampling"].as_array().unwrap() {
        let grade=row["grade"].as_u64().unwrap() as usize;
        let config=&evidence["afterimage_parameters"][grade];
        let p=FrameAfterimageParameters {duration:config[0].as_i64().unwrap() as i32,
            interval:config[1].as_i64().unwrap() as i32,rgb_ms:config[2].as_i64().unwrap() as i32,
            colors:[[0;4];2]};
        let mut frames=crate::global::animation::SetParameterOcularSpectrum(p);
        let last=row["last"].as_i64().unwrap() as i32;
        frames.last_sample=(last!=-1).then_some(last);
        if row["stopped"].as_bool().unwrap() { frames.endCreateSpectrum(); }
        actor.runtime.resources.now_ms=row["now"].as_i64().unwrap() as i32;
        frames.advance(&actor.runtime,vec![])?;
        assert_eq!(!frames.frames.is_empty(),row["captured"].as_bool().unwrap(),"{row:?}");
        assert_eq!(frames.last_sample.unwrap_or(-1),row["next_last"].as_i64().unwrap() as i32,"{row:?}");
    }
    Ok(())
}

/// 在已有一帧的情况下重复停止，越过下一次取样时刻仍保留原起点，到期才解除。
#[test]
fn end_preserves_existing_frame() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = dnf_pvf::Archive::open(root.join("dnf-client/Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let mut actor = crate::jobs::player::PlayerCharacter::load_job(&pvf, 2, [300., 300., 0.], 0, 0, 60, 0)?;
    actor.update(0, &Default::default(), None)?;
    let parameters = FrameAfterimageParameters {
        duration: 200, interval: 50, rgb_ms: 200, colors: [[0; 4]; 2],
    };
    let mut frames = crate::global::animation::SetParameterOcularSpectrum(parameters);
    frames.advance(&actor.runtime, vec![])?;
    assert_eq!(frames.frames.len(), 1);
    let first = frames.frames[0].start;
    frames.endCreateSpectrum();
    frames.endCreateSpectrum();
    actor.runtime.resources.now_ms = first + parameters.duration - 1;
    frames.advance(&actor.runtime, vec![])?;
    assert_eq!(frames.last_sample, Some(first));
    assert_eq!(frames.frames[0].start, first);
    assert!(!frames.finished());
    actor.runtime.resources.now_ms += 1;
    frames.advance(&actor.runtime, vec![])?;
    assert!(frames.finished());
    Ok(())
}
