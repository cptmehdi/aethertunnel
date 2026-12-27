//! Calls into the small Java bridge (window insets, system bars, VPN service).

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jobject;
use jni::{JNIEnv, JavaVM};

/// (Activity pointer the refs belong to, Activity global ref, Bridge class global ref).
static CACHE: Mutex<Option<(usize, GlobalRef, GlobalRef)>> = Mutex::new(None);
static VM_PTR: AtomicUsize = AtomicUsize::new(0);
static ACTIVITY_PTR: AtomicUsize = AtomicUsize::new(0);

/// Store the JVM and Activity handles from `android_main`. The Activity pointer
/// is an unowned JNI global reference to the NativeActivity instance. This runs
/// again when a new Activity is created in the same process (the VPN service
/// can keep the process alive after the old Activity is destroyed).
pub fn init(vm: *mut c_void, activity: *mut c_void) {
    VM_PTR.store(vm as usize, Ordering::Release);
    ACTIVITY_PTR.store(activity as usize, Ordering::Release);
}

/// Release the JNI refs of the current Activity when its UI thread ends.
pub fn release() {
    if let Ok(mut cache) = CACHE.lock() {
        *cache = None;
    }
    VM_PTR.store(0, Ordering::Release);
    ACTIVITY_PTR.store(0, Ordering::Release);
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub state: i32,
    pub stage: String,
    pub error: String,
    pub down_bps: f64,
    pub up_bps: f64,
    pub uptime: u64,
}

