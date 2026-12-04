//! Minimal libretro host: loads a core, feeds it input, collects video and audio.
//!
//! libretro callbacks carry no user pointer, so the host state lives in globals: one
//! slot per running core (`HOSTS`), picked by the calling thread (`set_slot`). The
//! game itself is slot 0 on the main thread; shiny-hunt copies (see hunt.rs) each run
//! on their own thread, from their own copy of the core library, in slots 1 and up.

use libloading::Library;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::Path;
use std::sync::Mutex;

pub const MEMORY_SAVE_RAM: c_uint = 0;
pub const MEMORY_SYSTEM_RAM: c_uint = 2;

#[repr(C)]
struct GameInfo {
    path: *const c_char,
    data: *const c_void,
    size: usize,
    meta: *const c_char,
}

#[repr(C)]
struct SystemInfo {
    library_name: *const c_char,
    library_version: *const c_char,
    valid_extensions: *const c_char,
    need_fullpath: bool,
    block_extract: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Geometry {
    pub base_width: c_uint,
    pub base_height: c_uint,
    pub max_width: c_uint,
    pub max_height: c_uint,
    pub aspect_ratio: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Timing {
    pub fps: f64,
    pub sample_rate: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct AvInfo {
    pub geometry: Geometry,
    pub timing: Timing,
}

#[repr(C)]
struct Variable {
    key: *const c_char,
    value: *const c_char,
}

#[repr(C)]
struct Message {
    msg: *const c_char,
    frames: c_uint,
}

#[repr(C)]
struct HwRenderCallback {
    context_type: c_int,
    context_reset: Option<unsafe extern "C" fn()>,
    get_current_framebuffer: Option<unsafe extern "C" fn() -> usize>,
    get_proc_address: Option<unsafe extern "C" fn(*const c_char) -> *const c_void>,
    depth: bool,
    stencil: bool,
    bottom_left_origin: bool,
    version_major: c_uint,
    version_minor: c_uint,
    cache_context: bool,
    context_destroy: Option<unsafe extern "C" fn()>,
    debug_context: bool,
}

/// A core's request for an OpenGL context (SET_HW_RENDER).
#[derive(Clone, Copy, Debug)]
pub struct HwRequest {
    /// 1 = OpenGL (compatibility), 3 = OpenGL core profile
    pub context_type: i32,
    pub major: u32,
    pub minor: u32,
    pub depth: bool,
    pub stencil: bool,
    pub bottom_left: bool,
    pub reset: Option<unsafe extern "C" fn()>,
    pub destroy: Option<unsafe extern "C" fn()>,
}

unsafe extern "C" fn hw_get_framebuffer() -> usize {
    with_host(|h| h.fbo as usize).unwrap_or(0)
}

unsafe extern "C" fn hw_get_proc_address(sym: *const c_char) -> *const c_void {
    sdl2::sys::SDL_GL_GetProcAddress(sym) as *const c_void
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PixFmt {
    Rgb1555,
    Xrgb8888,
    Rgb565,
}

/// Everything the callbacks read or write.
pub struct Host {
    pub fmt: PixFmt,
    /// Tightly packed frame: RGB565 (2 bytes/px) or XRGB8888 (4 bytes/px).
    pub frame: Vec<u8>,
    pub frame_w: u32,
    pub frame_h: u32,
    pub frame_32bit: bool,
    pub frame_dirty: bool,
    pub audio: Vec<i16>,
    pub buttons: u16,
    pub analog: [[i16; 2]; 2],
    pub pointer: (i16, i16, bool),
    vars: HashMap<String, CString>,
    overrides: HashMap<String, String>,
    vars_dirty: bool,
    system_dir: CString,
    save_dir: CString,
    pub new_av: Option<AvInfo>,
    pub new_geometry: Option<Geometry>,
    pub messages: Vec<String>,
    pub hw: Option<HwRequest>,
    /// Framebuffer the core renders into, once the GL context exists.
    pub fbo: u32,
    /// Memory regions the core published with SET_MEMORY_MAPS.
    pub mem_maps: Vec<MemDesc>,
    /// The options the core declared (SET_VARIABLES), for Settings → Emulator cores.
    decls: Vec<CoreOpt>,
}

/// One option a core declares: its key, description and choices (the first is the default).
#[derive(Clone, Debug)]
pub struct CoreOpt {
    pub key: String,
    pub desc: String,
    pub choices: Vec<String>,
}

/// Parses SET_VARIABLES' "Description; first|second|third".
fn parse_decl(key: String, raw: &str) -> CoreOpt {
    let (desc, choices) = raw.split_once("; ").unwrap_or((raw, ""));
    CoreOpt { key, desc: desc.trim().to_string(), choices: choices.split('|').filter(|c| !c.is_empty()).map(str::to_string).collect() }
}

/// Options seen per core file this run: from a game that ran it, or from `core_options`.
static KNOWN_OPTS: Mutex<Option<HashMap<std::path::PathBuf, Vec<CoreOpt>>>> = Mutex::new(None);
/// What the probe's environment callback collects.
static PROBED: Mutex<Vec<CoreOpt>> = Mutex::new(Vec::new());

unsafe extern "C" fn probe_environment(cmd: c_uint, data: *mut c_void) -> bool {
    match cmd & !0x10000 {
        // GET_CORE_OPTIONS_VERSION: 0 makes cores fall back to SET_VARIABLES.
        52 if !data.is_null() => {
            *(data as *mut c_uint) = 0;
            true
        }
        16 if !data.is_null() => {
            let mut out = PROBED.lock().unwrap_or_else(|e| e.into_inner());
            out.clear();
            let mut p = data as *const Variable;
            while !(*p).key.is_null() {
                let key = CStr::from_ptr((*p).key).to_string_lossy().into_owned();
                let raw = if (*p).value.is_null() { String::new() } else { CStr::from_ptr((*p).value).to_string_lossy().into_owned() };
                out.push(parse_decl(key, &raw));
                p = p.add(1);
            }
            true
        }
        _ => false,
    }
}

fn opts_cache(core_path: &Path) -> std::path::PathBuf {
    let stem = core_path.file_stem().unwrap_or_default().to_string_lossy();
    crate::config::data_dir().join("core-options").join(format!("{stem}.txt"))
}

/// The options a core offers. Most cores declare them when handed their environment
/// callback, so the library is opened (never run) to ask; cores that declare them later
/// are read from what they said the last time a game ran them.
pub fn core_options(core_path: &Path) -> Vec<CoreOpt> {
    let mut known = KNOWN_OPTS.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_with(HashMap::new);
    if let Some(v) = known.get(core_path) {
        return v.clone();
    }
    let mut opts = Vec::new();
    if core_path.is_file() {
        unsafe {
            if let Ok(lib) = Library::new(core_path) {
                if let Ok(set_env) = lib.get::<unsafe extern "C" fn(unsafe extern "C" fn(c_uint, *mut c_void) -> bool)>(b"retro_set_environment\0") {
                    PROBED.lock().unwrap_or_else(|e| e.into_inner()).clear();
                    set_env(probe_environment);
                    opts = std::mem::take(&mut *PROBED.lock().unwrap_or_else(|e| e.into_inner()));
                }
                // Kept mapped, like a running core (see Core::_lib).
                std::mem::forget(lib);
            }
        }
    }
    if opts.is_empty() {
        opts = std::fs::read_to_string(opts_cache(core_path))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(k, v)| parse_decl(k.to_string(), v))
            .collect();
    }
    known.insert(core_path.to_path_buf(), opts.clone());
    opts
}

/// Remembers the options a running core declared (and saves them for next time).
fn remember_options(core_path: &Path, opts: Vec<CoreOpt>) {
    if opts.is_empty() {
        return;
    }
    let text: String = opts.iter().map(|o| format!("{}\t{}; {}\n", o.key, o.desc, o.choices.join("|"))).collect();
    let p = opts_cache(core_path);
    let _ = std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
    let _ = crate::config::write_atomic(&p, text.as_bytes());
    KNOWN_OPTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(core_path.to_path_buf(), opts);
}

/// One region of the emulated console's address space (from SET_MEMORY_MAPS).
#[derive(Clone, Copy, Debug)]
pub struct MemDesc {
    pub ptr: usize,
    pub offset: usize,
    pub start: usize,
    pub select: usize,
    pub disconnect: usize,
    pub len: usize,
}

#[repr(C)]
struct RawMemDesc {
    flags: u64,
    ptr: *mut c_void,
    offset: usize,
    start: usize,
    select: usize,
    disconnect: usize,
    len: usize,
    addrspace: *const c_char,
}

#[repr(C)]
struct RawMemMap {
    descriptors: *const RawMemDesc,
    num: c_uint,
}

/// How many cores can run at once (the game and its shiny-hunt copies).
pub const SLOTS: usize = 10;
#[allow(clippy::declare_interior_mutable_const)]
const NO_HOST: Mutex<Option<Host>> = Mutex::new(None);
static HOSTS: [Mutex<Option<Host>>; SLOTS] = [NO_HOST; SLOTS];

thread_local! {
    /// The slot this thread's core uses. Threads a core starts itself (Azahar's) see 0,
    /// which is right: only the game in slot 0 is ever a 3DS one.
    static SLOT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Makes this thread's cores use host slot `k` (0 = the game on the main thread).
pub fn set_slot(k: usize) {
    SLOT.with(|s| s.set(k.min(SLOTS - 1)));
}

/// True on the game's own slot (not a shiny-hunt copy, which runs a copied core file).
fn slot_is_main() -> bool {
    SLOT.with(|s| s.get()) == 0
}

fn host_slot() -> &'static Mutex<Option<Host>> {
    &HOSTS[SLOT.with(|s| s.get())]
}

pub fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    let mut guard = host_slot().lock().unwrap_or_else(|e| e.into_inner());
    guard.as_mut().map(f)
}

// ---- callbacks --------------------------------------------------------------

unsafe extern "C" fn environment(cmd: c_uint, data: *mut c_void) -> bool {
    let cmd = cmd & !0x10000; // strip RETRO_ENVIRONMENT_EXPERIMENTAL
    with_host(|h| match cmd {
        3 => {
            // GET_CAN_DUPE
            if !data.is_null() {
                *(data as *mut bool) = true;
            }
            true
        }
        6 => {
            // SET_MESSAGE
            let m = &*(data as *const Message);
            if !m.msg.is_null() {
                h.messages.push(CStr::from_ptr(m.msg).to_string_lossy().into_owned());
            }
            true
        }
        8 => true, // SET_PERFORMANCE_LEVEL
        9 => {
            *(data as *mut *const c_char) = h.system_dir.as_ptr();
            true
        }
        10 => {
            let f = *(data as *const c_int);
            h.fmt = match f {
                0 => PixFmt::Rgb1555,
                1 => PixFmt::Xrgb8888,
                2 => PixFmt::Rgb565,
                _ => return false,
            };
            true
        }
        11 => true, // SET_INPUT_DESCRIPTORS
        15 => {
            // GET_VARIABLE
            let v = &mut *(data as *mut Variable);
            if v.key.is_null() {
                return false;
            }
            let key = CStr::from_ptr(v.key).to_string_lossy();
            match h.vars.get(key.as_ref()) {
                Some(val) => {
                    v.value = val.as_ptr();
                    true
                }
                None => {
                    v.value = std::ptr::null();
                    false
                }
            }
        }
        16 => {
            // SET_VARIABLES: "Description; first|second|third", first is default
            let mut p = data as *const Variable;
            while !p.is_null() && !(*p).key.is_null() {
                let key = CStr::from_ptr((*p).key).to_string_lossy().into_owned();
                let desc = if (*p).value.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr((*p).value).to_string_lossy().into_owned()
                };
                let decl = parse_decl(key.clone(), &desc);
                let default = decl.choices.first().cloned().unwrap_or_default();
                // An override the core doesn't offer (a stale setting) is ignored.
                let val = h.overrides.get(&key).filter(|v| decl.choices.is_empty() || decl.choices.contains(v)).cloned().unwrap_or(default);
                h.decls.retain(|d| d.key != key);
                h.decls.push(decl);
                if std::env::var_os("LANTERN_DEBUG").is_some() {
                    eprintln!("option {key} = {val}   [{desc}]");
                }
                h.vars.insert(key, CString::new(val).unwrap_or_default());
                p = p.add(1);
            }
            h.vars_dirty = true;
            true
        }
        17 => {
            // GET_VARIABLE_UPDATE
            *(data as *mut bool) = std::mem::take(&mut h.vars_dirty);
            true
        }
        31 => {
            *(data as *mut *const c_char) = h.save_dir.as_ptr();
            true
        }
        32 => {
            h.new_av = Some(*(data as *const AvInfo));
            true
        }
        37 => {
            h.new_geometry = Some(*(data as *const Geometry));
            true
        }
        39 => {
            *(data as *mut c_uint) = 0; // English
            true
        }
        47 => {
            if !data.is_null() {
                *(data as *mut c_int) = 3; // video + audio enabled
            }
            true
        }
        36 => {
            // SET_MEMORY_MAPS: keep the regions so Lantern can read game RAM (HUD).
            if !data.is_null() {
                let m = &*(data as *const RawMemMap);
                h.mem_maps.clear();
                for i in 0..m.num as usize {
                    let d = &*m.descriptors.add(i);
                    if !d.ptr.is_null() && d.len > 0 {
                        h.mem_maps.push(MemDesc { ptr: d.ptr as usize, offset: d.offset, start: d.start, select: d.select, disconnect: d.disconnect, len: d.len });
                    }
                }
                if std::env::var_os("LANTERN_DEBUG").is_some() {
                    for d in &h.mem_maps {
                        eprintln!("memmap start={:#x} len={:#x} select={:#x} offset={:#x}", d.start, d.len, d.select, d.offset);
                    }
                }
            }
            true
        }
        51 => true, // GET_INPUT_BITMASKS
        14 => {
            // SET_HW_RENDER: only desktop OpenGL is offered.
            let cb = &mut *(data as *mut HwRenderCallback);
            if cb.context_type != 1 && cb.context_type != 3 {
                return false;
            }
            cb.get_current_framebuffer = Some(hw_get_framebuffer);
            cb.get_proc_address = Some(hw_get_proc_address);
            h.hw = Some(HwRequest {
                context_type: cb.context_type,
                major: cb.version_major,
                minor: cb.version_minor,
                depth: cb.depth,
                stencil: cb.stencil,
                bottom_left: cb.bottom_left_origin,
                reset: cb.context_reset,
                destroy: cb.context_destroy,
            });
            true
        }
        56 => {
            // GET_PREFERRED_HW_RENDER
            *(data as *mut c_uint) = 3;
            true
        }
        52 => {
            // GET_CORE_OPTIONS_VERSION: 0 makes cores fall back to SET_VARIABLES.
            *(data as *mut c_uint) = 0;
            true
        }
        _ => false,
    })
    .unwrap_or(false)
}

unsafe extern "C" fn video_refresh(data: *const c_void, w: c_uint, h: c_uint, pitch: usize) {
    if data.is_null() {
        return; // duped frame
    }
    if data as isize == -1 {
        with_host(|host| read_hw_frame(host, w, h));
        return;
    }
    with_host(|host| {
        let src = std::slice::from_raw_parts(data as *const u8, pitch * h as usize);
        let (bpp, is32) = match host.fmt {
            PixFmt::Xrgb8888 => (4, true),
            _ => (2, false),
        };
        let row = w as usize * bpp;
        host.frame.resize(row * h as usize, 0);
        for y in 0..h as usize {
            let s = &src[y * pitch..y * pitch + row];
            let d = &mut host.frame[y * row..(y + 1) * row];
            if host.fmt == PixFmt::Rgb1555 {
                for x in 0..w as usize {
                    let p = u16::from_le_bytes([s[x * 2], s[x * 2 + 1]]);
                    let r = (p >> 10) & 0x1f;
                    let g = (p >> 5) & 0x1f;
                    let b = p & 0x1f;
                    let o = (r << 11) | (g << 6) | (g >> 4) << 5 | b;
                    d[x * 2..x * 2 + 2].copy_from_slice(&o.to_le_bytes());
                }
            } else {
                d.copy_from_slice(s);
            }
        }
        host.frame_w = w;
        host.frame_h = h;
        host.frame_32bit = is32;
        host.frame_dirty = true;
    });
}

/// Copies the core's GL frame into `host.frame` (called with the core's context current).
unsafe fn read_hw_frame(host: &mut Host, w: c_uint, h: c_uint) {
    let Some(hw) = host.hw else { return };
    if host.fbo == 0 || w == 0 || h == 0 {
        return;
    }
    let (mut prev_read, mut prev_pack) = (0, 0);
    gl::GetIntegerv(gl::READ_FRAMEBUFFER_BINDING, &mut prev_read);
    gl::GetIntegerv(gl::PIXEL_PACK_BUFFER_BINDING, &mut prev_pack);
    gl::BindFramebuffer(gl::READ_FRAMEBUFFER, host.fbo);
    gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
    gl::PixelStorei(gl::PACK_ALIGNMENT, 4);
    gl::PixelStorei(gl::PACK_ROW_LENGTH, 0);
    let row = w as usize * 4;
    host.frame.resize(row * h as usize, 0);
    gl::ReadPixels(0, 0, w as i32, h as i32, gl::BGRA, gl::UNSIGNED_BYTE, host.frame.as_mut_ptr() as *mut c_void);
    gl::BindFramebuffer(gl::READ_FRAMEBUFFER, prev_read as u32);
    gl::BindBuffer(gl::PIXEL_PACK_BUFFER, prev_pack as u32);
    if hw.bottom_left {
        // GL rows start at the bottom; flip to top-down.
        let hh = h as usize;
        for y in 0..hh / 2 {
            let (a, b) = host.frame.split_at_mut((hh - 1 - y) * row);
            a[y * row..(y + 1) * row].swap_with_slice(&mut b[..row]);
        }
    }
    host.frame_w = w;
    host.frame_h = h;
    host.frame_32bit = true;
    host.frame_dirty = true;
}

unsafe extern "C" fn audio_sample(l: i16, r: i16) {
    with_host(|h| {
        h.audio.push(l);
        h.audio.push(r);
    });
}

unsafe extern "C" fn audio_batch(data: *const i16, frames: usize) -> usize {
    with_host(|h| {
        h.audio
            .extend_from_slice(std::slice::from_raw_parts(data, frames * 2));
    });
    frames
}

unsafe extern "C" fn input_poll() {}

unsafe extern "C" fn input_state(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16 {
    if port != 0 {
        return 0;
    }
    with_host(|h| match device & 0xff {
        1 => {
            if id == 256 {
                h.buttons as i16
            } else if id < 16 {
                ((h.buttons >> id) & 1) as i16
            } else {
                0
            }
        }
        5 => {
            if index < 2 && id < 2 {
                h.analog[index as usize][id as usize]
            } else {
                0
            }
        }
        6 => match id {
            0 => h.pointer.0,
            1 => h.pointer.1,
            2 => h.pointer.2 as i16,
            3 => h.pointer.2 as i16,
            _ => 0,
        },
        _ => 0,
    })
    .unwrap_or(0)
}

// ---- core --------------------------------------------------------------------

type FnVoid = unsafe extern "C" fn();

pub struct Core {
    run: FnVoid,
    reset: FnVoid,
    unload_game: FnVoid,
    deinit: FnVoid,
    serialize_size: unsafe extern "C" fn() -> usize,
    serialize: unsafe extern "C" fn(*mut c_void, usize) -> bool,
    unserialize: unsafe extern "C" fn(*const c_void, usize) -> bool,
    get_memory_data: unsafe extern "C" fn(c_uint) -> *mut c_void,
    get_memory_size: unsafe extern "C" fn(c_uint) -> usize,
    pub av: AvInfo,
    pub name: String,
    pub hw: Option<HwRequest>,
    /// Azahar (3DS): its own memory functions, since it exposes no memory to libretro.
    azahar: Option<Azahar>,
    _rom: Vec<u8>,
    _path: CString,
    /// Never unloaded: multithreaded cores (Azahar) crash if their code is unmapped
    /// while their worker threads wind down. Reopening returns the same handle.
    _lib: std::mem::ManuallyDrop<Library>,
}

/// Azahar's exported C++ functions for reading the running game's memory. The core is
/// loaded into Lantern's process, so these are called directly (Itanium ABI: `this` first).
#[derive(Clone, Copy)]
struct Azahar {
    system: *mut c_void,
    kernel_running: unsafe extern "C" fn(*mut c_void) -> bool,
    memory: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    get_pointer: unsafe extern "C" fn(*const c_void, u32) -> *const u8,
}

impl Azahar {
    unsafe fn find(lib: &Library) -> Option<Azahar> {
        let system: *mut c_void = *lib.get::<*mut c_void>(b"_ZN4Core6System10s_instanceE\0").ok()?;
        Some(Azahar {
            system,
            kernel_running: *lib.get(b"_ZN4Core6System13KernelRunningEv\0").ok()?,
            memory: *lib.get(b"_ZN4Core6System6MemoryEv\0").ok()?,
            get_pointer: *lib.get(b"_ZNK6Memory12MemorySystem10GetPointerEj\0").ok()?,
        })
    }

    /// Reads the game's memory at virtual address `addr`, page by page (pages aren't
    /// contiguous on the host).
    fn read(&self, addr: u32, buf: &mut [u8]) -> bool {
        const PAGE: usize = 0x1000;
        unsafe {
            if !(self.kernel_running)(self.system) {
                return false;
            }
            let mem = (self.memory)(self.system);
            if mem.is_null() {
                return false;
            }
            let mut done = 0;
            while done < buf.len() {
                let a = addr.wrapping_add(done as u32);
                let n = (PAGE - a as usize % PAGE).min(buf.len() - done);
                let p = (self.get_pointer)(mem, a);
                if p.is_null() {
                    return false;
                }
                std::ptr::copy_nonoverlapping(p, buf[done..].as_mut_ptr(), n);
                done += n;
            }
            true
        }
    }
}

/// Opens a core library. A shiny-hunt copy's own file binds to its own functions
/// first: otherwise a C++ core's shared template code (Azahar's) resolves to the game's
/// copy, and the two emulators end up driving one CPU.
unsafe fn open_core(path: &Path) -> Result<Library, libloading::Error> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if !slot_is_main() {
        use libloading::os::unix::{Library as UnixLibrary, RTLD_LAZY, RTLD_LOCAL};
        const RTLD_DEEPBIND: std::os::raw::c_int = 0x8;
        return UnixLibrary::open(Some(path), RTLD_LAZY | RTLD_LOCAL | RTLD_DEEPBIND).map(Library::from);
    }
    Library::new(path)
}

macro_rules! sym {
    ($lib:expr, $name:literal) => {
        *$lib
            .get(concat!($name, "\0").as_bytes())
            .map_err(|e| format!("core is missing {}: {e}", $name))?
    };
}

impl Core {
    pub fn load(
        core_path: &Path,
        rom: &Path,
        system_dir: &Path,
        save_dir: &Path,
        overrides: HashMap<String, String>,
    ) -> Result<Core, String> {
        *host_slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(Host {
            fmt: PixFmt::Rgb1555,
            frame: Vec::new(),
            frame_w: 0,
            frame_h: 0,
            frame_32bit: false,
            frame_dirty: false,
            audio: Vec::with_capacity(8192),
            buttons: 0,
            analog: [[0; 2]; 2],
            pointer: (0, 0, false),
            vars: HashMap::new(),
            overrides,
            vars_dirty: false,
            system_dir: CString::new(system_dir.to_string_lossy().as_bytes()).unwrap_or_default(),
            save_dir: CString::new(save_dir.to_string_lossy().as_bytes()).unwrap_or_default(),
            new_av: None,
            new_geometry: None,
            messages: Vec::new(),
            hw: None,
            fbo: 0,
            mem_maps: Vec::new(),
            decls: Vec::new(),
        });

        unsafe {
            let lib = open_core(core_path).map_err(|e| format!("could not open core {}: {e}", core_path.display()))?;
            let set_env: unsafe extern "C" fn(unsafe extern "C" fn(c_uint, *mut c_void) -> bool) =
                sym!(lib, "retro_set_environment");
            let set_video: unsafe extern "C" fn(
                unsafe extern "C" fn(*const c_void, c_uint, c_uint, usize),
            ) = sym!(lib, "retro_set_video_refresh");
            let set_sample: unsafe extern "C" fn(unsafe extern "C" fn(i16, i16)) =
                sym!(lib, "retro_set_audio_sample");
            let set_batch: unsafe extern "C" fn(unsafe extern "C" fn(*const i16, usize) -> usize) =
                sym!(lib, "retro_set_audio_sample_batch");
            let set_poll: unsafe extern "C" fn(unsafe extern "C" fn()) =
                sym!(lib, "retro_set_input_poll");
            let set_state: unsafe extern "C" fn(
                unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint) -> i16,
            ) = sym!(lib, "retro_set_input_state");
            let init: FnVoid = sym!(lib, "retro_init");
            let get_info: unsafe extern "C" fn(*mut SystemInfo) = sym!(lib, "retro_get_system_info");
            let get_av: unsafe extern "C" fn(*mut AvInfo) = sym!(lib, "retro_get_system_av_info");
            let load_game: unsafe extern "C" fn(*const GameInfo) -> bool =
                sym!(lib, "retro_load_game");
            let set_port: unsafe extern "C" fn(c_uint, c_uint) =
                sym!(lib, "retro_set_controller_port_device");

            set_env(environment);
            set_video(video_refresh);
            set_sample(audio_sample);
            set_batch(audio_batch);
            set_poll(input_poll);
            set_state(input_state);
            init();

            let mut info: SystemInfo = std::mem::zeroed();
            get_info(&mut info);
            let name = if info.library_name.is_null() {
                "core".into()
            } else {
                CStr::from_ptr(info.library_name).to_string_lossy().into_owned()
            };

            let path = CString::new(rom.to_string_lossy().as_bytes()).unwrap_or_default();
            let rom_data = if info.need_fullpath {
                Vec::new()
            } else {
                std::fs::read(rom).map_err(|e| format!("could not read {}: {e}", rom.display()))?
            };
            let gi = GameInfo {
                path: path.as_ptr(),
                data: if rom_data.is_empty() { std::ptr::null() } else { rom_data.as_ptr() as *const c_void },
                size: rom_data.len(),
                meta: std::ptr::null(),
            };
            if !load_game(&gi) {
                let deinit: FnVoid = sym!(lib, "retro_deinit");
                deinit();
                return Err(format!("{name} could not load {}", rom.display()));
            }
            set_port(0, 1);
            if slot_is_main() {
                remember_options(core_path, with_host(|h| h.decls.clone()).unwrap_or_default());
            }
            let mut av = AvInfo::default();
            get_av(&mut av);

            Ok(Core {
                run: sym!(lib, "retro_run"),
                reset: sym!(lib, "retro_reset"),
                unload_game: sym!(lib, "retro_unload_game"),
                deinit: sym!(lib, "retro_deinit"),
                serialize_size: sym!(lib, "retro_serialize_size"),
                serialize: sym!(lib, "retro_serialize"),
                unserialize: sym!(lib, "retro_unserialize"),
                get_memory_data: sym!(lib, "retro_get_memory_data"),
                get_memory_size: sym!(lib, "retro_get_memory_size"),
                av,
                name,
                hw: with_host(|h| h.hw).flatten(),
                azahar: Azahar::find(&lib),
                _rom: rom_data,
                _path: path,
                _lib: std::mem::ManuallyDrop::new(lib),
            })
        }
    }

