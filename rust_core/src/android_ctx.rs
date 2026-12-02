//! Shared Android JNI context holder for Flutter (`CanonCore.nativeInit`)
//! and background Android `CanonPrintService`.

#[cfg(target_os = "android")]
mod imp {
    use jni::objects::GlobalRef;
    use std::cell::RefCell;
    use std::sync::{Mutex, OnceLock};

    static APP_CTX: OnceLock<Mutex<Option<(jni::JavaVM, GlobalRef)>>> = OnceLock::new();
    static SERVICE_CTX: OnceLock<Mutex<Option<(jni::JavaVM, GlobalRef)>>> = OnceLock::new();

    thread_local! {
        static THREAD_SERVICE_CTX: RefCell<Option<(jni::JavaVM, GlobalRef)>> = const { RefCell::new(None) };
    }

    pub struct ServiceCtxGuard {
        _private: (),
    }

    impl Drop for ServiceCtxGuard {
        fn drop(&mut self) {
            THREAD_SERVICE_CTX.with(|cell| {
                *cell.borrow_mut() = None;
            });
        }
    }

    pub fn set_app_context(vm: jni::JavaVM, app_ctx: GlobalRef) {
        let lock = APP_CTX.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock() {
            *guard = Some((vm, app_ctx));
        }
    }

    pub fn enter_service_context(vm: jni::JavaVM, ctx: GlobalRef) -> ServiceCtxGuard {
        let vm_ptr = vm.get_java_vm_pointer();
        if let Ok(vm_tl) = unsafe { jni::JavaVM::from_raw(vm_ptr) } {
            let ctx_tl = ctx.clone();
            THREAD_SERVICE_CTX.with(|cell| {
                *cell.borrow_mut() = Some((vm_tl, ctx_tl));
            });
        }
        let lock = SERVICE_CTX.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock() {
            *guard = Some((vm, ctx));
        }
        ServiceCtxGuard { _private: () }
    }

    pub fn get_env() -> Result<(jni::JavaVM, jni::AttachGuard<'static>, GlobalRef), String> {
        let thread_ctx = THREAD_SERVICE_CTX.with(|cell| {
            cell.borrow().as_ref().and_then(|(vm, ctx)| {
                let vm_clone = unsafe { jni::JavaVM::from_raw(vm.get_java_vm_pointer()) }.ok()?;
                Some((vm_clone, ctx.clone()))
            })
        });
        if let Some((vm, ctx_global)) = thread_ctx {
            let env = vm
                .attach_current_thread()
                .map_err(|e| format!("Service JNI attach error: {e}"))?;
            let guard: jni::AttachGuard<'static> = unsafe { std::mem::transmute(env) };
            return Ok((vm, guard, ctx_global));
        }

        for holder in [SERVICE_CTX.get(), APP_CTX.get()].into_iter().flatten() {
            if let Ok(guard) = holder.lock() {
                if let Some((ref vm, ref ctx_ref)) = *guard {
                    let vm_clone = unsafe { jni::JavaVM::from_raw(vm.get_java_vm_pointer()) }
                        .map_err(|e| format!("JavaVM error: {e}"))?;
                    let env = vm_clone
                        .attach_current_thread()
                        .map_err(|e| format!("JNI attach error: {e}"))?;
                    let ctx_clone = ctx_ref.clone();
                    let attach: jni::AttachGuard<'static> = unsafe { std::mem::transmute(env) };
                    return Ok((vm_clone, attach, ctx_clone));
                }
            }
        }

        Err("Android context is not initialized".to_string())
    }
}

#[cfg(target_os = "android")]
pub use imp::{enter_service_context, get_env, set_app_context};
