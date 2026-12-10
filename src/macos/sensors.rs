use super::cf::{self, Owned};
use core_foundation::base::TCFType;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_foundation_sys::array::{CFArrayGetCount, CFArrayGetValueAtIndex, CFArrayRef};
use core_foundation_sys::base::{CFAllocatorRef, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::CFDictionaryRef;
use core_foundation_sys::string::CFStringRef;
use std::ffi::{CString, c_char, c_void};

type Ptr = *mut c_void;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDEventSystemClientCreate(alloc: CFAllocatorRef) -> Ptr;
    fn IOHIDEventSystemClientSetMatching(client: Ptr, matching: CFDictionaryRef) -> i32;
    fn IOHIDEventSystemClientCopyServices(client: Ptr) -> CFArrayRef;
    fn IOHIDServiceClientCopyEvent(service: Ptr, kind: i64, options: i32, timestamp: i64) -> Ptr;
    fn IOHIDServiceClientCopyProperty(service: Ptr, key: CFStringRef) -> CFTypeRef;
    fn IOHIDEventGetFloatValue(event: Ptr, field: i32) -> f64;
}

unsafe extern "C" {
    fn notify_register_check(name: *const c_char, token: *mut i32) -> u32;
    fn notify_get_state(token: i32, state: *mut u64) -> u32;
    fn notify_cancel(token: i32) -> u32;
}

const EVENT_TEMPERATURE: i64 = 15;

#[derive(Debug, Clone)]
pub struct Sensor {
    pub name: String,
    pub celsius: f64,
}

pub fn temperatures() -> Vec<Sensor> {
    let mut out = vec![];
    unsafe {
        let client = IOHIDEventSystemClientCreate(kCFAllocatorDefault);
        let Some(_client_guard) = Owned::new(client as CFTypeRef) else {
            return out;
        };

        let matching = CFDictionary::from_CFType_pairs(&[
            (CFString::new("PrimaryUsagePage"), CFNumber::from(0xff00i32)),
            (CFString::new("PrimaryUsage"), CFNumber::from(5i32)),
        ]);
        IOHIDEventSystemClientSetMatching(client, matching.as_concrete_TypeRef());

        let services = IOHIDEventSystemClientCopyServices(client);
        let Some(_services_guard) = Owned::new(services as CFTypeRef) else {
            return out;
        };

        let product = cf::cfstr("Product");
        for i in 0..CFArrayGetCount(services) {
            let svc = CFArrayGetValueAtIndex(services, i) as Ptr;
            let name = Owned::new(IOHIDServiceClientCopyProperty(svc, cf::cfstr_ref(&product)))
                .and_then(|o| o.json().as_str().map(str::to_string))
                .unwrap_or_else(|| "?".into());
            let ev = IOHIDServiceClientCopyEvent(svc, EVENT_TEMPERATURE, 0, 0);
            if let Some(ev_guard) = Owned::new(ev as CFTypeRef) {
                let c =
                    IOHIDEventGetFloatValue(ev_guard.0 as Ptr, (EVENT_TEMPERATURE << 16) as i32);

                if c > -40.0 && c < 150.0 {
                    out.push(Sensor { name, celsius: c });
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Ptr;
    fn sel_registerName(name: *const c_char) -> Ptr;
    fn objc_msgSend();
}

pub fn thermal_pressure() -> Option<u64> {
    let cls = CString::new("NSProcessInfo").ok()?;
    let s_pi = CString::new("processInfo").ok()?;
    let s_ts = CString::new("thermalState").ok()?;
    unsafe {
        let class = objc_getClass(cls.as_ptr());
        if class.is_null() {
            return None;
        }
        let send_obj: extern "C" fn(Ptr, Ptr) -> Ptr =
            std::mem::transmute(objc_msgSend as *const ());
        let send_int: extern "C" fn(Ptr, Ptr) -> isize =
            std::mem::transmute(objc_msgSend as *const ());
        let pi = send_obj(class, sel_registerName(s_pi.as_ptr()));
        if pi.is_null() {
            return None;
        }
        let st = send_int(pi, sel_registerName(s_ts.as_ptr()));
        (0..=3).contains(&st).then_some(st as u64)
    }
}

pub fn thermal_pressure_raw() -> Option<u64> {
    let name = CString::new("com.apple.system.thermalpressurelevel").unwrap();
    let mut token = 0;
    unsafe {
        if notify_register_check(name.as_ptr(), &mut token) != 0 {
            return None;
        }
        let mut state = 0u64;
        let ok = notify_get_state(token, &mut state) == 0;
        notify_cancel(token);
        ok.then_some(state)
    }
}

pub fn category(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.starts_with("pmu tdie")
        || n.contains("tdie")
        || n.contains("soc")
        || n.contains("cpu")
        || n.contains("gpu")
    {
        "Кристалл SoC"
    } else if n.contains("nand") {
        "SSD (NAND)"
    } else if n.contains("battery") || n.contains("gas gauge") {
        "Батарея"
    } else if n.contains("charger") {
        "Контроллер зарядки"
    } else if n.contains("tcal") {
        "Калибровочные"
    } else {
        "Плата / PMU"
    }
}