    pub fn run(&mut self) {
        unsafe { (self.run)() }
        if let Some(Some(av)) = with_host(|h| h.new_av.take()) {
            self.av = av;
        }
        if let Some(Some(g)) = with_host(|h| h.new_geometry.take()) {
            self.av.geometry = g;
        }
    }

    /// Call once the GL context and framebuffer for `hw` exist and are current.
    pub fn context_ready(&mut self, fbo: u32) {
        with_host(|h| h.fbo = fbo);
        if let Some(reset) = self.hw.and_then(|h| h.reset) {
            unsafe { reset() };
        }
    }

    pub fn reset(&mut self) {
        unsafe { (self.reset)() }
    }

    pub fn save_state(&mut self) -> Option<Vec<u8>> {
        unsafe {
            let n = (self.serialize_size)();
            if n == 0 {
                return None;
            }
            let mut buf = vec![0u8; n];
            (self.serialize)(buf.as_mut_ptr() as *mut c_void, n).then_some(buf)
        }
    }

    pub fn load_state(&mut self, data: &[u8]) -> bool {
        unsafe { (self.unserialize)(data.as_ptr() as *const c_void, data.len()) }
    }

    /// Reads `buf.len()` bytes of the console's memory at bus address `addr`, from the
    /// core's memory maps, or from its main RAM (placed at 0x02000000 on GBA and DS).
    pub fn read_mem(&mut self, addr: u32, buf: &mut [u8]) -> bool {
        if let Some(a) = &self.azahar {
            return a.read(addr, buf);
        }
        let addr = addr as usize;
        let n = buf.len();
        let maps = with_host(|h| h.mem_maps.clone()).unwrap_or_default();
        for d in &maps {
            let hit = if d.select == 0 {
                addr >= d.start && addr + n <= d.start + d.len
            } else {
                (addr & d.select) == (d.start & d.select)
            };
            if !hit {
                continue;
            }
            let rel = (addr - d.start) & !d.disconnect;
            let rel = if d.select != 0 { rel % d.len } else { rel };
            if rel + n > d.len {
                continue;
            }
            unsafe { std::ptr::copy_nonoverlapping((d.ptr + d.offset + rel) as *const u8, buf.as_mut_ptr(), n) };
            return true;
        }
        unsafe {
            let size = (self.get_memory_size)(MEMORY_SYSTEM_RAM);
            let p = (self.get_memory_data)(MEMORY_SYSTEM_RAM) as *const u8;
            if p.is_null() || size == 0 || addr < 0x0200_0000 {
                return false;
            }
            let rel = addr - 0x0200_0000;
            if rel + n > size {
                return false;
            }
            std::ptr::copy_nonoverlapping(p.add(rel), buf.as_mut_ptr(), n);
        }
        true
    }

    pub fn read_u32(&mut self, addr: u32) -> Option<u32> {
        let mut b = [0u8; 4];
        self.read_mem(addr, &mut b).then(|| u32::from_le_bytes(b))
    }

    pub fn read_u16(&mut self, addr: u32) -> Option<u16> {
        let mut b = [0u8; 2];
        self.read_mem(addr, &mut b).then(|| u16::from_le_bytes(b))
    }

    /// The core's battery save memory, if it exposes one.
    pub fn sram(&mut self) -> Option<&mut [u8]> {
        unsafe {
            let n = (self.get_memory_size)(MEMORY_SAVE_RAM);
            let p = (self.get_memory_data)(MEMORY_SAVE_RAM) as *mut u8;
            (n > 0 && !p.is_null()).then(|| std::slice::from_raw_parts_mut(p, n))
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        unsafe {
            // GPU cores release their renderer in context_destroy, which needs the game
            // still loaded (Azahar crashes in GPU::ReleaseRenderer otherwise).
            if let Some(destroy) = self.hw.and_then(|h| h.destroy) {
                destroy();
            }
            (self.unload_game)();
            (self.deinit)();
        }
        *host_slot().lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
