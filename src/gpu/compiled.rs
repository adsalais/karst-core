//! The shaders as the graphics card's driver has compiled them, kept from
//! one start to the next: compiling them takes 13 s. Drivers keep them too,
//! but only as long as they have room for it: once Nvidia's gigabyte
//! is full of other programs' shaders, each start compiled all of ours again.

use std::path::{Path, PathBuf};

/// The most that is gone on with (bytes): each change of our shaders adds to it. They take under 2 MB.
const MOST: usize = 32 << 20;

pub struct Compiled {
    pub cache: Option<wgpu::PipelineCache>,
    file: PathBuf,
    /// What the file held.
    had: Vec<u8>,
}

/// Where what the game can always make again is kept.
pub fn folder() -> Option<PathBuf> {
    let folder = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))?;
    Some(folder.join("karst-core"))
}

/// Where those of a graphics card are kept, if its driver gives them away.
pub fn file(adapter: &wgpu::Adapter) -> Option<PathBuf> {
    let folder = folder()?;
    Some(folder.join(wgpu::util::pipeline_cache_key(&adapter.get_info())?))
}

impl Compiled {
    pub fn open(device: &wgpu::Device, file: Option<&Path>) -> Compiled {
        let file = file.filter(|_| device.features().contains(wgpu::Features::PIPELINE_CACHE)).map(Path::to_path_buf);
        let had = file.as_ref().and_then(|file| std::fs::read(file).ok()).filter(|had| had.len() <= MOST).unwrap_or_default();
        // SAFETY: only `keep` writes that file, whole, with what a cache gave. wgpu checks that it is of this driver, and does without it otherwise.
        let cache = file.is_some().then(|| unsafe { device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor { label: Some("compiled shaders"), data: Some(&had).filter(|had| !had.is_empty()).map(|had| &had[..]), fallback: true }) });
        Compiled { cache, file: file.unwrap_or_default(), had }
    }

    /// Keeps them for the next start, if there are new ones. (Where that cannot be written the next start is as slow, no more.)
    pub fn keep(self) {
        let Some(data) = self.cache.and_then(|cache| cache.get_data()).filter(|data| *data != self.had) else { return };
        let part = self.file.with_extension(format!("{}.part", std::process::id()));
        let _ = std::fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")));
        if std::fs::write(&part, data).and_then(|_| std::fs::rename(&part, &self.file)).is_err() {
            let _ = std::fs::remove_file(&part);
        }
    }
}
