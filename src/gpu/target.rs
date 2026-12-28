//! Where the frames go: a window, or a picture of any size where there is none.

use super::*;

pub(super) enum Target {
    Window { surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration },
    Picture(wgpu::Texture),
}

/// The fastest graphics card there is, and the surface of `window` if there is one.
fn graphics_card(instance: &wgpu::Instance, window: Option<Arc<Window>>) -> (wgpu::Adapter, Option<wgpu::Surface<'static>>) {
    let surface = window.map(|w| instance.create_surface(w).expect("create surface"));
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface.as_ref(),
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }));
    (adapter.expect("no suitable graphics card"), surface)
}

/// A graphics card, open: the menu of worlds draws with it, and the game's renderer is made on it meanwhile (`Renderer::on`).
#[derive(Clone)]
pub struct Card {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    /// Of what is drawn to be shown.
    pub(super) format: wgpu::TextureFormat,
    /// Where the compiled shaders are kept (compiled.rs).
    pub(super) compiled: Option<std::path::PathBuf>,
}

impl Card {
    /// Have our shaders been compiled for it before?
    pub fn has_shaders(&self) -> bool {
        self.compiled.as_ref().is_some_and(|file| file.exists())
    }
}

/// Opens the graphics card, and what it draws in. `without`: what of `DRAW_FEATURES` not to use, as on a card that lacks it.
pub(super) fn open(instance: &wgpu::Instance, window: Option<Arc<Window>>, (width, height): (u32, u32), without: wgpu::Features) -> (Card, Target) {
    let (adapter, surface) = graphics_card(instance, window);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("device"), required_limits: adapter.limits(), required_features: adapter.features() & ((wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::PIPELINE_CACHE | DRAW_FEATURES) - without), ..Default::default() })).expect("request device");
    let target = Target::new(&adapter, &device, surface, width, height);
    (Card { device, queue, format: target.format(), compiled: compiled::file(&adapter) }, target)
}

impl Target {
    /// `surface`, or without one a picture.
    pub(super) fn new(adapter: &wgpu::Adapter, device: &wgpu::Device, surface: Option<wgpu::Surface<'static>>, width: u32, height: u32) -> Target {
        let Some(surface) = surface else {
            return Target::Picture(texture(device, "picture", wgpu::TextureFormat::Rgba8UnormSrgb, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, width, height));
        };
        let caps = surface.get_capabilities(adapter);
        // (One that takes colours as the shader works them out, and stores them as the screen wants them.)
        let format = caps.formats.iter().copied().find(|f| f.remove_srgb_suffix() != *f).unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(device, &config);
        Target::Window { surface, config }
    }

    pub(super) fn format(&self) -> wgpu::TextureFormat {
        match self {
            Target::Window { config, .. } => config.format,
            Target::Picture(picture) => picture.format(),
        }
    }

    /// Whether colours are to be made ready for the screen before they are put there (`Hud`).
    pub(super) fn takes_encoded(&self) -> bool {
        self.format().remove_srgb_suffix() == self.format()
    }

    /// The window has another size: whether anything is to be drawn anew for it.
    pub(super) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) -> bool {
        let Target::Window { surface, config } = self else { return false };
        if width == 0 || height == 0 {
            return false;
        }
        (config.width, config.height) = (width, height);
        surface.configure(device, config);
        true
    }

    /// The window's next picture to draw in, or none where it draws in one of its own. An error: the window has none to give.
    pub(super) fn next(&self, device: &wgpu::Device) -> Result<Option<wgpu::SurfaceTexture>, ()> {
        match self {
            Target::Picture(_) => Ok(None),
            Target::Window { surface, config } => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Ok(Some(frame)),
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(device, config);
                    Err(())
                }
                _ => Err(()),
            },
        }
    }

    /// What to draw in: `frame`, as `next` gave it.
    pub(super) fn shown(&self, frame: &Option<wgpu::SurfaceTexture>) -> wgpu::TextureView {
        match (self, frame) {
            (Target::Picture(picture), _) => picture.create_view(&Default::default()),
            (_, Some(frame)) => frame.texture.create_view(&Default::default()),
            _ => unreachable!("a window gives a frame or none is drawn"),
        }
    }

    /// The picture, as rows of red, green and blue bytes.
    pub(super) fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        let Target::Picture(picture) = self else { panic!("only a picture can be read back") };
        let (w, h) = (picture.width(), picture.height());
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = buffer(device, "readback", row as u64 * h as u64, wgpu::BufferUsages::MAP_READ);
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: picture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &staging, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let data = staging.slice(..).get_mapped_range().expect("mapped range");
        let mut out = Vec::with_capacity((w * h * 3) as usize);
        for line in data.chunks_exact(row as usize) {
            for px in line[..w as usize * 4].chunks_exact(4) {
                out.extend_from_slice(&px[..3]);
            }
        }
        out
    }
}