fn with_env<R>(f: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>, &JClass<'_>) -> Option<R>) -> Option<R> {
    let vm_ptr = VM_PTR.load(Ordering::Acquire) as *mut jni::sys::JavaVM;
    let activity_ptr = ACTIVITY_PTR.load(Ordering::Acquire) as jobject;
    if vm_ptr.is_null() || activity_ptr.is_null() {
        return None;
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let (activity, class) = {
        let mut cache = CACHE.lock().ok()?;
        let stale = match cache.as_ref() {
            Some((ptr, _, _)) => *ptr != activity_ptr as usize,
            None => true,
        };
        if stale {
            *cache = None;
            let activity_local = unsafe { JObject::from_raw(activity_ptr) };
            let loader = env
                .call_method(&activity_local, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
                .ok()?
                .l()
                .ok()?;
            let name = env.new_string("com.aethertunnel.vpn.Bridge").ok()?;
            let cls = env
                .call_method(
                    &loader,
                    "loadClass",
                    "(Ljava/lang/String;)Ljava/lang/Class;",
                    &[JValue::Object(&name)],
                )
                .ok()?
                .l()
                .ok()?;
            let a_ref = env.new_global_ref(&activity_local).ok()?;
            let c_ref = env.new_global_ref(&cls).ok()?;
            *cache = Some((activity_ptr as usize, a_ref, c_ref));
        }
        let (_, a, c) = cache.as_ref()?;
        (a.clone(), c.clone())
    };
    let class_local = unsafe { JClass::from_raw(class.as_raw()) };
    f(&mut env, activity.as_obj(), &class_local)
}

pub fn prepare() {
    with_env(|env, activity, class| {
        let _ = env.call_static_method(class, "prepare", "(Landroid/app/Activity;)V", &[
            JValue::Object(activity),
        ]);
        Some(())
    });
}

pub fn start() -> bool {
    with_env(|env, activity, class| {
        let res = env.call_static_method(class, "start", "(Landroid/app/Activity;)V", &[
            JValue::Object(activity),
        ]);
        Some(res.is_ok())
    })
    .unwrap_or(false)
}

pub fn stop() {
    with_env(|env, activity, class| {
        let _ = env.call_static_method(class, "stop", "(Landroid/app/Activity;)V", &[
            JValue::Object(activity),
        ]);
        Some(())
    });
}

pub fn is_system_dark() -> bool {
    with_env(|env, activity, class| {
        let res = env
            .call_static_method(class, "isSystemDark", "(Landroid/app/Activity;)Z", &[
                JValue::Object(activity),
            ])
            .ok()?;
        res.z().ok()
    })
    .unwrap_or(false)
}

pub fn set_system_bars(dark: bool, rgb: u32) {
    let argb = (0xFF00_0000u32 | (rgb & 0x00FF_FFFF)) as i32;
    with_env(|env, activity, class| {
        let _ = env.call_static_method(
            class,
            "systemBars",
            "(Landroid/app/Activity;ZI)V",
            &[
                JValue::Object(activity),
                JValue::Bool(dark as u8),
                JValue::Int(argb),
            ],
        );
        Some(())
    });
}

/// Safe-area insets, window size and screen density:
/// (left, top, right, bottom, width, height, density).
pub fn insets() -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    with_env(|env, _activity, class| {
        let obj = env
            .call_static_method(class, "insets", "()Ljava/lang/String;", &[])
            .ok()?
            .l()
            .ok()?;
        let text: String = env.get_string(&JString::from(obj)).ok()?.into();
        let mut parts = text.split(',');
        let l = parts.next()?.trim().parse::<f32>().ok()?;
        let t = parts.next()?.trim().parse::<f32>().ok()?;
        let r = parts.next()?.trim().parse::<f32>().ok()?;
        let b = parts.next()?.trim().parse::<f32>().ok()?;
        let w = parts.next()?.trim().parse::<f32>().ok()?;
        let h = parts.next()?.trim().parse::<f32>().ok()?;
        let d = parts.next().unwrap_or("1").trim().parse::<f32>().unwrap_or(1.0);
        let ime = parts.next().unwrap_or("0").trim().parse::<f32>().unwrap_or(0.0);
        Some((l, t, r, b, w, h, d, ime))
    })
    .unwrap_or((0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0))
}

/// Prevents screenshots / recents thumbnails while the sign-in form is open.
pub fn set_secure_screen(secure: bool) {
    with_env(|env, _activity, class| {
        let _ = env.call_static_method(
            class,
            "setSecureScreen",
            "(Z)V",
            &[JValue::Bool(secure as u8)],
        );
        Some(())
    });
}

/// Android API level and system animator duration scale: (api, scale).
pub fn launch_config() -> (i32, f32) {
    with_env(|env, _activity, class| {
        let obj = env
            .call_static_method(class, "launchConfig", "()Ljava/lang/String;", &[])
            .ok()?
            .l()
            .ok()?;
        let text: String = env.get_string(&JString::from(obj)).ok()?.into();
        let mut parts = text.split(',');
        let api = parts.next()?.trim().parse::<i32>().ok()?;
        let scale = parts
            .next()
            .unwrap_or("1")
            .trim()
            .parse::<f32>()
            .unwrap_or(1.0);
        Some((api, scale))
    })
    .unwrap_or((0, 1.0))
}

/// True while the Android 12+ system splash screen is still on screen.
pub fn splash_active() -> bool {
    with_env(|env, _activity, class| {
        let res = env
            .call_static_method(class, "splashActive", "()Z", &[])
            .ok()?;
        res.z().ok()
    })
    .unwrap_or(false)
}

/// Tells Java the native UI is ready for the launch cover to be dismissed.
pub fn notify_first_frame() {
    with_env(|env, _activity, class| {
        let _ = env.call_static_method(class, "onFirstFrame", "()V", &[]);
        Some(())
    });
}

pub fn status() -> Option<Status> {
    with_env(|env, _activity, class| {
        let obj = env
            .call_static_method(class, "status", "()Ljava/lang/String;", &[])
            .ok()?
            .l()
            .ok()?;
        let text: String = env.get_string(&JString::from(obj)).ok()?.into();
        let mut parts = text.split('\u{1f}');
        let state = parts.next()?.trim().parse::<i32>().ok()?;
        let stage = parts.next().unwrap_or("").to_string();
        let error = parts.next().unwrap_or("").to_string();
        let down_bps = parts.next().unwrap_or("0").trim().parse::<f64>().unwrap_or(0.0);
        let up_bps = parts.next().unwrap_or("0").trim().parse::<f64>().unwrap_or(0.0);
        let uptime = parts.next().unwrap_or("0").trim().parse::<u64>().unwrap_or(0);
        Some(Status {
            state,
            stage,
            error,
            down_bps,
            up_bps,
            uptime,
        })
    })
}

pub fn log(message: &str) {
    with_env(|env, _activity, class| {
        let text = env.new_string(message).ok()?;
        let _ = env.call_static_method(class, "log", "(Ljava/lang/String;)V", &[
            JValue::Object(&text),
        ]);
        Some(())
    });
}

pub fn move_to_back() {
    with_env(|env, activity, class| {
        let _ = env.call_static_method(
            class,
            "moveToBack",
            "(Landroid/app/Activity;)V",
            &[JValue::Object(activity)],
        );
        Some(())
    });
}

pub fn open_url(url: &str) {
    with_env(|env, activity, class| {
        let text = env.new_string(url).ok()?;
        let _ = env.call_static_method(
            class,
            "openUrl",
            "(Landroid/app/Activity;Ljava/lang/String;)V",
            &[
                JValue::Object(activity),
                JValue::Object(&text),
            ],
        );
        Some(())
    });
}

/// Starts the in-process Firefox Go core, with its proxy on or off.
pub fn firefox_start(on: bool) -> Result<(), String> {
    with_env(|env, activity, class| {
        let res = env
            .call_static_method(
                class,
                "firefoxStart",
                "(Landroid/app/Activity;Z)Ljava/lang/String;",
                &[JValue::Object(activity), JValue::Bool(on as u8)],
            )
            .ok()?;
        let obj = res.l().ok()?;
        let text: String = env.get_string(&JString::from(obj)).ok()?.into();
        if text.is_empty() {
            Some(Ok(()))
        } else {
            Some(Err(text))
        }
    })
    .unwrap_or_else(|| Err("Could not start the Firefox engine.".into()))
}

pub fn firefox_stop() {
    with_env(|env, activity, class| {
        let _ = env.call_static_method(
            class,
            "firefoxStop",
            "(Landroid/app/Activity;)V",
            &[JValue::Object(activity)],
        );
        Some(())
    });
}

/// The private dashboard API port of the running Go core, once it is ready.
pub fn firefox_api_port() -> Option<u16> {
    with_env(|env, activity, class| {
        let res = env
            .call_static_method(
                class,
                "firefoxApiPort",
                "(Landroid/app/Activity;)I",
                &[JValue::Object(activity)],
            )
            .ok()?;
        let port = res.i().ok()?;
        if port > 0 && port <= u16::MAX as i32 {
            Some(port as u16)
        } else {
            None
        }
    })
}

/// True when the bundled WARP engine (`libaether.so`) exists for this device.
pub fn firefox_warp_available() -> bool {
    with_env(|env, activity, class| {
        let res = env
            .call_static_method(
                class,
                "firefoxWarpAvailable",
                "(Landroid/app/Activity;)Z",
                &[JValue::Object(activity)],
            )
            .ok()?;
        res.z().ok()
    })
    .unwrap_or(false)
}

/// Shows or hides the Android soft keyboard for the sign-in fields.
pub fn keyboard(show: bool) {
    with_env(|env, activity, class| {
        let _ = env.call_static_method(
            class,
            "keyboard",
            "(Landroid/app/Activity;Z)V",
            &[JValue::Object(activity), JValue::Bool(show as u8)],
        );
        Some(())
    });
}

static BACK_CONSUMABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tells the Activity whether the native UI wants the back key for itself.
pub fn set_back_consumable(consumable: bool) {
    if BACK_CONSUMABLE.swap(consumable, std::sync::atomic::Ordering::Relaxed) == consumable {
        return;
    }
    with_env(|env, activity, class| {
        let _ = env.call_static_method(
            class,
            "setBackConsumable",
            "(Landroid/app/Activity;Z)V",
            &[JValue::Object(activity), JValue::Bool(consumable as u8)],
        );
        Some(())
    });
}

/// True once after the Activity delivered a back key the UI asked for.
pub fn take_back_requested() -> bool {
    with_env(|env, activity, class| {
        let res = env
            .call_static_method(
                class,
                "takeBackRequested",
                "(Landroid/app/Activity;)Z",
                &[JValue::Object(activity)],
            )
            .ok()?;
        res.z().ok()
    })
    .unwrap_or(false)
}
