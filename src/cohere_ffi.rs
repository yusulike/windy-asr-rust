use anyhow::{anyhow, Context, Result};
use libloading::Library;
use log::{error, info, warn};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_float, c_int, c_void};
use std::path::Path;
use std::sync::OnceLock;

pub const TRANSCRIBE_OK: c_int = 0;
pub const TRANSCRIBE_ERR_OUTPUT_TRUNCATED: c_int = 18;
pub const TRANSCRIBE_ERR_OUTPUT_REPETITION: c_int = 19;
pub const TRANSCRIBE_ERR_INPUT_TOO_SHORT: c_int = 21;

pub const TRANSCRIBE_TIMESTAMPS_NONE: c_int = 0;
pub const TRANSCRIBE_TRANSCRIPT_STYLE_DEFAULT: c_int = 0;
pub const TRANSCRIBE_TRANSCRIPT_STYLE_VERBATIM: c_int = 1;
pub const TRANSCRIBE_TRANSCRIPT_STYLE_CLEAN: c_int = 2;

pub const TRANSCRIBE_BACKEND_AUTO: c_int = 0;
pub const TRANSCRIBE_BACKEND_CPU: c_int = 1;
pub const TRANSCRIBE_BACKEND_VULKAN: c_int = 3;
pub const TRANSCRIBE_BACKEND_CUDA: c_int = 5;

const TRANSCRIBE_LOG_LEVEL_WARN: c_int = 2;
const TRANSCRIBE_LOG_LEVEL_ERROR: c_int = 3;

pub const TRANSCRIBE_FEATURE_TRANSCRIPT_STYLE: c_int = 11;

unsafe extern "C" fn transcribe_log_callback(
    level: c_int,
    text: *const c_char,
    _user_data: *mut c_void,
) {
    if text.is_null() {
        return;
    }
    if level != TRANSCRIBE_LOG_LEVEL_WARN && level != TRANSCRIBE_LOG_LEVEL_ERROR {
        return;
    }
    if let Ok(msg) = CStr::from_ptr(text).to_str() {
        let trimmed = msg.trim();
        if trimmed.is_empty() {
            return;
        }
        if level == TRANSCRIBE_LOG_LEVEL_ERROR {
            error!("transcribe.dll: {}", trimmed);
        } else {
            warn!("transcribe.dll: {}", trimmed);
        }
    }
}

#[repr(C)]
pub struct TranscribeModelLoadParams {
    pub struct_size: u64,
    pub backend: c_int,
    pub device: *mut c_void,
    pub no_mmap: bool,
    pub metadata_only: bool,
}

#[repr(C)]
pub struct TranscribeSessionParams {
    pub struct_size: u64,
    pub n_threads: c_int,
    pub kv_type: c_int,
    pub n_ctx: i32,
}

#[repr(C)]
pub struct TranscribeRunParams {
    pub struct_size: u64,
    pub task: c_int,
    pub timestamps: c_int,
    pub pnc: c_int,
    pub itn: c_int,
    pub diarize: c_int,
    pub language: *const c_char,
    pub target_language: *const c_char,
    pub keep_special_tags: bool,
    pub family: *const c_void,
    pub spec_k_drafts: i32,
    pub vocabulary: *const *const c_char,
    pub n_vocabulary: i32,
    pub prompt: *const c_char,
    pub prefix: *const c_char,
    pub transcript_style: c_int,
}

#[cfg(windows)]
extern "system" {
    fn SetDllDirectoryW(lpPathName: *const u16) -> i32;
}

#[cfg(windows)]
fn add_windows_dll_search_dir(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
}

struct TranscribeApi {
    _lib: Library,
    init_backends: unsafe extern "C" fn(*const c_char) -> c_int,
    model_load_params_init: unsafe extern "C" fn(*mut TranscribeModelLoadParams),
    model_load_file:
        unsafe extern "C" fn(*const c_char, *const TranscribeModelLoadParams, *mut *mut c_void) -> c_int,
    model_free: unsafe extern "C" fn(*mut c_void),
    model_backend: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    model_supports: unsafe extern "C" fn(*mut c_void, c_int) -> bool,
    session_params_init: unsafe extern "C" fn(*mut TranscribeSessionParams),
    session_init:
        unsafe extern "C" fn(*mut c_void, *const TranscribeSessionParams, *mut *mut c_void) -> c_int,
    session_free: unsafe extern "C" fn(*mut c_void),
    run_params_init: unsafe extern "C" fn(*mut TranscribeRunParams),
    run: unsafe extern "C" fn(*mut c_void, *const c_float, c_int, *const TranscribeRunParams) -> c_int,
    full_text: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    status_string: unsafe extern "C" fn(c_int) -> *const c_char,
}

// Library handles and function pointers are immutable once loaded.
unsafe impl Send for TranscribeApi {}
unsafe impl Sync for TranscribeApi {}

