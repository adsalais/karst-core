//! Karst8: Karst's world on rings of octree steps. For now it loads the
//! land round one place and writes a picture of it.
//!
//! `--screenshot FILE` the picture to write (needed: there is no window yet)
//! `--cam " x,y,z,yaw,pitch"` where from: x and z in metres, y metres above
//!     the ground, the angles in radians
//! `--sun " azimuth,elevation"` where the sun stands, in radians
//! `--width W --height H` the picture's size
//! `--rings " a,b"` draw only rings a to b, to look at one alone

mod gpu;
mod mesh;
mod octree;
mod rings;
mod terrain;
mod world;

use glam::{DVec3, Vec3};
use std::time::Instant;

/// The value after `name` among the arguments.
fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.trim().parse().ok())
}

/// The numbers after `name`, separated by commas.
fn numbers(args: &[String], name: &str) -> Option<Vec<f64>> {
    let text: String = arg(args, name)?;
    text.split(',').map(|v| v.trim().parse().ok()).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(file) = arg::<String>(&args, "--screenshot") else {
        eprintln!("karst8 --screenshot FILE [--cam \" x,y,z,yaw,pitch\"] [--sun \" azimuth,elevation\"] [--width W] [--height H] [--rings \" a,b\"]");
        std::process::exit(2);
    };
    let (width, height) = (arg(&args, "--width").unwrap_or(1280), arg(&args, "--height").unwrap_or(720));
    // (Karst's start: on the slope above the lake.)
    let cam = numbers(&args, "--cam").filter(|c| c.len() == 5).unwrap_or(vec![-92.0, 1.8, 461.0, -0.62, 0.03]);
    let (x, z) = (cam[0] * 100.0, cam[2] * 100.0);
    let eye = DVec3::new(x, terrain::height(x as i32, z as i32) as f64 + cam[1] * 100.0, z);
    let (yaw, pitch) = (cam[3] as f32, cam[4] as f32);
    let forward = Vec3::new(pitch.cos() * yaw.sin(), pitch.sin(), pitch.cos() * yaw.cos());
    let right = forward.cross(Vec3::Y).normalize();
    // (The sun: which way round from north it stands, and how high.)
    let sun_at = numbers(&args, "--sun").filter(|s| s.len() == 2).unwrap_or(vec![0.9, 0.64]);
    let (azimuth, elevation) = (sun_at[0] as f32, sun_at[1] as f32);
    let sun = Vec3::new(elevation.cos() * azimuth.sin(), elevation.sin(), elevation.cos() * azimuth.cos());
    let view = gpu::View { eye, forward, up: right.cross(forward), fov_y: 70f32.to_radians(), sun };

    let started = Instant::now();
    let mut world = world::World::load(eye);
    if let Some(only) = numbers(&args, "--rings").filter(|r| r.len() == 2) {
        world.meshes.retain(|m| (only[0] as usize..=only[1] as usize).contains(&m.0));
    }
    let triangles: usize = world.meshes.iter().map(|m| m.2.idx.len() / 3).sum();
    println!("loaded {} rings of {}^3 chunks in {:.1} s: {} chunks, {:.2} M triangles, {:.2} M octree nodes", rings::RINGS, rings::WIDTH, started.elapsed().as_secs_f64(), world.meshes.len(), triangles as f64 / 1e6, world.nodes.len() as f64 / 1e6);
    let per_ring: Vec<usize> = (0..rings::RINGS).map(|l| world.meshes.iter().filter(|m| m.0 == l).map(|m| m.2.idx.len() / 3).sum()).collect();
    println!("triangles per ring (fine to coarse): {per_ring:?}");

    let (renderer, draws) = gpu::Renderer::new(width, height, &world);
    let seen = renderer.render(&view, &draws);
    println!("drew {seen} chunks");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(&file).expect("create the picture's file")), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&renderer.read_image()).unwrap();
    println!("wrote {file}");
}
