use super::iokit::{self, IoObject, KernReturn, Service};
use core_foundation_sys::uuid::{
    CFUUIDBytes, CFUUIDGetConstantUUIDWithBytes, CFUUIDGetUUIDBytes, CFUUIDRef,
};
use std::ffi::c_void;

type Ptr = *mut c_void;

#[repr(C)]
struct PlugInVtbl {
    _reserved: Ptr,
    query_interface: unsafe extern "C" fn(Ptr, CFUUIDBytes, *mut Ptr) -> i32,
    add_ref: unsafe extern "C" fn(Ptr) -> u32,
    release: unsafe extern "C" fn(Ptr) -> u32,
}

#[repr(C)]
struct NvmeSmartVtbl {
    _reserved: Ptr,
    query_interface: unsafe extern "C" fn(Ptr, CFUUIDBytes, *mut Ptr) -> i32,
    add_ref: unsafe extern "C" fn(Ptr) -> u32,
    release: unsafe extern "C" fn(Ptr) -> u32,
    version: u16,
    revision: u16,
    smart_read_data: unsafe extern "C" fn(Ptr, *mut u8) -> KernReturn,
    get_identify_data: unsafe extern "C" fn(Ptr, *mut u8, u32) -> KernReturn,
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOCreatePlugInInterfaceForService(
        service: IoObject,
        plugin_type: CFUUIDRef,
        interface_type: CFUUIDRef,
        out: *mut *mut *mut PlugInVtbl,
        score: *mut i32,
    ) -> KernReturn;
    fn IODestroyPlugInInterface(iface: *mut *mut PlugInVtbl) -> KernReturn;
}

#[allow(clippy::too_many_arguments)]
fn uuid(b: [u8; 16]) -> CFUUIDRef {
    unsafe {
        CFUUIDGetConstantUUIDWithBytes(
            std::ptr::null(),
            b[0],
            b[1],
            b[2],
            b[3],
            b[4],
            b[5],
            b[6],
            b[7],
            b[8],
            b[9],
            b[10],
            b[11],
            b[12],
            b[13],
            b[14],
            b[15],
        )
    }
}

const NVME_SMART_TYPE: [u8; 16] = [
    0xAA, 0x0F, 0xA6, 0xF9, 0xC2, 0xD6, 0x45, 0x7F, 0xB1, 0x0B, 0x59, 0xA1, 0x32, 0x53, 0x29, 0x2F,
];

const NVME_SMART_IFACE: [u8; 16] = [
    0xCC, 0xD1, 0xDB, 0x19, 0xFD, 0x9A, 0x4D, 0xAF, 0xBF, 0x95, 0x12, 0x45, 0x4B, 0x23, 0x0A, 0xB6,
];

const CF_PLUGIN_IFACE: [u8; 16] = [
    0xC2, 0x44, 0xE8, 0x58, 0x10, 0x9C, 0x11, 0xD4, 0x91, 0xD4, 0x00, 0x50, 0xE4, 0xC6, 0x42, 0x6F,
];

#[derive(Debug, Clone)]
pub struct NvmeHealth {
    pub model: String,
    pub firmware: String,
    pub serial: String,
    pub critical_warning: u8,
    pub temperature_c: i32,
    pub available_spare: u8,
    pub spare_threshold: u8,
    pub percent_used: u8,
    pub data_units_read: u128,
    pub data_units_written: u128,
    pub host_reads: u128,
    pub host_writes: u128,
    pub busy_minutes: u128,
    pub power_cycles: u128,
    pub power_on_hours: u128,
    pub unsafe_shutdowns: u128,
    pub media_errors: u128,
    pub error_log_entries: u128,
    pub warning_temp_minutes: u32,
    pub critical_temp_minutes: u32,
}

fn u128_le(b: &[u8], off: usize) -> u128 {
    u128::from_le_bytes(b[off..off + 16].try_into().unwrap())
}