static GLOBAL_API: OnceLock<TranscribeApi> = OnceLock::new();

fn load_api(native_dir: &Path) -> Result<&'static TranscribeApi> {
    if let Some(api) = GLOBAL_API.get() {
        return Ok(api);
    }

    #[cfg(windows)]
    add_windows_dll_search_dir(native_dir);

    let dll_path = native_dir.join("transcribe.dll");
    let lib = unsafe { Library::new(&dll_path) }
        .with_context(|| format!("Failed to load {}", dll_path.display()))?;

    let api = unsafe {
        let init_backends: unsafe extern "C" fn(*const c_char) -> c_int =
            *lib.get(b"transcribe_init_backends\0")?;
        let model_load_params_init = *lib.get(b"transcribe_model_load_params_init\0")?;
        let model_load_file = *lib.get(b"transcribe_model_load_file\0")?;
        let model_free = *lib.get(b"transcribe_model_free\0")?;
        let model_backend = *lib.get(b"transcribe_model_backend\0")?;
        let model_supports = *lib.get(b"transcribe_model_supports\0")?;
        let session_params_init = *lib.get(b"transcribe_session_params_init\0")?;
        let session_init = *lib.get(b"transcribe_session_init\0")?;
        let session_free = *lib.get(b"transcribe_session_free\0")?;
        let run_params_init = *lib.get(b"transcribe_run_params_init\0")?;
        let run = *lib.get(b"transcribe_run\0")?;
        let full_text = *lib.get(b"transcribe_full_text\0")?;
        let status_string = *lib.get(b"transcribe_status_string\0")?;

        // INFO/DEBUG 스팸(예: cohere_v2@629: sched buffer ...)을 억제하고 WARN/ERROR만 로깅
        if let Ok(log_set) = lib.get::<unsafe extern "C" fn(
            Option<unsafe extern "C" fn(c_int, *const c_char, *mut c_void)>,
            *mut c_void,
        )>(b"transcribe_log_set\0")
        {
            (*log_set)(Some(transcribe_log_callback), std::ptr::null_mut());
        }

        let dir_cstr = CString::new(native_dir.to_string_lossy().as_ref())?;
        let st = (init_backends)(dir_cstr.as_ptr());
        if st != TRANSCRIBE_OK {
            warn!("transcribe_init_backends returned status {}", st);
        }

        TranscribeApi {
            _lib: lib,
            init_backends,
            model_load_params_init,
            model_load_file,
            model_free,
            model_backend,
            model_supports,
            session_params_init,
            session_init,
            session_free,
            run_params_init,
            run,
            full_text,
            status_string,
        }
    };

    let _ = GLOBAL_API.set(api);
    Ok(GLOBAL_API.get().unwrap())
}

pub struct CohereEngine {
    api: &'static TranscribeApi,
    model_ptr: *mut c_void,
    session_ptr: *mut c_void,
    supports_transcript_style: bool,
    active_backend: String,
}

// Engine is owned by a single dedicated inference worker thread.
unsafe impl Send for CohereEngine {}

