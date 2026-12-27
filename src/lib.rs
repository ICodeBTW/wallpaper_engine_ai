use std::ffi::{CStr, c_char, c_void};
use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

const MPV_FORMAT_INT64: i32 = 4;
const MPV_FORMAT_DOUBLE: i32 = 5;
const MPV_RENDER_PARAM_INVALID: i32 = 0;
const MPV_RENDER_PARAM_API_TYPE: i32 = 1;

const MPV_RENDER_PARAM_SW_SIZE: i32 = 17;
const MPV_RENDER_PARAM_SW_FORMAT: i32 = 18;
const MPV_RENDER_PARAM_SW_STRIDE: i32 = 19;
const MPV_RENDER_PARAM_SW_POINTER: i32 = 20;
const MPV_RENDER_UPDATE_FRAME: u64 = 1;

#[repr(C)]
struct MpvRenderParam {
    kind: i32,
    data: *mut c_void,
}

#[link(name = "mpv")]
unsafe extern "C" {
    fn mpv_create() -> *mut c_void;
    fn mpv_initialize(ctx: *mut c_void) -> i32;
    fn mpv_terminate_destroy(ctx: *mut c_void);
    fn mpv_set_property_string(ctx: *mut c_void, name: *const c_char, value: *const c_char) -> i32;
    fn mpv_get_property(
        ctx: *mut c_void,
        name: *const c_char,
        format: i32,
        out: *mut c_void,
    ) -> i32;
    fn mpv_get_property_string(ctx: *mut c_void, name: *const c_char) -> *mut c_char;
    fn mpv_free(data: *mut c_void);
    fn mpv_command(ctx: *mut c_void, args: *const *const c_char) -> i32;
    fn mpv_render_context_create(
        res: *mut *mut c_void,
        mpv: *mut c_void,
        params: *const MpvRenderParam,
    ) -> i32;
    fn mpv_render_context_free(ctx: *mut c_void);
    fn mpv_render_context_update(ctx: *mut c_void) -> u64;
    fn mpv_render_context_render(ctx: *mut c_void, params: *const MpvRenderParam) -> i32;
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct WeFrameInfo {
    pub frame_number: i64,
    pub playback_time: f64,
}

struct Engine {
    mpv: *mut c_void,
    render: *mut c_void,
    width: i32,
    height: i32,
}

fn set_option(mpv: *mut c_void, name: &CStr, value: &CStr) -> bool {
    unsafe { mpv_set_property_string(mpv, name.as_ptr(), value.as_ptr()) >= 0 }
}

fn get_int64(mpv: *mut c_void, name: &CStr) -> Option<i64> {
    let mut value = 0i64;
    let rc = unsafe {
        mpv_get_property(
            mpv,
            name.as_ptr(),
            MPV_FORMAT_INT64,
            &mut value as *mut _ as *mut c_void,
        )
    };
    (rc >= 0).then_some(value)
}

fn get_double(mpv: *mut c_void, name: &CStr) -> Option<f64> {
    let mut value = 0.0f64;
    let rc = unsafe {
        mpv_get_property(
            mpv,
            name.as_ptr(),
            MPV_FORMAT_DOUBLE,
            &mut value as *mut _ as *mut c_void,
        )
    };
    (rc >= 0).then_some(value)
}

fn release(engine: *mut Engine) {
    if engine.is_null() {
        return;
    }
    unsafe {
        let engine = Box::from_raw(engine);
        mpv_render_context_free(engine.render);
        mpv_terminate_destroy(engine.mpv);
    }
}

/// # Safety
/// `clip_path` must be a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_create(clip_path: *const c_char) -> *mut c_void {
    if clip_path.is_null() {
        return ptr::null_mut();
    }
    let clip_path = unsafe { CStr::from_ptr(clip_path) };
    if clip_path.to_bytes().is_empty() {
        return ptr::null_mut();
    }

    unsafe {
        let mpv = mpv_create();
        if mpv.is_null() {
            return ptr::null_mut();
        }

        let options = [
            (c"config", c"no"),
            (c"vo", c"libmpv"),
            (c"ao", c"null"),
            (c"loop-file", c"no"),
            (c"merge-files", c"yes"),
            (c"loop-playlist", c"inf"),
            (c"mute", c"yes"),
            (c"untimed", c"yes"),
            (c"hwdec", c"auto-safe"),
            (c"msg-level", c"all=error"),
        ];
        for (name, value) in options {
            if !set_option(mpv, name, value) {
                mpv_terminate_destroy(mpv);
                return ptr::null_mut();
            }
        }

        // The render context must exist before video initialization so libmpv
        // does not fall back to opening its own window.
        let mut render = ptr::null_mut();
        let api_type = c"sw";
        let params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if mpv_render_context_create(&mut render, mpv, params.as_ptr()) < 0 {
            mpv_terminate_destroy(mpv);
            return ptr::null_mut();
        }

        if mpv_initialize(mpv) < 0 {
            mpv_render_context_free(render);
            mpv_terminate_destroy(mpv);
            return ptr::null_mut();
        }

        let load_args = [
            c"loadfile".as_ptr(),
            clip_path.as_ptr(),
            c"replace".as_ptr(),
            ptr::null(),
        ];
        if mpv_command(mpv, load_args.as_ptr()) < 0 {
            mpv_render_context_free(render);
            mpv_terminate_destroy(mpv);
            return ptr::null_mut();
        }
        // --loop-file=inf seeks back to the start and drops the clip's first
        // frame on each repeat. Merging repeated entries into one timeline
        // plays every frame in order across the Loop Boundary with no seek.
        let append_args = [
            c"loadfile".as_ptr(),
            clip_path.as_ptr(),
            c"append".as_ptr(),
            ptr::null(),
        ];
        for _ in 0..20 {
            if mpv_command(mpv, append_args.as_ptr()) < 0 {
                mpv_render_context_free(render);
                mpv_terminate_destroy(mpv);
                return ptr::null_mut();
            }
        }

        let deadline = Instant::now() + Duration::from_secs(5);
        let (mut width, mut height) = (320, 180);
        while Instant::now() < deadline {
            if let (Some(w), Some(h)) = (
                get_int64(mpv, c"video-params/w"),
                get_int64(mpv, c"video-params/h"),
            ) && w > 0
                && h > 0
            {
                width = w as i32;
                height = h as i32;
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        Box::into_raw(Box::new(Engine {
            mpv,
            render,
            width,
            height,
        })) as *mut c_void
    }
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_resize(engine: *mut c_void, width: i32, height: i32) -> i32 {
    if engine.is_null() || width <= 0 || height <= 0 {
        return -1;
    }
    let engine = unsafe { &mut *(engine as *mut Engine) };
    engine.width = width;
    engine.height = height;
    0
}

/// # Safety
/// `engine` must be a live handle, `buffer` must be writable for `buffer_len`
/// bytes, and `info` must be either null or a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_render(
    engine: *mut c_void,
    buffer: *mut u8,
    buffer_len: usize,
    info: *mut WeFrameInfo,
) -> i32 {
    if engine.is_null() || buffer.is_null() {
        return -1;
    }
    let engine = unsafe { &mut *(engine as *mut Engine) };
    let required = (engine.width as usize) * (engine.height as usize) * 4;
    if required == 0 || buffer_len < required {
        return -1;
    }

    unsafe {
        if mpv_render_context_update(engine.render) & MPV_RENDER_UPDATE_FRAME == 0 {
            return 1;
        }

        let size = [engine.width, engine.height];
        let format = c"rgb0";
        let stride = (engine.width as usize) * 4;
        let params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_FORMAT,
                data: format.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_STRIDE,
                data: (&stride as *const usize) as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_POINTER,
                data: buffer as *mut c_void,
            },
            /*  */
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if mpv_render_context_render(engine.render, params.as_ptr()) < 0 {
            return -1;
        }

        if !info.is_null() {
            (*info).frame_number = get_int64(engine.mpv, c"estimated-frame-number").unwrap_or(0);
            (*info).playback_time = get_double(engine.mpv, c"playback-time").unwrap_or(0.0);
        }
    }
    0
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_is_muted(engine: *mut c_void) -> i32 {
    if engine.is_null() {
        return 0;
    }
    let engine = unsafe { &*(engine as *const Engine) };
    unsafe {
        let value = mpv_get_property_string(engine.mpv, c"mute".as_ptr());
        if value.is_null() {
            return 0;
        }
        let muted = CStr::from_ptr(value).to_bytes() == b"yes";
        mpv_free(value as *mut c_void);
        i32::from(muted)
    }
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create` or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_destroy(engine: *mut c_void) {
    release(engine as *mut Engine);
}
