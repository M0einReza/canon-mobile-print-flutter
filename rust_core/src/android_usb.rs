//! Full Android USB OTG bridge & Canon CAPT / UFR II LT protocol via JNI.
//! Mirrors `UsbPrinterManager.kt` from `canon-mobile-print` so hardware
//! handshakes, FIFO flow control, paper sensor checks, and error recovery
//! behave identically.

use crate::driver::PaperType;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbSupportedModel {
    Lbp1120,
    Mf4120,
    Unknown,
}

impl UsbSupportedModel {
    pub fn display_name(self) -> &'static str {
        match self {
            UsbSupportedModel::Lbp1120 => "Canon Laser Shot LBP-1120 (CAPT)",
            UsbSupportedModel::Mf4120 => "Canon i-SENSYS MF4120 (UFR II LT)",
            UsbSupportedModel::Unknown => "Canon Generic Printer",
        }
    }
}

#[derive(Debug, Clone)]
pub struct UsbPrinterInfo {
    pub device_id: i32,
    pub vendor_id: i32,
    pub product_id: i32,
    pub model: UsbSupportedModel,
    pub device_name: String,
    pub has_permission: bool,
}

#[cfg(target_os = "android")]
mod android_impl {
    use super::*;
    use crate::android_ctx::get_env;
    use crate::diag;
    use jni::JNIEnv;
    use jni::objects::{JByteArray, JObject, JString, JValue};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    const CANON_VENDOR_ID: i32 = 0x04A9;
    const USB_CLASS_PRINTER: i32 = 7;
    const USB_ENDPOINT_XFER_BULK: i32 = 2;
    const USB_DIR_OUT: i32 = 0x00;
    const USB_DIR_IN: i32 = 0x80;
    const ACTION_USB_PERMISSION: &str = "com.canon.mobileprint.USB_PERMISSION";

