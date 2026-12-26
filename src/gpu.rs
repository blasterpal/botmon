// Read the same IOAccelerator statistics as ioreg, without spawning a process.
use std::ffi::{c_char, c_void};
use std::ptr::null;
type Ref = *const c_void;
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(port: u32, matching: *mut c_void, iter: *mut u32) -> i32;
    fn IOIteratorNext(iter: u32) -> u32;
    fn IOObjectRelease(obj: u32) -> i32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: Ref, allocator: Ref, options: u32) -> Ref;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(allocator: Ref, s: *const c_char, encoding: u32) -> Ref;
    fn CFGetTypeID(v: Ref) -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
    fn CFNumberGetValue(n: Ref, kind: isize, out: *mut c_void) -> bool;
    fn CFRelease(v: Ref);
}
pub fn percent() -> Option<f64> {
    // The iterator consumes matching. Each returned device and created CF object is owned.
    unsafe {
        let matching = IOServiceMatching(c"IOAccelerator".as_ptr());
        let mut iter = 0;
        if matching.is_null() || IOServiceGetMatchingServices(0, matching, &mut iter) != 0 {
            return None;
        }
        let stats =
            CFStringCreateWithCString(null(), c"PerformanceStatistics".as_ptr(), 0x08000100);
        let key = CFStringCreateWithCString(null(), c"Device Utilization %".as_ptr(), 0x08000100);
        let mut max = None;
        while !stats.is_null() && !key.is_null() {
            let device = IOIteratorNext(iter);
            if device == 0 {
                break;
            }
            let dict = IORegistryEntryCreateCFProperty(device, stats, null(), 0);
            IOObjectRelease(device);
            if dict.is_null() {
                continue;
            }
            if CFGetTypeID(dict) == CFDictionaryGetTypeID() {
                let num = CFDictionaryGetValue(dict, key);
                let mut value = 0f64;
                if !num.is_null()
                    && CFGetTypeID(num) == CFNumberGetTypeID()
                    && CFNumberGetValue(num, 6, (&raw mut value).cast())
                    && (0.0..=100.).contains(&value)
                {
                    max = Some(max.map_or(value, |v: f64| v.max(value)))
                }
            }
            CFRelease(dict);
        }
        if !stats.is_null() {
            CFRelease(stats)
        }
        if !key.is_null() {
            CFRelease(key)
        }
        IOObjectRelease(iter);
        max
    }
}
