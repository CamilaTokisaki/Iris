#![allow(non_upper_case_globals, non_snake_case)]

use super::cf::{self, Owned};
use core_foundation_sys::base::{CFAllocatorRef, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::{CFDictionaryRef, CFMutableDictionaryRef};
use core_foundation_sys::string::CFStringRef;
use serde_json::Value;
use std::ffi::{CString, c_char};

pub type IoObject = u32;
pub type KernReturn = i32;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
    fn IOServiceGetMatchingServices(
        port: u32,
        matching: CFDictionaryRef,
        it: *mut IoObject,
    ) -> KernReturn;
    fn IOIteratorNext(it: IoObject) -> IoObject;
    fn IOObjectRelease(o: IoObject) -> KernReturn;
    fn IORegistryEntryCreateCFProperties(
        e: IoObject,
        props: *mut CFMutableDictionaryRef,
        alloc: CFAllocatorRef,
        opts: u32,
    ) -> KernReturn;
    fn IORegistryEntryCreateCFProperty(
        e: IoObject,
        key: CFStringRef,
        alloc: CFAllocatorRef,
        opts: u32,
    ) -> CFTypeRef;
    fn KextManagerCopyLoadedKextInfo(ids: CFTypeRef, keys: CFTypeRef) -> CFDictionaryRef;
    fn IOPMCopyAssertionsByProcess(out: *mut CFDictionaryRef) -> KernReturn;
}

pub struct Service(pub IoObject);

impl Drop for Service {
    fn drop(&mut self) {
        unsafe { IOObjectRelease(self.0) };
    }
}

impl Service {
    pub fn properties(&self) -> Value {
        let mut d: CFMutableDictionaryRef = std::ptr::null_mut();
        let kr =
            unsafe { IORegistryEntryCreateCFProperties(self.0, &mut d, kCFAllocatorDefault, 0) };
        if kr != 0 {
            return Value::Null;
        }
        Owned::new(d as CFTypeRef)
            .map(|o| o.json())
            .unwrap_or(Value::Null)
    }

    pub fn property(&self, key: &str) -> Value {
        let k = cf::cfstr(key);
        let p = unsafe {
            IORegistryEntryCreateCFProperty(self.0, cf::cfstr_ref(&k), kCFAllocatorDefault, 0)
        };
        Owned::new(p).map(|o| o.json()).unwrap_or(Value::Null)
    }
}

pub fn services(class: &str) -> Vec<Service> {
    let name = CString::new(class).unwrap();
    let mut it: IoObject = 0;
    let mut out = vec![];
    unsafe {
        let matching = IOServiceMatching(name.as_ptr());

        if IOServiceGetMatchingServices(0, matching as CFDictionaryRef, &mut it) != 0 {
            return out;
        }
        loop {
            let o = IOIteratorNext(it);
            if o == 0 {
                break;
            }
            out.push(Service(o));
        }
        IOObjectRelease(it);
    }
    out
}

pub fn loaded_kexts() -> Value {
    let d = unsafe { KextManagerCopyLoadedKextInfo(std::ptr::null(), std::ptr::null()) };
    Owned::new(d as CFTypeRef)
        .map(|o| o.json())
        .unwrap_or(Value::Null)
}

pub fn pm_assertions() -> Value {
    let mut d: CFDictionaryRef = std::ptr::null();
    if unsafe { IOPMCopyAssertionsByProcess(&mut d) } != 0 {
        return Value::Null;
    }
    Owned::new(d as CFTypeRef)
        .map(|o| o.json())
        .unwrap_or(Value::Null)
}
