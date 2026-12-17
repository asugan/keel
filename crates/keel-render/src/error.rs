use std::fmt;

/// Everything that can go wrong while setting up the GPU, rendering or
/// writing images. Messages are meant to be read by people and agents alike,
/// so they say what to try next where possible.
#[derive(Debug)]
pub enum RenderError {
    /// No GPU adapter matched the request.
    NoAdapter(String),
    /// The adapter refused to create a device.
    Device(String),
    /// Creating or using a window surface failed.
    Surface(String),
    /// wgpu validation failed: the API was used incorrectly.
    Validation(String),
    /// The GPU ran out of memory.
    OutOfMemory(String),
    /// Reading pixels back from the GPU failed.
    Readback(String),
    /// A texture could not be created, e.g. it is too large.
    Texture(String),
    /// Encoding or decoding a PNG failed.
    Png(String),
    Io(std::io::Error),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(msg) if cfg!(target_arch = "wasm32") => write!(
                f,
                "no GPU adapter found: {msg}. The browser offers neither WebGPU nor \
                 WebGL2, or this build lacks the WebGL2 fallback (keel-render's \
                 `webgl` feature)"
            ),
            Self::NoAdapter(msg) => write!(
                f,
                "no GPU adapter found: {msg}. Try WGPU_BACKEND=vulkan or \
                 WGPU_ADAPTER_NAME=llvmpipe (software Vulkan, needs mesa-vulkan-drivers)"
            ),
            Self::Device(msg) => write!(f, "could not create GPU device: {msg}"),
            Self::Surface(msg) => write!(f, "window surface error: {msg}"),
            Self::Validation(msg) => write!(f, "wgpu validation error: {msg}"),
            Self::OutOfMemory(msg) => write!(f, "GPU out of memory: {msg}"),
            Self::Readback(msg) => write!(f, "GPU readback failed: {msg}"),
            Self::Texture(msg) => write!(f, "texture error: {msg}"),
            Self::Png(msg) => write!(f, "PNG error: {msg}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for RenderError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<wgpu::Error> for RenderError {
    fn from(err: wgpu::Error) -> Self {
        match err {
            wgpu::Error::OutOfMemory { .. } => Self::OutOfMemory(err.to_string()),
            other => Self::Validation(other.to_string()),
        }
    }
}