impl CohereEngine {
    pub fn load(native_dir: &Path, model_path: &Path, backend_name: &str) -> Result<Self> {
        let api = load_api(native_dir)?;
        if !model_path.is_file() {
            return Err(anyhow!("Cohere GGUF model not found: {}", model_path.display()));
        }

        let backend = match backend_name.to_lowercase().as_str() {
            "cuda" => TRANSCRIBE_BACKEND_CUDA,
            "vulkan" => TRANSCRIBE_BACKEND_VULKAN,
            "cpu" => TRANSCRIBE_BACKEND_CPU,
            _ => TRANSCRIBE_BACKEND_AUTO,
        };

        let mut load_params: TranscribeModelLoadParams = unsafe { std::mem::zeroed() };
        unsafe { (api.model_load_params_init)(&mut load_params) };
        load_params.backend = backend;

        let path_cstr = CString::new(model_path.to_string_lossy().as_ref())?;
        let mut model_ptr: *mut c_void = std::ptr::null_mut();
        let st = unsafe { (api.model_load_file)(path_cstr.as_ptr(), &load_params, &mut model_ptr) };
        if st != TRANSCRIBE_OK || model_ptr.is_null() {
            return Err(anyhow!(
                "transcribe_model_load_file failed: {} (status {})",
                status_msg(api, st),
                st
            ));
        }

        let mut sess_params: TranscribeSessionParams = unsafe { std::mem::zeroed() };
        unsafe { (api.session_params_init)(&mut sess_params) };

        let mut session_ptr: *mut c_void = std::ptr::null_mut();
        let st_s = unsafe { (api.session_init)(model_ptr, &sess_params, &mut session_ptr) };
        if st_s != TRANSCRIBE_OK || session_ptr.is_null() {
            unsafe { (api.model_free)(model_ptr) };
            return Err(anyhow!(
                "transcribe_session_init failed: {} (status {})",
                status_msg(api, st_s),
                st_s
            ));
        }

        let supports_transcript_style =
            unsafe { (api.model_supports)(model_ptr, TRANSCRIBE_FEATURE_TRANSCRIPT_STYLE) };
        let active_backend = unsafe {
            let p = (api.model_backend)(model_ptr);
            if p.is_null() {
                backend_name.to_string()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        info!(
            "CohereEngine loaded {} (requested={}, active_backend={}, supports_style={})",
            model_path.display(),
            backend_name,
            active_backend,
            supports_transcript_style
        );

        Ok(Self {
            api,
            model_ptr,
            session_ptr,
            supports_transcript_style,
            active_backend,
        })
    }

    pub fn active_backend(&self) -> &str {
        &self.active_backend
    }

    pub fn transcribe_safe(
        &mut self,
        pcm_f32: &[f32],
        language: Option<&str>,
        style: &str,
    ) -> Result<String> {
        self.transcribe_recursive(pcm_f32, language, style, 0)
    }

    fn transcribe_recursive(
        &mut self,
        pcm_f32: &[f32],
        language: Option<&str>,
        style: &str,
        depth: u8,
    ) -> Result<String> {
        // 0.15s 미만은 스킵
        if pcm_f32.len() < 2400 {
            return Ok(String::new());
        }

        let mut run_params: TranscribeRunParams = unsafe { std::mem::zeroed() };
        unsafe { (self.api.run_params_init)(&mut run_params) };
        run_params.timestamps = TRANSCRIBE_TIMESTAMPS_NONE;

        let lang_cstr = match language {
            Some(l) if !l.trim().is_empty() && l != "auto" => {
                let mapped = if l == "yue" { "zh" } else { l };
                Some(CString::new(mapped)?)
            }
            _ => None,
        };
        if let Some(ref c) = lang_cstr {
            run_params.language = c.as_ptr();
        }

        if self.supports_transcript_style {
            run_params.transcript_style = match style {
                "verbatim" => TRANSCRIBE_TRANSCRIPT_STYLE_VERBATIM,
                "default" => TRANSCRIBE_TRANSCRIPT_STYLE_DEFAULT,
                _ => TRANSCRIBE_TRANSCRIPT_STYLE_CLEAN,
            };
        }

        let st = unsafe {
            (self.api.run)(
                self.session_ptr,
                pcm_f32.as_ptr(),
                pcm_f32.len() as c_int,
                &run_params,
            )
        };

        match st {
            TRANSCRIBE_OK => Ok(self.read_full_text()),
            TRANSCRIBE_ERR_INPUT_TOO_SHORT => Ok(String::new()),
            TRANSCRIBE_ERR_OUTPUT_TRUNCATED | TRANSCRIBE_ERR_OUTPUT_REPETITION => {
                // 충분히 길면(>= 4s) 절반으로 분할하여 재귀 재시도
                if depth < 2 && pcm_f32.len() >= 16_000 * 4 {
                    warn!(
                        "Cohere status {} on {:.2}s audio (depth={}); splitting and retrying",
                        st,
                        pcm_f32.len() as f32 / 16_000.0,
                        depth
                    );
                    let mid = pcm_f32.len() / 2;
                    let left = self.transcribe_recursive(&pcm_f32[..mid], language, style, depth + 1)?;
                    let right =
                        self.transcribe_recursive(&pcm_f32[mid..], language, style, depth + 1)?;
                    let merged = [left.trim(), right.trim()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    return Ok(merged);
                }
                if st == TRANSCRIBE_ERR_OUTPUT_TRUNCATED {
                    let partial = self.read_full_text();
                    if !partial.is_empty() {
                        warn!("Cohere OutputTruncated recovered partial: '{}'", partial);
                        return Ok(partial);
                    }
                }
                warn!("Cohere status {} skipped", st);
                Ok(String::new())
            }
            other => Err(anyhow!(
                "transcribe_run failed: {} (status {})",
                status_msg(self.api, other),
                other
            )),
        }
    }

    fn read_full_text(&self) -> String {
        let ptr = unsafe { (self.api.full_text)(self.session_ptr) };
        if ptr.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .trim()
            .to_string()
    }
}

impl Drop for CohereEngine {
    fn drop(&mut self) {
        if !self.session_ptr.is_null() {
            unsafe { (self.api.session_free)(self.session_ptr) };
            self.session_ptr = std::ptr::null_mut();
        }
        if !self.model_ptr.is_null() {
            unsafe { (self.api.model_free)(self.model_ptr) };
            self.model_ptr = std::ptr::null_mut();
        }
        info!("CohereEngine resources released");
    }
}

fn status_msg(api: &TranscribeApi, status: c_int) -> String {
    let ptr = unsafe { (api.status_string)(status) };
    if ptr.is_null() {
        return "unknown".to_string();
    }
    unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
}
