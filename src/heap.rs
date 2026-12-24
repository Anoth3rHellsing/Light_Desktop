//! DIAGNÓSTICO TEMPORAL: cuánta memoria pide el programa y a qué tamaños.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
pub struct Counting;
static BYTES: [AtomicI64; 40] = [const { AtomicI64::new(0) }; 40];
static COUNT: [AtomicI64; 40] = [const { AtomicI64::new(0) }; 40];
fn class(size: usize) -> usize {
    (usize::BITS - size.leading_zeros()) as usize
}
fn note(size: usize, sign: i64) {
    BYTES[class(size)].fetch_add(sign * size as i64, Relaxed);
    COUNT[class(size)].fetch_add(sign, Relaxed);
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note(l.size(), 1);
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note(l.size(), 1);
        System.alloc_zeroed(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note(l.size(), -1);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        note(l.size(), -1);
        note(new, 1);
        System.realloc(p, l, new)
    }
}
pub fn report() -> serde_json::Value {
    let total: i64 = BYTES.iter().map(|b| b.load(Relaxed)).sum();
    let classes: Vec<String> = (0..40).filter(|i| BYTES[*i].load(Relaxed) > 100_000).map(|i| format!("<{}K:{:.1}MB/{}", (1u64 << i) as f64 / 1024.0, BYTES[i].load(Relaxed) as f64 / 1048576.0, COUNT[i].load(Relaxed))).collect();
    serde_json::json!({ "heaps": heaps(), "gpu": DEVICE.get().and_then(|d| d.generate_allocator_report()).map(|r| format!("texturas y buffers {:.1} MB en {}, bloques {:.1} MB en {}", r.total_allocated_bytes as f64 / 1048576.0, r.allocations.len(), r.total_reserved_bytes as f64 / 1048576.0, r.blocks.len())), "live_mb": total as f64 / 1048576.0, "classes": classes })
}

pub static DEVICE: std::sync::OnceLock<eframe::wgpu::Device> = std::sync::OnceLock::new();
#[cfg(not(windows))]
fn heaps() -> Vec<String> {
    Vec::new()
}
#[cfg(windows)]
fn heaps() -> Vec<String> {
    use windows::Win32::System::Memory::*;
    let mut list = [windows::Win32::Foundation::HANDLE::default(); 64];
    unsafe {
        let n = GetProcessHeaps(&mut list) as usize;
        list[..n.min(64)]
            .iter()
            .map(|h| {
                let mut s = HEAP_SUMMARY { cb: std::mem::size_of::<HEAP_SUMMARY>() as u32, ..Default::default() };
                let _ = HeapSummary(*h, 0, &mut s);
                format!("{:.1}/{:.1}", s.cbAllocated as f64 / 1048576.0, s.cbCommitted as f64 / 1048576.0)
            })
            .collect()
    }
}
#[cfg(not(windows))]
pub fn compact() {}
#[cfg(windows)]
pub fn compact() {
    use windows::Win32::System::Memory::*;
    #[repr(C)]
    struct Info {
        version: u32,
        flags: u32,
    }
    let info = Info { version: 1, flags: 0 };
    unsafe {
        let _ = HeapSetInformation(None, HEAP_INFORMATION_CLASS(3), Some(&info as *const _ as *const _), 8);
        if let Ok(h) = GetProcessHeap() {
            HeapCompact(h, HEAP_FLAGS(0));
        }
    }
}
