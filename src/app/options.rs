//! The command line: the options there are, and their values. (What each
//! does is at the top of lib.rs.)

use crate::gpu;

/// The options there are: those that are followed by a value, and those that are not.
const VALUED: [&str; 49] = [
    "--cam", "--sun", "--hour", "--month", "--weather", "--temp", "--mist", "--fog", "--rays", "--scene", "--rings", "--change-rings", "--forest", "--spacing", "--cache", "--parked",
    "--screenshot", "--width", "--height", "--frames", "--kept", "--every", "--then", "--clicks", "--loading", "--page", "--run", "--metres", "--brush", "--save", "--world", "--arch", "--plant",
    "--texture", "--tree", "--orbit", "--look", "--moved", "--age", "--seed", "--snow", "--scroll", "--creep", "--shadows", "--without", "--wonder",
    "--worlds", "--new-world", "--menu",
];
const PLAIN: [&str; 14] = ["--dry", "--flat", "--voxels", "--steps", "--no-taa", "--fixed-exposure", "--no-occlusion", "--overlay", "--ui", "--back", "--fly", "--dig", "--build", "--edit-world"];

/// Says what is wrong with the command line and leaves.
pub fn refuse(what: String) -> ! {
    eprintln!("{what}");
    std::process::exit(2)
}

/// An option that is not one is said, not passed over: `--pixel 4`, for what was then `--pixels 4`, did nothing, and nothing said so.
pub fn known(args: &[String]) {
    let mut k = 1;
    while k < args.len() {
        let a = &args[k];
        if VALUED.contains(&a.as_str()) {
            k += 1;
        } else if !PLAIN.contains(&a.as_str()) {
            let near: Vec<&str> = VALUED.iter().chain(&PLAIN).copied().filter(|o| o.starts_with(a.as_str()) || a.starts_with(o)).collect();
            refuse(format!("{a}: no such option{}", if near.is_empty() { String::new() } else { format!(" (there is {})", near.join(", ")) }));
        }
        k += 1;
    }
}

/// Whether the option is there.
pub fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// The value given for an option, if the option is there.
pub fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    let value = args.get(args.iter().position(|a| a == name)? + 1).unwrap_or_else(|| refuse(format!("{name}: its value is missing")));
    Some(value.trim().parse().unwrap_or_else(|_| refuse(format!("{name} {value}: not a value it can have"))))
}

/// The `count` numbers after `name`, separated by commas.
pub fn numbers(args: &[String], name: &str, count: usize) -> Option<Vec<f64>> {
    let text: String = arg(args, name)?;
    let values = text.split(',').map(|v| v.trim().parse().ok()).collect::<Option<Vec<f64>>>().filter(|v| v.len() == count);
    Some(values.unwrap_or_else(|| refuse(format!("{name} {text}: it takes {count} numbers with commas between"))))
}

/// What `--without` names of the graphics card's draw features.
pub fn without(args: &[String]) -> wgpu::Features {
    let Some(names) = arg::<String>(args, "--without") else { return wgpu::Features::empty() };
    let named = |name: &str| gpu::DRAW_FEATURE_NAMES.iter().find(|(known, _)| *known == name.trim()).map(|(_, feature)| *feature);
    names.split(',').map(|name| named(name).unwrap_or_else(|| refuse(format!("--without {name}: it is first-instance or draw-count")))).fold(wgpu::Features::empty(), |all, one| all | one)
}
