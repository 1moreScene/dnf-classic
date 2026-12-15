//! 分阶段测量实际分配的 Rust 堆内存，不将工作集、文件映射或虚拟地址保留计为堆分配。
use dnf_client::{assets::Assets, font::Font};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Allocator;
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// 只给此诊断程序记录 System 分配器的存活字节，不改变正式客户端分配器。
unsafe impl GlobalAlloc for Allocator {
    /// 分配成功后计入原始请求大小。
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: 原样转交 GlobalAlloc 调用契约。
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            let current = CURRENT.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(current, Ordering::Relaxed);
        }
        pointer
    }
    /// 释放时扣除与原请求相同的布局大小。
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: 指针及布局由相应的 System 分配返回。
        unsafe { System.dealloc(pointer, layout) };
    }
    /// 重分配成功后按新旧请求大小调整存活字节。
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: 原样转交 GlobalAlloc 重分配契约。
        let result = unsafe { System.realloc(pointer, layout, size) };
        if !result.is_null() {
            let current = if size >= layout.size() {
                CURRENT.fetch_add(size - layout.size(), Ordering::Relaxed) + size - layout.size()
            } else {
                CURRENT.fetch_sub(layout.size() - size, Ordering::Relaxed) - (layout.size() - size)
            };
            PEAK.fetch_max(current, Ordering::Relaxed);
        }
        result
    }
}

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

/// 保存当前存活和峰值分配，输出动作在读取计数之后执行。
fn stage(name: &str) {
    let current = CURRENT.load(Ordering::Relaxed);
    let peak = PEAK.load(Ordering::Relaxed);
    println!("{{\"stage\":\"{name}\",\"live_heap_bytes\":{current},\"peak_heap_bytes\":{peak}}}");
}

/// 实际读取同一 PVF、字体和完整装备注册表，再释放对象检查生命周期。
fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "--client") {
        let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let active = running.clone();
        let sampler = std::thread::spawn(move || {
            while active.load(Ordering::Relaxed) {
                eprintln!(
                    "live_heap_bytes={}, peak_heap_bytes={}",
                    CURRENT.load(Ordering::Relaxed),
                    PEAK.load(Ordering::Relaxed)
                );
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        let result = dnf_client::characters::run_cli(&args[1..]);
        running.store(false, Ordering::Relaxed);
        sampler.join().unwrap();
        return result;
    }
    stage("start");
    let mut assets = Assets::open(std::path::Path::new("dnf-client"))?;
    stage("assets");
    let font = Font::new(assets.font()?)?;
    stage("font");
    let catalog = assets.equipment()?;
    stage("equipment");
    let audio = dnf_client::audio::AudioProcessor::open(std::path::Path::new("dnf-client"))?;
    stage("audio");
    println!(
        "{{\"equipment_count\":{},\"equipment_size\":{},\"avatar_size\":{},\"parameters_size\":{}}}",
        catalog.0.len(),
        std::mem::size_of::<dnf_pvf::equipment::Equipment>(),
        std::mem::size_of::<dnf_pvf::equipment::Avatar>(),
        std::mem::size_of::<dnf_pvf::equipment::EquipmentParameters>()
    );
    drop(catalog);
    drop(assets);
    stage("after_assets_drop");
    drop(font);
    drop(audio);
    stage("after_font_drop");
    Ok(())
}
