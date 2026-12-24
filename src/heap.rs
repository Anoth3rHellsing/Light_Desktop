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
    serde_json::json!({ "live_mb": total as f64 / 1048576.0, "classes": classes })
}