fn ascii(b: &[u8]) -> String {
    String::from_utf8_lossy(b)
        .trim()
        .trim_matches('\0')
        .to_string()
}

impl NvmeHealth {
    fn parse(log: &[u8; 512], id: &[u8; 4096]) -> Self {
        Self {
            serial: ascii(&id[4..24]),
            model: ascii(&id[24..64]),
            firmware: ascii(&id[64..72]),
            critical_warning: log[0],
            temperature_c: u16::from_le_bytes([log[1], log[2]]) as i32 - 273,
            available_spare: log[3],
            spare_threshold: log[4],
            percent_used: log[5],
            data_units_read: u128_le(log, 32),
            data_units_written: u128_le(log, 48),
            host_reads: u128_le(log, 64),
            host_writes: u128_le(log, 80),
            busy_minutes: u128_le(log, 96),
            power_cycles: u128_le(log, 112),
            power_on_hours: u128_le(log, 128),
            unsafe_shutdowns: u128_le(log, 144),
            media_errors: u128_le(log, 160),
            error_log_entries: u128_le(log, 176),
            warning_temp_minutes: u32::from_le_bytes(log[192..196].try_into().unwrap()),
            critical_temp_minutes: u32::from_le_bytes(log[196..200].try_into().unwrap()),
        }
    }

    pub fn critical_warning_text(&self) -> Vec<&'static str> {
        let w = self.critical_warning;
        let mut v = vec![];
        if w & 0x01 != 0 {
            v.push("резерв ниже порога");
        }
        if w & 0x02 != 0 {
            v.push("температура вне допустимого диапазона");
        }
        if w & 0x04 != 0 {
            v.push("надёжность снижена из-за ошибок носителя");
        }
        if w & 0x08 != 0 {
            v.push("носитель переведён в режим только чтения");
        }
        if w & 0x10 != 0 {
            v.push("отказ резервной памяти (volatile backup)");
        }
        if w & 0x20 != 0 {
            v.push("ошибка Persistent Memory Region");
        }
        v
    }
}

fn read_one(svc: &Service) -> Result<NvmeHealth, String> {
    unsafe {
        let mut plugin: *mut *mut PlugInVtbl = std::ptr::null_mut();
        let mut score = 0;
        let kr = IOCreatePlugInInterfaceForService(
            svc.0,
            uuid(NVME_SMART_TYPE),
            uuid(CF_PLUGIN_IFACE),
            &mut plugin,
            &mut score,
        );
        if kr != 0 || plugin.is_null() {
            return Err(format!("не удалось открыть NVMeSMARTLib (kr=0x{kr:x})"));
        }
        let mut iface: Ptr = std::ptr::null_mut();
        let hr = ((**plugin).query_interface)(
            plugin as Ptr,
            CFUUIDGetUUIDBytes(uuid(NVME_SMART_IFACE)),
            &mut iface,
        );
        let result = if hr != 0 || iface.is_null() {
            Err(format!("интерфейс SMART недоступен (hr=0x{hr:x})"))
        } else {
            let vt = iface as *mut *mut NvmeSmartVtbl;
            let mut log = [0u8; 512];
            let mut id = [0u8; 4096];
            let r = ((**vt).smart_read_data)(iface, log.as_mut_ptr());
            let _ = ((**vt).get_identify_data)(iface, id.as_mut_ptr(), 0);
            ((**vt).release)(iface);
            if r != 0 {
                Err(format!("чтение SMART не удалось (0x{r:x})"))
            } else {
                Ok(NvmeHealth::parse(&log, &id))
            }
        };
        IODestroyPlugInInterface(plugin);
        result
    }
}

pub fn read_all() -> Vec<Result<NvmeHealth, String>> {
    iokit::services("IOBlockStorageDevice")
        .into_iter()
        .filter(|s| s.property("NVMe SMART Capable").as_bool() == Some(true))
        .map(|s| read_one(&s))
        .collect()
}