    struct UsbEndpoints<'a> {
        iface: JObject<'a>,
        iface_id: i32,
        out_ep: JObject<'a>,
        out_addr: i32,
        in_ep: Option<JObject<'a>>,
        in_addr: Option<i32>,
    }

    fn get_usb_manager<'a>(
        env: &mut JNIEnv<'a>,
        context: &JObject<'a>,
    ) -> Result<JObject<'a>, String> {
        let usb_str = env
            .new_string("usb")
            .map_err(|e| format!("JNI string error: {e}"))?;
        let manager = env
            .call_method(
                context,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[JValue::Object(&usb_str)],
            )
            .map_err(|e| format!("getSystemService error: {e}"))?
            .l()
            .map_err(|e| format!("UsbManager object error: {e}"))?;
        if manager.is_null() {
            return Err("Android UsbManager service unavailable".to_string());
        }
        Ok(manager)
    }

    fn jstring_to_string(env: &mut JNIEnv, obj: JObject) -> String {
        if obj.is_null() {
            return String::new();
        }
        let jstr = JString::from(obj);
        env.get_string(&jstr)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn is_printer_class(env: &mut JNIEnv, device: &JObject) -> bool {
        let count = env
            .call_method(device, "getInterfaceCount", "()I", &[])
            .and_then(|v| v.i())
            .unwrap_or(0);
        for i in 0..count {
            if let Ok(iface) = env
                .call_method(
                    device,
                    "getInterface",
                    "(I)Landroid/hardware/usb/UsbInterface;",
                    &[JValue::Int(i)],
                )
                .and_then(|v| v.l())
            {
                let cls = env
                    .call_method(&iface, "getInterfaceClass", "()I", &[])
                    .and_then(|v| v.i())
                    .unwrap_or(-1);
                if cls == USB_CLASS_PRINTER {
                    return true;
                }
            }
        }
        false
    }

    fn identify_model(env: &mut JNIEnv, device: &JObject, pid: i32) -> UsbSupportedModel {
        let prod = env
            .call_method(device, "getProductName", "()Ljava/lang/String;", &[])
            .and_then(|v| v.l())
            .map(|o| jstring_to_string(env, o))
            .unwrap_or_default();
        let mfg = env
            .call_method(device, "getManufacturerName", "()Ljava/lang/String;", &[])
            .and_then(|v| v.l())
            .map(|o| jstring_to_string(env, o))
            .unwrap_or_default();
        let name = format!("{} {}", prod, mfg).to_lowercase();

        if name.contains("1120")
            || name.contains("lbp-1120")
            || pid == 0x2614
            || pid == 0x2642
            || pid == 0x262b
        {
            UsbSupportedModel::Lbp1120
        } else if name.contains("4120")
            || name.contains("mf41")
            || name.contains("4100")
            || pid == 0x26a3
        {
            UsbSupportedModel::Mf4120
        } else {
            UsbSupportedModel::Unknown
        }
    }

    fn iter_usb_devices<'a>(
        env: &mut JNIEnv<'a>,
        manager: &JObject<'a>,
    ) -> Result<Vec<JObject<'a>>, String> {
        let map = env
            .call_method(manager, "getDeviceList", "()Ljava/util/HashMap;", &[])
            .map_err(|e| format!("getDeviceList error: {e}"))?
            .l()
            .map_err(|e| format!("HashMap error: {e}"))?;
        let values = env
            .call_method(&map, "values", "()Ljava/util/Collection;", &[])
            .map_err(|e| format!("values error: {e}"))?
            .l()
            .map_err(|e| format!("Collection error: {e}"))?;
        let iter = env
            .call_method(&values, "iterator", "()Ljava/util/Iterator;", &[])
            .map_err(|e| format!("iterator error: {e}"))?
            .l()
            .map_err(|e| format!("Iterator error: {e}"))?;

        let mut devices = Vec::new();
        while env
            .call_method(&iter, "hasNext", "()Z", &[])
            .and_then(|v| v.z())
            .unwrap_or(false)
        {
            if let Ok(dev) = env
                .call_method(&iter, "next", "()Ljava/lang/Object;", &[])
                .and_then(|v| v.l())
            {
                devices.push(dev);
            }
        }
        Ok(devices)
    }

    pub fn scan_printers() -> Result<Vec<UsbPrinterInfo>, String> {
        let (_vm, mut env, context) = get_env()?;
        let manager = match get_usb_manager(&mut env, context.as_obj()) {
            Ok(m) => m,
            Err(e) => {
                let _ = env.exception_clear();
                return Err(e);
            }
        };
        let devices = match iter_usb_devices(&mut env, &manager) {
            Ok(d) => d,
            Err(e) => {
                let _ = env.exception_clear();
                return Err(e);
            }
        };

        let mut results = Vec::new();
        for dev in devices {
            let vid = env
                .call_method(&dev, "getVendorId", "()I", &[])
                .and_then(|v| v.i())
                .unwrap_or_else(|_| {
                    let _ = env.exception_clear();
                    0
                });
            if vid == CANON_VENDOR_ID || is_printer_class(&mut env, &dev) {
                let pid = env
                    .call_method(&dev, "getProductId", "()I", &[])
                    .and_then(|v| v.i())
                    .unwrap_or_else(|_| {
                        let _ = env.exception_clear();
                        0
                    });
                let device_id = env
                    .call_method(&dev, "getDeviceId", "()I", &[])
                    .and_then(|v| v.i())
                    .unwrap_or_else(|_| {
                        let _ = env.exception_clear();
                        0
                    });
                let model = identify_model(&mut env, &dev, pid);
                let has_permission = env
                    .call_method(
                        &manager,
                        "hasPermission",
                        "(Landroid/hardware/usb/UsbDevice;)Z",
                        &[JValue::Object(&dev)],
                    )
                    .and_then(|v| v.z())
                    .unwrap_or_else(|_| {
                        let _ = env.exception_clear();
                        false
                    });
                results.push(UsbPrinterInfo {
                    device_id,
                    vendor_id: vid,
                    product_id: pid,
                    model,
                    device_name: format!("{} ({:#06x}:{:#06x})", model.display_name(), vid, pid),
                    has_permission,
                });
            }
        }
        let _ = env.exception_clear();
        Ok(results)
    }

    pub fn request_permission(device_id: i32) -> Result<bool, String> {
        let (_vm, mut env, context) = get_env()?;
        let manager = match get_usb_manager(&mut env, context.as_obj()) {
            Ok(m) => m,
            Err(e) => {
                let _ = env.exception_clear();
                return Err(e);
            }
        };
        let devices = match iter_usb_devices(&mut env, &manager) {
            Ok(d) => d,
            Err(e) => {
                let _ = env.exception_clear();
                return Err(e);
            }
        };

        for dev in devices {
            let id = env
                .call_method(&dev, "getDeviceId", "()I", &[])
                .and_then(|v| v.i())
                .unwrap_or_else(|_| {
                    let _ = env.exception_clear();
                    0
                });
            if id != device_id {
                continue;
            }
            let already = env
                .call_method(
                    &manager,
                    "hasPermission",
                    "(Landroid/hardware/usb/UsbDevice;)Z",
                    &[JValue::Object(&dev)],
                )
                .and_then(|v| v.z())
                .unwrap_or_else(|_| {
                    let _ = env.exception_clear();
                    false
                });
            if already {
                return Ok(true);
            }

            let action_str = env
                .new_string(ACTION_USB_PERMISSION)
                .map_err(|e| format!("JNI string error: {e}"))?;
            let intent = env
                .new_object(
                    "android/content/Intent",
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&action_str)],
                )
                .map_err(|e| format!("Intent::new error: {e}"))?;
            if let Ok(pkg_val) = env.call_method(context.as_obj(), "getPackageName", "()Ljava/lang/String;", &[]) {
                if let Ok(pkg_obj) = pkg_val.l() {
                    let _ = env.call_method(
                        &intent,
                        "setPackage",
                        "(Ljava/lang/String;)Landroid/content/Intent;",
                        &[JValue::Object(&pkg_obj)],
                    );
                }
            }
            // PendingIntent.FLAG_MUTABLE = 1 << 25 = 33554432 on Android 12+ (API 31+); pass 0 on API < 31 (e.g. A50 Android 11).
            let sdk_int = env
                .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")
                .and_then(|v| v.i())
                .unwrap_or_else(|_| {
                    let _ = env.exception_clear();
                    30
                });
            let flags = if sdk_int >= 31 { 33554432i32 } else { 0i32 };
            let pi = match env.call_static_method(
                "android/app/PendingIntent",
                "getBroadcast",
                "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                &[
                    JValue::Object(context.as_obj()),
                    JValue::Int(device_id),
                    JValue::Object(&intent),
                    JValue::Int(flags),
                ],
            ) {
                Ok(v) => v.l().map_err(|e| format!("PendingIntent object error: {e}"))?,
                Err(e) => {
                    let _ = env.exception_clear();
                    return Err(format!("PendingIntent.getBroadcast error: {e}"));
                }
            };

            if let Err(e) = env.call_method(
                &manager,
                "requestPermission",
                "(Landroid/hardware/usb/UsbDevice;Landroid/app/PendingIntent;)V",
                &[JValue::Object(&dev), JValue::Object(&pi)],
            ) {
                let _ = env.exception_clear();
                return Err(format!("requestPermission error: {e}"));
            }

            return Ok(false);
        }
        Err("USB printer device disconnected".to_string())
    }

    fn extract_bulk_endpoints<'a>(
        env: &mut JNIEnv<'a>,
        iface: JObject<'a>,
    ) -> Option<UsbEndpoints<'a>> {
        let ep_count = env
            .call_method(&iface, "getEndpointCount", "()I", &[])
            .and_then(|v| v.i())
            .unwrap_or(0);
        let iface_id = env
            .call_method(&iface, "getId", "()I", &[])
            .and_then(|v| v.i())
            .unwrap_or(0);

        let mut out_ep: Option<(JObject<'a>, i32)> = None;
        let mut in_ep: Option<(JObject<'a>, i32)> = None;

        for j in 0..ep_count {
            let Ok(ep) = env
                .call_method(
                    &iface,
                    "getEndpoint",
                    "(I)Landroid/hardware/usb/UsbEndpoint;",
                    &[JValue::Int(j)],
                )
                .and_then(|v| v.l())
            else {
                continue;
            };
            let ep_type = env
                .call_method(&ep, "getType", "()I", &[])
                .and_then(|v| v.i())
                .unwrap_or(-1);
            if ep_type != USB_ENDPOINT_XFER_BULK {
                continue;
            }
            let dir = env
                .call_method(&ep, "getDirection", "()I", &[])
                .and_then(|v| v.i())
                .unwrap_or(-1);
            let addr = env
                .call_method(&ep, "getAddress", "()I", &[])
                .and_then(|v| v.i())
                .unwrap_or(0);

            if dir == USB_DIR_OUT && out_ep.is_none() {
                out_ep = Some((ep, addr));
            } else if dir == USB_DIR_IN && in_ep.is_none() {
                in_ep = Some((ep, addr));
            }
        }

        out_ep.map(|(out_obj, out_addr)| {
            let (in_obj, in_addr) = match in_ep {
                Some((o, a)) => (Some(o), Some(a)),
                None => (None, None),
            };
            UsbEndpoints {
                iface,
                iface_id,
                out_ep: out_obj,
                out_addr,
                in_ep: in_obj,
                in_addr,
            }
        })
    }

    fn find_printer_endpoints<'a>(
        env: &mut JNIEnv<'a>,
        device: &JObject<'a>,
    ) -> Option<UsbEndpoints<'a>> {
        let count = env
            .call_method(device, "getInterfaceCount", "()I", &[])
            .and_then(|v| v.i())
            .unwrap_or(0);

        // Priority 1: Explicit USB Printer Class (7)
        for i in 0..count {
            if let Ok(iface) = env
                .call_method(
                    device,
                    "getInterface",
                    "(I)Landroid/hardware/usb/UsbInterface;",
                    &[JValue::Int(i)],
                )
                .and_then(|v| v.l())
            {
                let cls = env
                    .call_method(&iface, "getInterfaceClass", "()I", &[])
                    .and_then(|v| v.i())
                    .unwrap_or(-1);
                if cls == USB_CLASS_PRINTER {
                    if let Some(eps) = extract_bulk_endpoints(env, iface) {
                        return Some(eps);
                    }
                }
            }
        }

        // Priority 2: Reverse scan to avoid scanner on iface 0
        for i in (0..count).rev() {
            if let Ok(iface) = env
                .call_method(
                    device,
                    "getInterface",
                    "(I)Landroid/hardware/usb/UsbInterface;",
                    &[JValue::Int(i)],
                )
                .and_then(|v| v.l())
            {
                if let Some(eps) = extract_bulk_endpoints(env, iface) {
                    return Some(eps);
                }
            }
        }
        None
    }

    fn bulk_transfer_slice(
        env: &mut JNIEnv,
        conn: &JObject,
        ep: &JObject,
        data: &[u8],
        timeout_ms: i32,
    ) -> Result<i32, String> {
        let jarr = env
            .byte_array_from_slice(data)
            .map_err(|e| format!("JNI byte_array_from_slice error: {e}"))?;
        let call_res = env.call_method(
            conn,
            "bulkTransfer",
            "(Landroid/hardware/usb/UsbEndpoint;[BII)I",
            &[
                JValue::Object(ep),
                JValue::Object(&jarr),
                JValue::Int(data.len() as i32),
                JValue::Int(timeout_ms),
            ],
        );
        let int_res = match call_res {
            Ok(v) => v.i().map_err(|e| format!("bulkTransfer int error: {e}")),
            Err(e) => {
                let _ = env.exception_clear();
                Err(format!("bulkTransfer error: {e}"))
            }
        };
        let _ = env.delete_local_ref(jarr);
        int_res
    }

    fn bulk_transfer_read_timed(
        env: &mut JNIEnv,
        conn: &JObject,
        in_ep: &JObject,
        max_len: usize,
        timeout_ms: i32,
    ) -> Result<(Vec<u8>, bool), String> {
        let jarr: JByteArray = env
            .new_byte_array(max_len as i32)
            .map_err(|e| format!("JNI new_byte_array error: {e}"))?;
        let read_res = (|| -> Result<(Vec<u8>, bool), String> {
            let started = Instant::now();
            let read_bytes = env
                .call_method(
                    conn,
                    "bulkTransfer",
                    "(Landroid/hardware/usb/UsbEndpoint;[BII)I",
                    &[
                        JValue::Object(in_ep),
                        JValue::Object(&jarr),
                        JValue::Int(max_len as i32),
                        JValue::Int(timeout_ms),
                    ],
                )
                .map_err(|e| {
                    let _ = env.exception_clear();
                    format!("bulkTransfer read error: {e}")
                })?
                .i()
                .map_err(|e| format!("bulkTransfer read int error: {e}"))?;
            if read_bytes > 0 {
                let mut buf = vec![0i8; read_bytes as usize];
                env.get_byte_array_region(&jarr, 0, &mut buf)
                    .map_err(|e| format!("get_byte_array_region error: {e}"))?;
                Ok((buf.into_iter().map(|b| b as u8).collect(), false))
            } else {
                // On Android USB Host, a timeout returns -1 after ~timeout_ms; an immediate <15ms -1 signals disconnect/halt.
                let fast_fail = read_bytes < 0 && started.elapsed() < Duration::from_millis(15);
                Ok((Vec::new(), fast_fail))
            }
        })();
        let _ = env.delete_local_ref(jarr);
        read_res
    }

    fn write_capt_cmd(
        env: &mut JNIEnv,
        conn: &JObject,
        eps: &UsbEndpoints,
        c1: u8,
        c2: u8,
        payload: &[u8],
        nread: usize,
        cancel_flag: &AtomicBool,
    ) -> Result<Vec<Vec<u8>>, String> {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Print job cancelled".to_string());
        }
        let total_len = 4 + payload.len();
        let mut buf = Vec::with_capacity(total_len);
        buf.push(c1);
        buf.push(c2);
        buf.push((total_len & 0xFF) as u8);
        buf.push(((total_len >> 8) & 0xFF) as u8);
        buf.extend_from_slice(payload);

        let sent = bulk_transfer_slice(env, conn, &eps.out_ep, &buf, 5000)?;
        if sent < 0 {
            return Err(format!(
                "Failed to send CAPT command [{c1:02x} {c2:02x}] (code: {sent})"
            ));
        }

        thread::sleep(Duration::from_millis(4));

        let mut responses = Vec::new();
        if let Some(ref in_ep) = eps.in_ep {
            for _ in 0..nread {
                let mut got = Vec::new();
                let mut fast_fails = 0usize;
                for _ in 0..100 {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Err("Print job cancelled".to_string());
                    }
                    let (chunk, fast_fail) = bulk_transfer_read_timed(env, conn, in_ep, 256, 100)?;
                    if !chunk.is_empty() {
                        got = chunk;
                        break;
                    }
                    if fast_fail {
                        fast_fails += 1;
                        if fast_fails >= 5 {
                            return Err("USB printer disconnected while reading status".to_string());
                        }
                    } else {
                        fast_fails = 0;
                    }
                    thread::sleep(Duration::from_millis(3));
                }
                if !got.is_empty() {
                    responses.push(got);
                }
                thread::sleep(Duration::from_millis(4));
            }
        }
        Ok(responses)
    }

    fn stream_capt_raster(
        env: &mut JNIEnv,
        conn: &JObject,
        eps: &UsbEndpoints,
        raster: &[u8],
        cancel_flag: &AtomicBool,
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> Result<(), String> {
        let total_bytes = raster.len();
        let mut pos = 0usize;

        while pos < total_bytes {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("Print job cancelled".to_string());
            }
            if pos + 4 > total_bytes {
                let rem = &raster[pos..];
                if !rem.is_empty() {
                    let transferred = bulk_transfer_slice(env, conn, &eps.out_ep, rem, 10000)?;
                    if transferred <= 0 {
                        return Err(format!(
                            "USB bulk transfer error at trailing byte {pos} (code: {transferred})"
                        ));
                    }
                    pos += transferred as usize;
                    on_progress(pos, total_bytes);
                }
                break;
            }

            let raw_pkt_len = (raster[pos + 2] as usize) | ((raster[pos + 3] as usize) << 8);
            let pkt_len = if (4..=65536).contains(&raw_pkt_len) && pos + raw_pkt_len <= total_bytes
            {
                raw_pkt_len
            } else {
                total_bytes - pos
            };

            if eps.in_ep.is_some() {
                // Match Kotlin hardware flow control: empty IN responses during drum/FIFO servicing wait up to ~60 tries.
                let mut wait_tries = 0usize;
                while wait_tries < 300 {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Err("Print job cancelled".to_string());
                    }
                    let resp =
                        write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                    let busy_or_full = if let Some(first) = resp.first() {
                        if first.len() > 4 {
                            (first[4] & 0x08) == 0x08 || first[0] == 0x00
                        } else {
                            wait_tries < 60
                        }
                    } else {
                        wait_tries < 60
                    };
                    if !busy_or_full {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                    wait_tries += 1;
                }
                thread::sleep(Duration::from_millis(10));
            } else {
                thread::sleep(Duration::from_millis(25));
            }

            let mut pkt_offset = 0usize;
            while pkt_offset < pkt_len {
                if cancel_flag.load(Ordering::Relaxed) {
                    return Err("Print job cancelled".to_string());
                }
                let chunk_len = (pkt_len - pkt_offset).min(4096);
                let slice = &raster[pos + pkt_offset..pos + pkt_offset + chunk_len];
                let transferred = bulk_transfer_slice(env, conn, &eps.out_ep, slice, 10000)?;
                if transferred <= 0 {
                    return Err(format!(
                        "USB bulk transfer error at byte {} (code: {transferred})",
                        pos + pkt_offset
                    ));
                }
                pkt_offset += transferred as usize;
                on_progress(pos + pkt_offset, total_bytes);
                thread::sleep(Duration::from_millis(3));
            }

            pos += pkt_len;
            thread::sleep(Duration::from_millis(8));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn drain_mf4120_in(
        env: &mut JNIEnv,
        conn: &JObject,
        eps: &UsbEndpoints,
        max_reads: usize,
        timeout_ms: i32,
        cancel_flag: &AtomicBool,
        in_pkts: &mut usize,
        in_bytes: &mut usize,
        logged: &mut usize,
        max_log: usize,
        tag: &str,
    ) -> Result<usize, String> {
        let Some(ref in_ep) = eps.in_ep else {
            return Ok(0);
        };
        let mut drained = 0usize;
        for _ in 0..max_reads {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("Print job cancelled".to_string());
            }
            match bulk_transfer_read_timed(env, conn, in_ep, 512, timeout_ms) {
                Ok((chunk, _)) => {
                    if chunk.is_empty() {
                        break;
                    }
                    *in_pkts += 1;
                    *in_bytes += chunk.len();
                    drained += chunk.len();
                    if *logged < max_log {
                        *logged += 1;
                        let hex: Vec<String> =
                            chunk.iter().take(48).map(|b| format!("{b:02x}")).collect();
                        let suffix = if chunk.len() > 48 { " ..." } else { "" };
                        diag::log_line(
                            "USB_IN",
                            &format!(
                                "{tag} pkt#{in_pkts} ({}B): {}{suffix}",
                                chunk.len(),
                                hex.join(" ")
                            ),
                        );
                    }
                }
                Err(e) => {
                    diag::log_line("USB_IN", &format!("{tag} read err: {e}"));
                    break;
                }
            }
        }
        Ok(drained)
    }

    fn send_ufrii_job_bytes(
        env: &mut JNIEnv,
        conn: &JObject,
        eps: &UsbEndpoints,
        data: &[u8],
        cancel_flag: &AtomicBool,
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> Result<(), String> {
        let total = data.len();
        let mut offset = 0usize;
        let mut chunks = 0usize;
        let mut retries = 0usize;
        let mut in_pkts = 0usize;
        let mut in_bytes = 0usize;
        let mut pre_logged = 0usize;
        let mut retry_logged = 0usize;
        let mut tx_logged = 0usize;
        let job_started = Instant::now();

        drain_mf4120_in(
            env,
            conn,
            eps,
            16,
            20,
            cancel_flag,
            &mut in_pkts,
            &mut in_bytes,
            &mut pre_logged,
            5,
            "pre",
        )?;

        while offset < total {
            if cancel_flag.load(Ordering::Relaxed) {
                diag::log_line("USB_OUT", &format!("cancelled at {offset}/{total}"));
                return Err("Print job cancelled".to_string());
            }
            let chunk_len = (total - offset).min(8192);
            let slice = &data[offset..offset + chunk_len];
            let mut transferred = -1i32;
            let mut fast_fails = 0usize;
            for attempt in 0..12 {
                if cancel_flag.load(Ordering::Relaxed) {
                    diag::log_line("USB_OUT", &format!("cancelled at {offset}/{total}"));
                    return Err("Print job cancelled".to_string());
                }
                let started = Instant::now();
                transferred = bulk_transfer_slice(env, conn, &eps.out_ep, slice, 10000)?;
                let out_elapsed = started.elapsed();
                if transferred > 0 {
                    break;
                }
                retries += 1;
                if retries <= 5 || retries.is_multiple_of(10) {
                    diag::log_line(
                        "USB_OUT",
                        &format!("retry#{retries} offset={offset}/{total} code={transferred}"),
                    );
                }
                let tag = format!("retry#{retries}@{offset}");
                drain_mf4120_in(
                    env,
                    conn,
                    eps,
                    32,
                    50,
                    cancel_flag,
                    &mut in_pkts,
                    &mut in_bytes,
                    &mut retry_logged,
                    10,
                    &tag,
                )?;
                if attempt == 0 || attempt % 3 == 2 {
                    check_usb_port_status(env, conn, eps.iface_id)?;
                }
                if transferred < 0 && out_elapsed < Duration::from_millis(100) {
                    fast_fails += 1;
                    if fast_fails >= 3 {
                        let err = format!(
                            "USB printer disconnected or halted at byte {offset} (code: {transferred})"
                        );
                        diag::log_line("USB_OUT", &err);
                        return Err(err);
                    }
                } else {
                    fast_fails = 0;
                }
                thread::sleep(Duration::from_millis(200));
            }
            if transferred <= 0 {
                let err = format!(
                    "USB transfer error (code: {transferred}) at byte {offset} of {total}"
                );
                diag::log_line("USB_OUT", &err);
                return Err(err);
            }
            chunks += 1;
            offset += transferred as usize;
            on_progress(offset, total);
            if chunks == 1 || chunks.is_multiple_of(2) {
                let tag = format!("tx@{offset}");
                drain_mf4120_in(
                    env,
                    conn,
                    eps,
                    16,
                    5,
                    cancel_flag,
                    &mut in_pkts,
                    &mut in_bytes,
                    &mut tx_logged,
                    10,
                    &tag,
                )?;
            }
        }
        let secs = job_started.elapsed().as_secs_f64().max(0.001);
        let kbps = (total as f64 / 1024.0) / secs;
        diag::log_line(
            "USB_OUT",
            &format!(
                "send_ufrii ok bytes={total} chunks={chunks} retries={retries} in_pkts={in_pkts} in_bytes={in_bytes} ms={} ({kbps:.1} KB/s)",
                job_started.elapsed().as_millis()
            ),
        );
        Ok(())
    }

    fn wait_after_mf4120_job(
        env: &mut JNIEnv,
        conn: &JObject,
        eps: &UsbEndpoints,
        cancel_flag: &AtomicBool,
    ) -> Result<(), String> {
        if let Some(ref in_ep) = eps.in_ep {
            let mut read_any = false;
            let mut had_err = false;
            for _ in 0..20 {
                if cancel_flag.load(Ordering::Relaxed) {
                    return Err("Print job cancelled".to_string());
                }
                match bulk_transfer_read_timed(env, conn, in_ep, 512, 50) {
                    Ok((chunk, _)) => {
                        if chunk.is_empty() {
                            break;
                        }
                        read_any = true;
                        let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
                        diag::log_line(
                            "USB_IN",
                            &format!("({}B): {}", chunk.len(), hex.join(" ")),
                        );
                    }
                    Err(e) => {
                        had_err = true;
                        diag::log_line("USB_IN", &format!("drain error: {e}"));
                        break;
                    }
                }
            }
            if !read_any && !had_err {
                diag::log_line("USB_IN", "empty (timeout)");
            }
        } else {
            diag::log_line("USB_IN", "no IN endpoint");
        }
        for _ in 0..4 {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("Print job cancelled".to_string());
            }
            check_usb_port_status(env, conn, eps.iface_id)?;
            thread::sleep(Duration::from_millis(250));
        }
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Print job cancelled".to_string());
        }
        check_usb_port_status(env, conn, eps.iface_id)?;
        Ok(())
    }

    fn paper_type_byte(paper: PaperType) -> u8 {
        match paper {
            PaperType::Letter => 0x55,
            PaperType::Legal => 0x54,
            PaperType::Executive => 0x58,
            PaperType::B5 => 0xb5,
            PaperType::A5 => 0xa5,
            PaperType::Envelope => 0x0e,
            PaperType::A4 => 0xa4,
        }
    }

    fn check_capt_paper_status(paper_check: &[Vec<u8>]) -> Result<(), String> {
        if paper_check.len() >= 2 && paper_check[1].len() > 10 {
            let sensor = paper_check[1][10];
            if sensor == 0x00 || sensor == 0xfe {
                return Err("Printer paper tray is empty. Please load paper and retry.".to_string());
            }
        }
        Ok(())
    }

    fn check_usb_port_status(
        env: &mut JNIEnv,
        conn: &JObject,
        iface_id: i32,
    ) -> Result<(), String> {
        let Ok(buf) = env.new_byte_array(1) else {
            return Ok(());
        };
        let n = env
            .call_method(
                conn,
                "controlTransfer",
                "(IIII[BII)I",
                &[
                    JValue::Int(0xA1),
                    JValue::Int(0x01), // USB Printer Class GET_PORT_STATUS
                    JValue::Int(0),
                    JValue::Int(iface_id),
                    JValue::Object(&buf),
                    JValue::Int(1),
                    JValue::Int(1000),
                ],
            )
            .and_then(|v| v.i())
            .unwrap_or(-1);
        let _ = env.exception_clear();
        if n != 1 {
            diag::log_line("USB_PORT", &format!("GET_PORT_STATUS n={n}"));
            return Ok(());
        }
        let mut status_byte = [0i8; 1];
        if env.get_byte_array_region(&buf, 0, &mut status_byte).is_err() {
            let _ = env.exception_clear();
            return Ok(());
        }
        let st = status_byte[0] as u8;
        diag::log_line(
            "USB_PORT",
            &format!(
                "status=0x{st:02x} paper_empty={} no_err={} online={}",
                (st & 0x20) != 0,
                (st & 0x08) != 0,
                (st & 0x10) != 0
            ),
        );
        if (st & 0x20) != 0 {
            return Err("Printer paper tray is empty. Please load paper and retry.".to_string());
        }
        if (st & 0x08) == 0 {
            return Err("Printer error: check paper jam, cover open, or toner.".to_string());
        }
        if (st & 0x10) == 0 {
            return Err("Printer is offline or not ready.".to_string());
        }
        Ok(())
    }

    fn with_claimed_printer<T, F>(device_id: i32, f: F) -> Result<T, String>
    where
        F: FnOnce(&mut JNIEnv, &JObject, &UsbEndpoints) -> Result<T, String>,
    {
        struct FrameErr(String);
        impl From<jni::errors::Error> for FrameErr {
            fn from(e: jni::errors::Error) -> Self {
                Self(e.to_string())
            }
        }
        impl From<String> for FrameErr {
            fn from(s: String) -> Self {
                Self(s)
            }
        }

        let (_vm, mut env, context) = get_env()?;
        let res = env.with_local_frame::<_, _, FrameErr>(64, |env| {
            let manager = get_usb_manager(env, context.as_obj())?;
            let devices = iter_usb_devices(env, &manager)?;

            let device = devices
                .into_iter()
                .find(|d| {
                    env.call_method(d, "getDeviceId", "()I", &[])
                        .and_then(|v| v.i())
                        .unwrap_or(-1)
                        == device_id
                })
                .ok_or_else(|| FrameErr("Selected USB printer is no longer connected".to_string()))?;

            let conn = env
                .call_method(
                    &manager,
                    "openDevice",
                    "(Landroid/hardware/usb/UsbDevice;)Landroid/hardware/usb/UsbDeviceConnection;",
                    &[JValue::Object(&device)],
                )
                .map_err(|e| FrameErr(format!("openDevice error: {e}")))?
                .l()
                .map_err(|e| FrameErr(format!("openDevice object error: {e}")))?;

            if conn.is_null() {
                return Err(FrameErr(
                    "Cannot open connection to printer. Please re-insert OTG cable.".to_string(),
                ));
            }

            let Some(eps) = find_printer_endpoints(env, &device) else {
                let _ = env.exception_clear();
                let _ = env.call_method(&conn, "close", "()V", &[]);
                return Err(FrameErr("No BULK OUT endpoint found on printer.".to_string()));
            };

            let cfg_count = env
                .call_method(&device, "getConfigurationCount", "()I", &[])
                .and_then(|v| v.i())
                .unwrap_or(0);
            if cfg_count > 0 {
                if let Ok(cfg) = env
                    .call_method(
                        &device,
                        "getConfiguration",
                        "(I)Landroid/hardware/usb/UsbConfiguration;",
                        &[JValue::Int(0)],
                    )
                    .and_then(|v| v.l())
                {
                    let _ = env.call_method(
                        &conn,
                        "setConfiguration",
                        "(Landroid/hardware/usb/UsbConfiguration;)Z",
                        &[JValue::Object(&cfg)],
                    );
                }
            }

            let claimed = env
                .call_method(
                    &conn,
                    "claimInterface",
                    "(Landroid/hardware/usb/UsbInterface;Z)Z",
                    &[JValue::Object(&eps.iface), JValue::Bool(1)],
                )
                .and_then(|v| v.z())
                .unwrap_or(false);

            if !claimed {
                let _ = env.exception_clear();
                let _ = env.call_method(&conn, "close", "()V", &[]);
                return Err(FrameErr(format!(
                    "Could not claim USB printer interface ({}).",
                    eps.iface_id
                )));
            }

            diag::log_line(
                "USB",
                &format!(
                    "claimed iface={} out=0x{:02x} in={:?}",
                    eps.iface_id,
                    eps.out_addr,
                    eps.in_addr.map(|a| format!("0x{a:02x}"))
                ),
            );

            let run_result = f(env, &conn, &eps);
            let _ = env.exception_clear();
            if run_result.is_err() {
                // Endpoint halt recovery (CLEAR_FEATURE ENDPOINT_HALT)
                let _ = env.call_method(
                    &conn,
                    "controlTransfer",
                    "(IIII[BII)I",
                    &[
                        JValue::Int(0x02),
                        JValue::Int(0x01),
                        JValue::Int(0x00),
                        JValue::Int(eps.out_addr),
                        JValue::Object(&JObject::null()),
                        JValue::Int(0),
                        JValue::Int(1000),
                    ],
                );
                let _ = env.exception_clear();
                if let Some(in_addr) = eps.in_addr {
                    let _ = env.call_method(
                        &conn,
                        "controlTransfer",
                        "(IIII[BII)I",
                        &[
                            JValue::Int(0x02),
                            JValue::Int(0x01),
                            JValue::Int(0x00),
                            JValue::Int(in_addr),
                            JValue::Object(&JObject::null()),
                            JValue::Int(0),
                            JValue::Int(1000),
                        ],
                    );
                    let _ = env.exception_clear();
                }
            }

            let _ = env.call_method(
                &conn,
                "releaseInterface",
                "(Landroid/hardware/usb/UsbInterface;)Z",
                &[JValue::Object(&eps.iface)],
            );
            let _ = env.exception_clear();
            let _ = env.call_method(&conn, "close", "()V", &[]);
            let _ = env.exception_clear();

            run_result.map_err(FrameErr)
        });

        match res {
            Ok(v) => Ok(v),
            Err(e) => {
                let _ = env.exception_clear();
                Err(e.0)
            }
        }
    }

    pub fn check_printer_status(device_id: i32, model: UsbSupportedModel) -> Result<String, String> {
        with_claimed_printer(device_id, |env, conn, eps| {
            check_usb_port_status(env, conn, eps.iface_id)?;
            if model == UsbSupportedModel::Lbp1120 || model == UsbSupportedModel::Unknown {
                let dummy_cancel = AtomicBool::new(false);
                let probe = write_capt_cmd(env, conn, eps, 0xa1, 0xa1, &[], 2, &dummy_cancel)?;
                if let Some(first) = probe.first() {
                    if !first.is_empty() && first[0] != 0xa1 {
                        return Err("Invalid printer response on probe".to_string());
                    }
                }
                write_capt_cmd(env, conn, eps, 0xa0, 0xa0, &[], 2, &dummy_cancel)?;
                let paper_check = write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, &dummy_cancel)?;
                check_capt_paper_status(&paper_check)?;
            }
            Ok("Ready".to_string())
        })
    }

    pub fn send_pages_streaming(
        device_id: i32,
        model: UsbSupportedModel,
        paper: PaperType,
        total_pages: usize,
        cancel_flag: &AtomicBool,
        page_provider: &mut dyn FnMut(usize) -> Option<Vec<Vec<u8>>>,
        on_progress: &mut dyn FnMut(usize, usize, usize),
    ) -> Result<(), String> {
        if total_pages == 0 {
            return Ok(());
        }

        with_claimed_printer(device_id, |env, conn, eps| {
            if model == UsbSupportedModel::Lbp1120 || model == UsbSupportedModel::Unknown {
                let probe = write_capt_cmd(env, conn, eps, 0xa1, 0xa1, &[], 2, cancel_flag)?;
                if let Some(first) = probe.first() {
                    if !first.is_empty() && first[0] != 0xa1 {
                        return Err("Invalid printer response on probe".to_string());
                    }
                }
                write_capt_cmd(env, conn, eps, 0xa0, 0xa0, &[], 2, cancel_flag)?;
                let paper_check =
                    write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, cancel_flag)?;
                check_capt_paper_status(&paper_check)?;

                write_capt_cmd(env, conn, eps, 0xa0, 0xa2, &[], 1, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa4, 0xe0, &[], 1, cancel_flag)?;

                let magic_key = [0xee, 0xdb, 0xea, 0xad, 0, 0, 0, 0];
                write_capt_cmd(env, conn, eps, 0xa5, 0xe0, &magic_key, 1, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa0, 0xa0, &[], 2, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;

                let mut paper_buf: [u8; 34] = [
                    0x00, 0x00, 0xa4, 0x01, 0x02, 0x01, 0x00, 0x00, 0x1f, 0x1f, 0x1f, 0x1f, 0x00,
                    0x11, 0x03, 0x01, 0x01, 0x01, 0x02, 0x00, 0x00, 0x00, 0x70, 0x00, 0x78, 0x00,
                    0x50, 0x02, 0x7a, 0x1a, 0x60, 0x13, 0x67, 0x1b,
                ];
                paper_buf[2] = paper_type_byte(paper);

                for idx in 0..total_pages {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Err("Print job cancelled".to_string());
                    }
                    write_capt_cmd(env, conn, eps, 0xa0, 0xd0, &paper_buf, 0, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa1, 0xd0, &[], 0, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa0, 0xa0, &[], 2, cancel_flag)?;
                    let page_status =
                        write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, cancel_flag)?;
                    check_capt_paper_status(&page_status)?;

                    let page_raster = page_provider(idx)
                        .and_then(|jobs| jobs.into_iter().next())
                        .ok_or_else(|| {
                            format!("Failed to generate raster data for page {}", idx + 1)
                        })?;

                    stream_capt_raster(env, conn, eps, &page_raster, cancel_flag, &mut |sent, total| {
                        on_progress(idx, sent, total);
                    })?;

                    // Page Form Feed / Eject
                    write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa2, 0xd0, &[], 0, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, cancel_flag)?;

                    if idx < total_pages - 1 {
                        let wait_start = Instant::now();
                        for _ in 0..20 {
                            if cancel_flag.load(Ordering::Relaxed) {
                                return Err("Print job cancelled".to_string());
                            }
                            thread::sleep(Duration::from_millis(200));
                        }
                        while wait_start.elapsed() < Duration::from_secs(25) {
                            if cancel_flag.load(Ordering::Relaxed) {
                                return Err("Print job cancelled".to_string());
                            }
                            let resp =
                                write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                            if wait_start.elapsed() >= Duration::from_secs(6) {
                                let is_busy = resp
                                    .first()
                                    .map(|r| r.len() > 4 && (r[4] & 0x08) == 0x08)
                                    .unwrap_or(false);
                                if !is_busy {
                                    break;
                                }
                            }
                            thread::sleep(Duration::from_millis(500));
                        }
                        for _ in 0..5 {
                            if cancel_flag.load(Ordering::Relaxed) {
                                return Err("Print job cancelled".to_string());
                            }
                            thread::sleep(Duration::from_millis(200));
                        }
                    }
                }

                // Final close & eject wait
                for _ in 0..10 {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Err("Print job cancelled".to_string());
                    }
                    write_capt_cmd(env, conn, eps, 0xa0, 0xa0, &[], 2, cancel_flag)?;
                    write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, cancel_flag)?;
                    thread::sleep(Duration::from_millis(500));
                }
                write_capt_cmd(env, conn, eps, 0xa0, 0xe0, &[], 1, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa0, 0xa0, &[], 2, cancel_flag)?;
                write_capt_cmd(env, conn, eps, 0xa1, 0xa0, &[], 2, cancel_flag)?;
            } else {
                // MF4120 UFR II LT / CPCA
                for idx in 0..total_pages {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Err("Print job cancelled".to_string());
                    }
                    check_usb_port_status(env, conn, eps.iface_id)?;
                    let jobs = page_provider(idx).ok_or_else(|| {
                        format!("Failed to generate page data for page {}", idx + 1)
                    })?;
                    if jobs.is_empty() {
                        return Err(format!(
                            "Failed to generate page data for page {}",
                            idx + 1
                        ));
                    }
                    let batch_total_bytes: usize = jobs.iter().map(|j| j.len()).sum();
                    let mut batch_sent_base = 0usize;
                    for (sub_idx, job_data) in jobs.into_iter().enumerate() {
                        if cancel_flag.load(Ordering::Relaxed) {
                            return Err("Print job cancelled".to_string());
                        }
                        if sub_idx > 0 {
                            check_usb_port_status(env, conn, eps.iface_id)?;
                        }
                        let job_len = job_data.len();
                        send_ufrii_job_bytes(
                            env,
                            conn,
                            eps,
                            &job_data,
                            cancel_flag,
                            &mut |sent, _total| {
                                on_progress(idx, batch_sent_base + sent, batch_total_bytes);
                            },
                        )?;
                        batch_sent_base += job_len;
                        wait_after_mf4120_job(env, conn, eps, cancel_flag)?;
                    }
                }
            }
            Ok(())
        })
    }
}

#[cfg(target_os = "android")]
pub use android_impl::{check_printer_status, request_permission, scan_printers, send_pages_streaming};

#[cfg(not(target_os = "android"))]
pub fn scan_printers() -> Result<Vec<UsbPrinterInfo>, String> {
    Ok(Vec::new())
}

#[cfg(not(target_os = "android"))]
pub fn request_permission(_device_id: i32) -> Result<bool, String> {
    Err("USB OTG is only available on Android devices".to_string())
}

#[cfg(not(target_os = "android"))]
pub fn check_printer_status(_device_id: i32, _model: UsbSupportedModel) -> Result<String, String> {
    Err("USB OTG is only available on Android devices".to_string())
}

#[cfg(not(target_os = "android"))]
pub fn send_pages_streaming(
    _device_id: i32,
    _model: UsbSupportedModel,
    _paper: PaperType,
    _total_pages: usize,
    _cancel_flag: &std::sync::atomic::AtomicBool,
    _page_provider: &mut dyn FnMut(usize) -> Option<Vec<Vec<u8>>>,
    _on_progress: &mut dyn FnMut(usize, usize, usize),
) -> Result<(), String> {
    Err("USB OTG printing is only available on Android devices".to_string())
}
