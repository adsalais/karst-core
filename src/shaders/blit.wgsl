// Shows the finished picture, and what is written over it: the loading
// screen, the readout, the crosshair. (The texts and their measures are
// put before this file by hud.rs.)

struct Hud {
    size: vec2<u32>,
    // 1: the readout, 2: the loading screen, 4: it is ready, 8: the
    // crosshair, 16: the colours are to be made ready for the screen here.
    flags: u32,
    frame: u32,
    done: f32,   // how much is loaded, 0 to 1
    veil: f32,   // how much of the loading screen is left, 1 to 0
    pad: vec2<f32>,
    readout: array<vec4<u32>, READOUT_COLS * READOUT_ROWS / 4u>,
};
@group(0) @binding(0) var<uniform> hud: Hud;
@group(0) @binding(1) var scene: texture_2d<f32>;

// 3x5 pixel font: digits, A-Z, ". : space / -". 15 bits per glyph, top row first.
const FONT: array<u32, 41> = array<u32, 41>(31599u, 11415u, 29671u, 29647u, 23497u, 31183u, 31215u, 29257u, 31727u, 31695u, 11245u, 27566u, 14627u, 27502u, 31143u, 31140u, 14699u, 23533u, 29847u, 4714u, 23469u, 18727u, 24557u, 27501u, 11114u, 27556u, 11123u, 27565u, 14478u, 29842u, 23407u, 23402u, 23549u, 23213u, 23186u, 29351u, 2u, 1040u, 0u, 4772u, 448u);
// A K that cannot be read as an H, for the name.
const BIG_K: u32 = 23861u;
const LETTERS: vec3<f32> = vec3<f32>(1.0, 0.95, 0.8);

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

fn px(p: vec2<i32>) -> vec3<f32> {
    return textureLoad(scene, clamp(p, vec2<i32>(0), vec2<i32>(hud.size) - 1), 0).rgb;
}

// Is (x, y), counted from the top left corner of a glyph drawn `sc` pixels
// to the dot, on that glyph? (A glyph takes a place 4 dots wide; its last
// column is the gap to the next.)
fn glyph(shape: u32, x: i32, y: i32, sc: i32) -> bool {
    if (x < 0 || y < 0 || x >= 3 * sc || y >= 5 * sc) {
        return false;
    }
    return ((shape >> u32(14 - ((y / sc) * 3 + x / sc))) & 1u) == 1u;
}

// The readout in the top left corner. 1 on a glyph, 0 on the panel behind
// it, -1 outside.
fn readout(x: i32, y: i32) -> f32 {
    let sc = max(i32(hud.size.y) / 360, 1);
    let gx = x - 6 * sc;
    let gy = y - 6 * sc;
    if ((hud.flags & 1u) == 0u || gx < 0 || gy < 0 || gx >= i32(READOUT_COLS) * 4 * sc || gy >= i32(READOUT_ROWS) * 7 * sc) {
        return -1.0;
    }
    let k = u32(gy / (7 * sc)) * READOUT_COLS + u32(gx / (4 * sc));
    return f32(glyph(FONT[hud.readout[k / 4u][k % 4u]], gx % (4 * sc), gy % (7 * sc), sc));
}

// The loading screen's lettering: 1 on the project's name and on the
// progress bar, less on the bar's empty part and on the keys, 0 elsewhere.
fn title(x: i32, y: i32) -> f32 {
    let w = i32(hud.size.x);
    let h = i32(hud.size.y);
    let sc = max(h / 60, 2);
    let top = (h * 2) / 5;
    let gx = x - (w / 2 - ((NAME_LEN * 4 - 1) * sc) / 2);
    let gy = y - top;
    if (gx >= 0 && gx < NAME_LEN * 4 * sc && gy >= 0 && gy < 5 * sc) {
        let k = gx / (4 * sc);
        return f32(glyph(select(FONT[NAME[k]], BIG_K, NAME[k] == 20u), gx - k * 4 * sc, gy, sc));
    }
    // Under the name, the bar; or, once ready, the invitation to come in, pulsing slowly.
    let half = (h * 3) / 10;
    let by = top + 8 * sc;
    let thick = max(sc / 3, 2);
    if ((hud.flags & 4u) != 0u) {
        let ex = x - (w / 2 - (ENTER_LEN * 4 * thick) / 2);
        let ey = y - (by - 2 * thick);
        if (ex >= 0 && ex < ENTER_LEN * 4 * thick && glyph(FONT[ENTER[ex / (4 * thick)]], ex % (4 * thick), ey, thick)) {
            return 0.75 + 0.25 * sin(f32(hud.frame) * 0.07);
        }
    } else if (y >= by && y < by + thick && abs(x - w / 2) <= half) {
        return select(0.22, 1.0, f32(x - (w / 2 - half)) <= hud.done * f32(2 * half));
    }
    // And the keys, under the bar.
    let ks = max(h / 300, 2);
    let kx = x - (w / 2 - (KEYS_COLS * 4 * ks) / 2);
    let ky = y - (by + 4 * sc);
    if (kx < 0 || ky < 0 || kx >= KEYS_COLS * 4 * ks || ky >= KEYS_LINES * 8 * ks) {
        return 0.0;
    }
    return 0.8 * f32(glyph(FONT[KEYS[(ky / (8 * ks)) * KEYS_COLS + kx / (4 * ks)]], kx % (4 * ks), ky % (8 * ks), ks));
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    let x = i32(fc.x);
    let y = i32(fc.y);
    var c = px(vec2<i32>(x, y));
    // While the world loads: the picture so far, blurred and dimmed.
    let loading = (hud.flags & 2u) != 0u;
    if (loading) {
        var sum = vec3<f32>(0.0);
        let reach = 0.045 * f32(hud.size.y) * hud.veil;
        for (var k = 0; k < 32; k++) {
            let a = f32(k) * 2.399963;
            let r = sqrt((f32(k) + 0.5) / 32.0) * reach;
            sum += px(vec2<i32>(fc.xy + vec2<f32>(cos(a), sin(a)) * r));
        }
        c = mix(c, sum / 32.0 * 0.62 + vec3<f32>(0.015, 0.03, 0.045), hud.veil);
    }
    let dx = abs(x - i32(hud.size.x) / 2);
    let dy = abs(y - i32(hud.size.y) / 2);
    if ((hud.flags & 8u) != 0u && ((dx < 1 && dy > 2 && dy < 9) || (dy < 1 && dx > 2 && dx < 9))) {
        c = vec3<f32>(1.0) - c;
    }
    let text = readout(x, y);
    if (text >= 0.0) {
        c = mix(c * 0.3, LETTERS, text);
    }
    if (loading) {
        c = mix(c, vec3<f32>(1.0, 0.97, 0.88), title(x, y) * hud.veil);
    }
    if ((hud.flags & 16u) != 0u) {
        c = pow(c, vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(c, 1.0);
}
