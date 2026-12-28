//! A window with a flat picture in it and lettering over that: the menu of
//! worlds (menu.rs), which comes before there is a world to draw.

use super::*;
use crate::ui::hud::Screen;

pub struct Canvas {
    device: wgpu::Device,
    queue: wgpu::Queue,
    card: Card,
    target: Target,
    blit: wgpu::RenderPipeline,
    hud: wgpu::Buffer,
    given: wgpu::BindGroup,
    pub size: (u32, u32),
}

impl Canvas {
    pub fn new(instance: wgpu::Instance, window: Option<Arc<Window>>, size: (u32, u32), without: wgpu::Features) -> Canvas {
        let size = (size.0.max(1), size.1.max(1));
        let (card, target) = target::open(&instance, window, size, without);
        let (device, queue) = (card.device.clone(), card.queue.clone());
        let blit = pipelines::blit(&device, target.format());
        let hud = buffer(&device, "hud", size_of::<Hud>() as u64, wgpu::BufferUsages::UNIFORM);
        let given = pipelines::blit_given(&device, &blit, &hud, &flat(&device, (1, 1)).create_view(&Default::default()));
        Canvas { device, queue, card, target, blit, hud, given, size }
    }

    /// The graphics card it draws with, for the game's renderer.
    pub fn card(&self) -> Card {
        self.card.clone()
    }

    /// What it drew in, and its size: the game draws there now.
    pub(super) fn leave(self) -> (Target, (u32, u32)) {
        (self.target, self.size)
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if self.target.resize(&self.device, size.0, size.1) {
            self.size = size;
        }
    }

    /// The picture from now on: a pixel of it (four bytes) to each of the window's.
    pub fn picture(&mut self, pixels: &[u8]) {
        let picture = flat(&self.device, self.size);
        self.queue.write_texture(picture.as_image_copy(), pixels, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.size.0 * 4), rows_per_image: None }, picture.size());
        self.given = pipelines::blit_given(&self.device, &self.blit, &self.hud, &picture.create_view(&Default::default()));
    }

    pub fn draw(&mut self, screen: &Screen) {
        let Ok(frame) = self.target.next(&self.device) else { return };
        self.queue.write_buffer(&self.hud, 0, bytemuck::bytes_of(&Hud::new([self.size.0, self.size.1], self.target.takes_encoded(), screen)));
        let shown = self.target.shown(&frame);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = over(&mut encoder, "the menu", &[&shown], &None, None, None);
            pass.set_pipeline(&self.blit);
            pass.set_bind_group(0, &self.given, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        if let Some(frame) = frame {
            self.queue.present(frame);
        }
    }

    /// What was drawn, where there is no window.
    pub fn read_image(&self) -> Vec<u8> {
        self.target.read(&self.device, &self.queue)
    }
}

pub(super) fn flat(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::Texture {
    texture(device, "the menu's picture", SCENE, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, width, height)
}
