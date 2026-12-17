use crate::{RenderError, SurfaceOptions, WindowSurface};

/// A GPU device and its command queue. Create one per process and share it.
pub struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

/// What the chosen adapter is, for logs and test reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterSummary {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
}

impl Gpu {
    /// Picks an adapter and creates a device without a window.
    ///
    /// Honours `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` and `WGPU_POWER_PREF`.
    pub async fn new() -> Result<Self, RenderError> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        Self::from_instance(instance, None).await
    }

    /// Blocking version of [`Gpu::new`] for native tools and tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_blocking() -> Result<Self, RenderError> {
        pollster::block_on(Self::new())
    }

    /// Creates a GPU and a surface for `window` together, so the adapter is
    /// guaranteed to be able to present to it.
    ///
    /// `display` is the platform display connection (winit's
    /// `OwnedDisplayHandle`); the OpenGL backend needs it on Linux.
    /// `width`/`height` are the window's size in physical pixels.
    pub async fn with_window(
        window: impl Into<wgpu::SurfaceTarget<'static>>,
        display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
        width: u32,
        height: u32,
        options: SurfaceOptions,
    ) -> Result<(Self, WindowSurface), RenderError> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        if let Some(display) = display {
            desc = desc.with_display_handle(display);
        }
        if let Some(backends) = options.backends {
            desc.backends = backends;
        }
        // Browsers can expose `navigator.gpu` without a usable adapter (e.g.
        // Chrome on Linux), so WebGPU support has to be probed first to fall
        // back to WebGL2. Natively this is the same as `Instance::new`.
        let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;
        let surface = instance
            .create_surface(window)
            .map_err(|err| RenderError::Surface(err.to_string()))?;
        let gpu = Self::from_instance(instance, Some(&surface)).await?;
        let surface = WindowSurface::new(&gpu, surface, width, height, options)?;
        Ok((gpu, surface))
    }

    async fn from_instance(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        let adapter = wgpu::util::initialize_adapter_from_env_or_default(&instance, surface)
            .await
            .map_err(|err| RenderError::NoAdapter(err.to_string()))?;

        // Downlevel WebGL2 limits keep the same code valid on every target,
        // capped by what this adapter really supports.
        let required_limits =
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("keel"),
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|err| RenderError::Device(err.to_string()))?;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }

    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn adapter_summary(&self) -> AdapterSummary {
        let info = self.adapter.get_info();
        AdapterSummary {
            name: info.name,
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            driver: [info.driver, info.driver_info]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
}

/// Validation and out-of-memory error scopes around a block of GPU work, so
/// mistakes come back as [`RenderError`] instead of a panic.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct ErrorScopes {
    oom: wgpu::ErrorScopeGuard,
    validation: wgpu::ErrorScopeGuard,
}

#[cfg(not(target_arch = "wasm32"))]
impl ErrorScopes {
    pub(crate) fn push(device: &wgpu::Device) -> Self {
        let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        Self { oom, validation }
    }

    /// Pops both scopes (innermost first) and returns the first error.
    pub(crate) fn pop(self) -> Result<(), RenderError> {
        let validation = pollster::block_on(self.validation.pop());
        let oom = pollster::block_on(self.oom.pop());
        match validation.or(oom) {
            Some(err) => Err(err.into()),
            None => Ok(()),
        }
    }
}
