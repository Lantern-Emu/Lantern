//! OpenGL contexts for cores that draw on the GPU (3DS): the game's own, on Lantern's
//! window, and a hidden one per shiny-hunt copy, which renders on its own thread.

use crate::retro::HwRequest;

/// Sets the context attributes `hw` asks for; the next context made gets them.
fn set_attrs(video: &sdl2::VideoSubsystem, hw: HwRequest) {
    let attr = video.gl_attr();
    if hw.context_type == 3 {
        attr.set_context_profile(sdl2::video::GLProfile::Core);
        if cfg!(target_os = "macos") {
            // macOS only makes forward-compatible core contexts, 3.2 up to 4.1.
            attr.set_context_flags().forward_compatible().set();
            let (maj, min) = if (hw.major, hw.minor) > (4, 1) { (4, 1) } else { (hw.major.max(3), if hw.major <= 3 { hw.minor.max(2) } else { hw.minor }) };
            attr.set_context_version(maj as u8, min as u8);
        } else {
            attr.set_context_version(hw.major.max(3) as u8, hw.minor as u8);
        }
    } else {
        attr.set_context_profile(sdl2::video::GLProfile::Compatibility);
    }
    attr.set_share_with_current_context(false);
}

/// The framebuffer a core renders into. Made and freed with its context current.
pub struct Fbo {
    pub id: u32,
    tex: u32,
    rb: u32,
}

impl Fbo {
    pub fn new(w: u32, h: u32, depth_stencil: bool) -> Result<Fbo, String> {
        let (w, h) = (w.clamp(1, 8192) as i32, h.clamp(1, 8192) as i32);
        let (mut id, mut tex, mut rb) = (0, 0, 0);
        unsafe {
            gl::GenFramebuffers(1, &mut id);
            gl::BindFramebuffer(gl::FRAMEBUFFER, id);
            gl::GenTextures(1, &mut tex);
            gl::BindTexture(gl::TEXTURE_2D, tex);
            gl::TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, w, h, 0, gl::RGBA, gl::UNSIGNED_BYTE, std::ptr::null());
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as i32);
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as i32);
            gl::FramebufferTexture2D(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, tex, 0);
            if depth_stencil {
                gl::GenRenderbuffers(1, &mut rb);
                gl::BindRenderbuffer(gl::RENDERBUFFER, rb);
                gl::RenderbufferStorage(gl::RENDERBUFFER, gl::DEPTH24_STENCIL8, w, h);
                gl::FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::DEPTH_STENCIL_ATTACHMENT, gl::RENDERBUFFER, rb);
            }
            let status = gl::CheckFramebufferStatus(gl::FRAMEBUFFER);
            gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
            let fbo = Fbo { id, tex, rb };
            if status != gl::FRAMEBUFFER_COMPLETE {
                return Err(format!("framebuffer incomplete ({status:#x})"));
            }
            eprintln!("lantern: {w}x{h} framebuffer");
            Ok(fbo)
        }
    }
}

impl Drop for Fbo {
    fn drop(&mut self) {
        unsafe {
            gl::DeleteFramebuffers(1, &self.id);
            gl::DeleteTextures(1, &self.tex);
            if self.rb != 0 {
                gl::DeleteRenderbuffers(1, &self.rb);
            }
        }
    }
}

/// The game's context and framebuffer, on Lantern's window.
pub struct GlState {
    // Field order: the framebuffer is freed while its context still exists.
    pub fbo: Fbo,
    ctx: sdl2::video::GLContext,
    window: sdl2::video::Window,
}

impl GlState {
    pub fn create(window: &sdl2::video::Window, hw: HwRequest, w: u32, h: u32) -> Result<GlState, String> {
        let video = window.subsystem();
        set_attrs(video, hw);
        let ctx = window.gl_create_context().map_err(|e| format!("OpenGL {}.{} context: {e}", hw.major, hw.minor))?;
        window.gl_make_current(&ctx)?;
        gl::load_with(|s| video.gl_get_proc_address(s) as *const _);
        let fbo = Fbo::new(w, h, hw.depth || hw.stencil)?;
        eprintln!("lantern: GL {}.{} context", hw.major, hw.minor);
        Ok(GlState { fbo, ctx, window: window.clone() })
    }

    pub fn make_current(&self) {
        let _ = self.window.gl_make_current(&self.ctx);
    }

    /// For making shiny-hunt copies' contexts.
    pub fn video(&self) -> sdl2::VideoSubsystem {
        self.window.subsystem().clone()
    }
}

impl Drop for GlState {
    fn drop(&mut self) {
        // The framebuffer (dropped after this) is freed with the context current.
        self.make_current();
    }
}

/// A hidden window and context for a shiny-hunt copy. Made on the main thread (windows
/// must be), then made current on the copy's own thread by [`Hidden::handle`].
pub struct Hidden {
    // Field order: the context goes before its window.
    ctx: sdl2::video::GLContext,
    window: sdl2::video::Window,
}

impl Hidden {
    /// Leaves no context current: the caller makes its own current again.
    pub fn new(video: &sdl2::VideoSubsystem, hw: HwRequest) -> Result<Hidden, String> {
        let window = video.window("Lantern hunt", 64, 64).hidden().opengl().build().map_err(|e| e.to_string())?;
        set_attrs(video, hw);
        let ctx = window.gl_create_context().map_err(|e| format!("OpenGL {}.{} context: {e}", hw.major, hw.minor))?;
        unsafe { sdl2::sys::SDL_GL_MakeCurrent(window.raw(), std::ptr::null_mut()) };
        Ok(Hidden { ctx, window })
    }

    /// What the copy's thread needs to use this context.
    pub fn handle(&self) -> HiddenHandle {
        HiddenHandle { window: self.window.raw(), ctx: unsafe { self.ctx.raw() } }
    }
}

/// A [`Hidden`] context, used from one thread at a time. The `Hidden` must outlive it.
pub struct HiddenHandle {
    window: *mut sdl2::sys::SDL_Window,
    ctx: sdl2::sys::SDL_GLContext,
}

// SAFETY: only the copy's thread uses it, while the main thread keeps the window.
unsafe impl Send for HiddenHandle {}

impl HiddenHandle {
    pub fn make_current(&self) -> Result<(), String> {
        if unsafe { sdl2::sys::SDL_GL_MakeCurrent(self.window, self.ctx) } != 0 {
            return Err(format!("could not use its OpenGL context: {}", sdl2::get_error()));
        }
        Ok(())
    }

    /// Lets the main thread free the context.
    pub fn release(&self) {
        unsafe { sdl2::sys::SDL_GL_MakeCurrent(self.window, std::ptr::null_mut()) };
    }
}
