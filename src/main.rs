//! Karst8: Karst's world on rings of octree steps. For now it loads the
//! land round one place and writes a picture of it.
//!
//! `--screenshot FILE` the picture to write (needed: there is no window yet)
//! `--cam " x,y,z,yaw,pitch"` where from: x and z in metres, y metres above
//!     the ground, the angles in radians
//! `--width W --height H` the picture's size
//! `--rings " a,b"` draw only rings a to b, to look at one alone

mod gpu;
mod mesh;
mod rings;
mod terrain;

use glam::{DVec3, IVec3, Vec3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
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

/// The meshes of every ring's chunks round `eye`, each with its ring and its
/// corner in the world. Made on all the processor's threads, a column of
/// chunks at a time.
fn load(eye: DVec3) -> Vec<(usize, DVec3, mesh::Mesh)> {
    let mut columns = Vec::new();
    for l in 0..rings::RINGS {
        let first = rings::window(l, eye);
        for z in 0..rings::WIDTH {
            for x in 0..rings::WIDTH {
                columns.push((l, first.x + x, first.z + z, first.y));
            }
        }
    }
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            scope.spawn(|| {
                while let Some(&(l, cx, cz, first_y)) = columns.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let column = mesh::Column::new(l, cx, cz);
                    let size = rings::chunk_size(l) as f64;
                    for cy in column.chunks().filter(|cy| (first_y..first_y + rings::WIDTH).contains(cy)) {
                        let corner = IVec3::new(cx, cy, cz).as_dvec3() * size;
                        let from_eye = (corner - eye).as_vec3();
                        if rings::covered_by_finer(l, from_eye, from_eye + size as f32) {
                            continue;
                        }
                        let made = column.mesh(cy);
                        if !made.idx.is_empty() {
                            out.lock().unwrap().push((l, corner, made));
                        }
                    }
                }
            });
        }
    });
    out.into_inner().unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(file) = arg::<String>(&args, "--screenshot") else {
        eprintln!("karst8 --screenshot FILE [--cam \" x,y,z,yaw,pitch\"] [--width W] [--height H] [--rings \" a,b\"]");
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
    let view = gpu::View { eye, forward, up: right.cross(forward), fov_y: 70f32.to_radians(), sun: Vec3::new(0.45, 0.6, 0.35).normalize() };

    let started = Instant::now();
    let mut meshes = load(eye);
    if let Some(only) = numbers(&args, "--rings").filter(|r| r.len() == 2) {
        meshes.retain(|m| (only[0] as usize..=only[1] as usize).contains(&m.0));
    }
    let triangles: usize = meshes.iter().map(|m| m.2.idx.len() / 3).sum();
    println!("loaded {} rings of {}^3 chunks in {:.1} s: {} chunks, {:.2} M triangles", rings::RINGS, rings::WIDTH, started.elapsed().as_secs_f64(), meshes.len(), triangles as f64 / 1e6);
    let per_ring: Vec<usize> = (0..rings::RINGS).map(|l| meshes.iter().filter(|m| m.0 == l).map(|m| m.2.idx.len() / 3).sum()).collect();
    println!("triangles per ring (fine to coarse): {per_ring:?}");

    let (renderer, draws) = gpu::Renderer::new(width, height, &meshes);
    let seen = renderer.render(&view, &draws);
    println!("drew {seen} chunks");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(&file).expect("create the picture's file")), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&renderer.read_image()).unwrap();
    println!("wrote {file}");
}
