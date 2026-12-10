use core_foundation::base::TCFType;
use core_foundation::string::CFString;
use core_foundation_sys::array::*;
use core_foundation_sys::base::*;
use core_foundation_sys::data::*;
use core_foundation_sys::date::*;
use core_foundation_sys::dictionary::*;
use core_foundation_sys::number::*;
use core_foundation_sys::string::*;
use serde_json::{Map, Value};

pub unsafe fn to_json(obj: CFTypeRef) -> Value {
    unsafe {
        if obj.is_null() {
            return Value::Null;
        }
        let t = CFGetTypeID(obj);
        if t == CFStringGetTypeID() {
            Value::String(CFString::wrap_under_get_rule(obj as CFStringRef).to_string())
        } else if t == CFBooleanGetTypeID() {
            Value::Bool(obj == kCFBooleanTrue as CFTypeRef)
        } else if t == CFNumberGetTypeID() {
            let n = obj as CFNumberRef;
            if CFNumberIsFloatType(n) != 0 {
                let mut f = 0f64;
                CFNumberGetValue(n, kCFNumberFloat64Type, &mut f as *mut f64 as *mut _);
                serde_json::Number::from_f64(f)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            } else {
                let mut i = 0i64;
                CFNumberGetValue(n, kCFNumberSInt64Type, &mut i as *mut i64 as *mut _);
                Value::from(i)
            }
        } else if t == CFDataGetTypeID() {
            let d = obj as CFDataRef;
            let len = CFDataGetLength(d) as usize;
            let p = CFDataGetBytePtr(d);
            if p.is_null() || len == 0 {
                return Value::String(String::new());
            }
            let bytes = std::slice::from_raw_parts(p, len.min(256));
            Value::String(bytes.iter().map(|b| format!("{b:02x}")).collect())
        } else if t == CFDateGetTypeID() {
            let abs = CFDateGetAbsoluteTime(obj as CFDateRef);
            Value::from((abs + 978_307_200.0) as i64)
        } else if t == CFArrayGetTypeID() {
            let a = obj as CFArrayRef;
            let n = CFArrayGetCount(a);
            Value::Array(
                (0..n)
                    .map(|i| to_json(CFArrayGetValueAtIndex(a, i)))
                    .collect(),
            )
        } else if t == CFDictionaryGetTypeID() {
            let d = obj as CFDictionaryRef;
            let n = CFDictionaryGetCount(d) as usize;
            let mut keys = vec![std::ptr::null(); n];
            let mut vals = vec![std::ptr::null(); n];
            CFDictionaryGetKeysAndValues(d, keys.as_mut_ptr(), vals.as_mut_ptr());
            let mut m = Map::new();
            for (k, v) in keys.into_iter().zip(vals) {
                let key = match to_json(k) {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                m.insert(key, to_json(v));
            }
            Value::Object(m)
        } else {
            Value::Null
        }
    }
}

pub struct Owned(pub CFTypeRef);

impl Owned {
    pub fn new(p: CFTypeRef) -> Option<Self> {
        if p.is_null() { None } else { Some(Self(p)) }
    }
    pub fn json(&self) -> Value {
        unsafe { to_json(self.0) }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

pub fn cfstr(s: &str) -> CFString {
    CFString::new(s)
}

pub fn cfstr_ref(s: &CFString) -> CFStringRef {
    s.as_concrete_TypeRef()
}
