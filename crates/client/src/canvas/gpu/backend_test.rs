/// 检查软件默认值和显式选择硬件时的初始化顺序。
#[cfg(all(test, windows))]
#[test]
fn windows_candidates() -> Result<()> {
    assert!(Selection::select("auto")?.choices.is_empty());
    assert!(Selection::select("software")?.choices.is_empty());
    assert!(matches!(
        Selection::select("gpu")?.choices.as_slice(),
        [Backend::Wgpu(api), Backend::Dx11, Backend::Wgpu(last)]
            if *api == wgpu::Backends::DX12 && *last == wgpu::Backends::VULKAN
    ));
    assert!(matches!(
        Selection::select("dx11")?.choices.as_slice(),
        [Backend::Dx11]
    ));
    assert!(Selection::select("unknown").is_err());
    Ok(())
}
