// Shows the finished picture, and what is written over it: the loading
// screen, the readout, the crosshair, the clock and the sliders. (The texts and their measures are
// put before this file by hud.rs.)

struct Hud {
    size: vec2<u32>,
    // 1: the readout, 2: the loading screen, 4: it is ready, 8: the
    // crosshair, 16: the colours are to be made ready for the screen here,
    // 32: the clock, 64: the loading screen says `ONCE`, 128: the
    // viewer's menu; and from 256, which line invites in from the loading
    // screen (0 to 2).
    flags: u32,
    frame: u32,
    done: f32,   // how much is loaded, 0 to 1
    veil: f32,   // how much of the loading screen is left, 1 to 0
    hour: f32,   // negative: the sun is placed by hand
    month: f32,  // 0 to 12
    temp_here: f32,   // degrees where the camera stands
    word: u32,        // which of WEATHER_WORDS says it
    picked: u32,      // which line of the viewer's menu is chosen
    scroll: u32,      // and how many lines it is turned down
    sliders: vec4<u32>,   // x: how many sliders there are, y: how many characters `says` has
    kinds: array<vec4<u32>, 2>,   // which each is: its name in SLIDER_NAMES, its ticks in SLIDER_PARTS
    along: array<vec4<f32>, 2>,   // how far along its knob is, 0 to 1
    readout: array<vec4<u32>, READOUT_COLS * READOUT_ROWS / 4u>,
    says: array<vec4<u32>, SAYS_MOST / 4u>,   // what the loading screen's bar is of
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
    // (A character's place is 4 by 7 and the character 3 by 5: the panel
    // goes 2 past the lettering on every side.)
    if ((hud.flags & 1u) == 0u || gx < -2 * sc || gy < -2 * sc || gx >= (i32(READOUT_COLS) * 4 + 1) * sc || gy >= i32(READOUT_ROWS) * 7 * sc) {
        return -1.0;
    }
    if (gx < 0 || gy < 0 || gx >= i32(READOUT_COLS) * 4 * sc) {
        return 0.0;
    }
    let k = u32(gy / (7 * sc)) * READOUT_COLS + u32(gx / (4 * sc));
    return f32(glyph(FONT[hud.readout[k / 4u][k % 4u]], gx % (4 * sc), gy % (7 * sc), sc));
}

// The viewer's menu, down the left: 1 on the chosen line's lettering,
// less on the others' and on the bar that says which part of it shows,
// 0 on the panel behind them, -1 outside. (Which line the mouse is on is
// hud.rs's: `menu_at`.)
fn menu(x: i32, y: i32) -> f32 {
    let sc = max(i32(hud.size.y) / 360, 1);
    let s2 = 2 * sc;
    let gx = x - 8 * sc;
    let gy = y - MENU_TOP * sc;
    let shown = min(MENU_LINES, MENU_SHOWN);
    let wide = MENU_COLS * 4 * s2;
    if ((hud.flags & 128u) == 0u || gx < -2 * sc || gy < -2 * sc || gx >= wide + s2 || gy >= (shown * 7 - 1) * s2) {
        return -1.0;
    }
    if (gx < 0 || gy < 0) {
        return 0.0;
    }
    if (gx >= wide) {
        // The bar, when there are more lines than show.
        let high = (shown * 7 - 2) * s2;
        let first = high * i32(hud.scroll) / MENU_LINES;
        let last = high * (i32(hud.scroll) + shown) / MENU_LINES;
        return select(0.0, 0.5, MENU_LINES > MENU_SHOWN && gy >= first && gy < last && gx < wide + sc);
    }
    let line = gy / (7 * s2) + i32(hud.scroll);
    let on = glyph(FONT[MENU_NAMES[line * MENU_COLS + gx / (4 * s2)]], gx % (4 * s2), gy % (7 * s2), s2);
    var bright = select(0.4, 1.0, u32(line) == hud.picked);
    if (MENU_HEADINGS[line] == 1u) {
        bright = 0.7;
    }
    return f32(on) * bright;
}

// The clock and the calendar in the top right corner, with the
// temperature where the camera stands and the weather in a word under
// them, and, while the mouse is free, the sliders at the bottom (which,
// and where their knobs are, is the program's: hud.rs). 1 on
// lettering and knobs, 0.5 on a slider's track, 0 on the panel behind
// them, -1 outside. (Where the sliders are is hud.rs's, which reads the
// mouse: `slider_at`.)
fn clock(x: i32, y: i32) -> f32 {
    if ((hud.flags & 32u) == 0u) {
        return -1.0;
    }
    let w = i32(hud.size.x);
    let h = i32(hud.size.y);
    let sc = max(h / 360, 1);
    let minutes = u32(max(hud.hour, 0.0) * 60.0 + 0.5) % 1440u;
    let s2 = 2 * sc;
    // (The panel goes 2 past the lettering on every side, as the
    // readout's does. Without the hour, while the sun is placed by hand,
    // it is a line shorter: the empty line pushed the rest to the bottom.)
    let first = select(0, 1, hud.hour < 0.0);
    let left = w - 8 * sc - 31 * s2;
    let top = 8 * sc;
    if (x >= left - 2 * sc && x < w - 6 * sc && y >= top - 2 * sc && y < top + ((4 - first) * 7 - 2) * s2 + 2 * sc) {
        let k = (x - left) / (4 * s2);
        let line = (y - top) / (7 * s2) + first;
        if (x < left || k > 7 || y < top || line > 3) {
            return 0.0;
        }
        // Four lines of eight characters, set to the right: "HH:MM"
        // (nothing while the sun is placed by hand), "DD MON", the
        // degrees, and the weather's word.
        var text = array<u32, 8>(38u, 38u, 38u, minutes / 600u, (minutes / 60u) % 10u, 37u, (minutes % 60u) / 10u, minutes % 10u);
        if (hud.hour < 0.0) {
            text = array<u32, 8>(38u, 38u, 38u, 38u, 38u, 38u, 38u, 38u);
        }
        if (line == 1) {
            let mi = u32(hud.month) % 12u;
            let day = u32(fract(hud.month) * 30.0 + 0.01) + 1u;
            text = array<u32, 8>(38u, 38u, day / 10u, day % 10u, 38u, MONTHS[mi * 3u], MONTHS[mi * 3u + 1u], MONTHS[mi * 3u + 2u]);
        } else if (line == 2) {
            let deg = i32(round(hud.temp_here));
            let mag = u32(abs(deg));
            let sign = select(38u, 40u, deg < 0);
            text = array<u32, 8>(38u, 38u, 38u, 38u, select(sign, 38u, mag < 10u), select(mag / 10u, sign, mag < 10u), mag % 10u, 12u);
        } else if (line == 3) {
            let at = min(hud.word, 10u) * 8u;
            text = array<u32, 8>(WEATHER_WORDS[at], WEATHER_WORDS[at + 1u], WEATHER_WORDS[at + 2u], WEATHER_WORDS[at + 3u], WEATHER_WORDS[at + 4u], WEATHER_WORDS[at + 5u], WEATHER_WORDS[at + 6u], WEATHER_WORDS[at + 7u]);
        }
        return f32(glyph(FONT[text[k]], x - left - k * 4 * s2, y - top - (line - first) * 7 * s2, s2));
    }
    let count = i32(hud.sliders.x);
    let x0 = (w * SLIDER_SPAN.x) / SLIDER_SPAN.z;
    let x1 = (w * SLIDER_SPAN.y) / SLIDER_SPAN.z;
    if (count == 0 || x < x0 - 38 * sc || x >= x1 + 8 * sc || y < h - (SLIDER_ROW * count + 8) * sc || y >= h - 6 * sc) {
        return -1.0;
    }
    for (var k = 0; k < count; k++) {
        let kind = i32(hud.kinds[k / 4][k % 4]);
        let ty = h - SLIDER_ROW * (k + 1) * sc;
        let nx = x - (x0 - 34 * sc);
        let ny = y - (ty - 2 * sc);
        if (nx >= 0 && nx < 28 * sc && glyph(FONT[SLIDER_NAMES[kind * 7 + nx / (4 * sc)]], nx % (4 * sc), ny, sc)) {
            return 1.0;
        }
        let knob = x0 + i32(hud.along[k / 4][k % 4] * f32(x1 - x0));
        if (abs(x - knob) <= sc && abs(y - ty) <= 4 * sc) {
            return 1.0;
        }
        if (x >= x0 && x <= x1) {
            // The track, with its ticks: every three hours, every month, every tenth, every five degrees.
            let parts = SLIDER_PARTS[kind];
            let tick = (x - x0) * parts % (x1 - x0) < parts;
            if (abs(y - ty) < max(sc / 2, 1) || (tick && abs(y - ty) <= 2 * sc)) {
                return 0.5;
            }
        }
    }
    return 0.0;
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
    // Under the name, the bar, with room for two lines of lettering over it; or, once ready, the invitation to come in, pulsing slowly.
    let ks = max(h / 300, 2);
    let half = (h * 3) / 10;
    let by = top + 5 * sc + 22 * ks;
    let thick = max(sc / 3, 2);
    if ((hud.flags & 4u) != 0u) {
        let ex = x - (w / 2 - (ENTER_LEN * 4 * thick) / 2);
        let ey = y - (by - 2 * thick);
        if (ex >= 0 && ex < ENTER_LEN * 4 * thick && glyph(FONT[ENTER[i32((hud.flags >> 8u) & 3u) * ENTER_LEN + ex / (4 * thick)]], ex % (4 * thick), ey, thick)) {
            return 0.75 + 0.25 * sin(f32(hud.frame) * 0.07);
        }
    } else if (y >= by && y < by + thick && abs(x - w / 2) <= half) {
        return select(0.22, 1.0, f32(x - (w / 2 - half)) <= hud.done * f32(2 * half));
    }
    // Over the bar, what it is of.
    let said = i32(hud.sliders.y);
    let sx = x - (w / 2 - said * 2 * ks);
    if (sx >= 0 && sx < said * 4 * ks) {
        let k = sx / (4 * ks);
        if (glyph(FONT[hud.says[k / 4][k % 4]], sx % (4 * ks), y - (by - 8 * ks), ks)) {
            return 0.9;
        }
    }
    // And over that, while the world is built, that it is built once.
    let ox = x - (w / 2 - ONCE_LEN * 2 * ks);
    if ((hud.flags & 64u) != 0u && ox >= 0 && ox < ONCE_LEN * 4 * ks && glyph(FONT[ONCE[ox / (4 * ks)]], ox % (4 * ks), y - (by - 16 * ks), ks)) {
        return 0.6;
    }
    // And the keys, under the bar.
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
    let ck = clock(x, y);
    if (ck >= 0.0) {
        c = mix(c * 0.3, LETTERS, ck);
    }
    let list = menu(x, y);
    if (list >= 0.0) {
        c = mix(c * 0.3, LETTERS, list);
    }
    if (loading) {
        c = mix(c, vec3<f32>(1.0, 0.97, 0.88), title(x, y) * hud.veil);
    }
    if ((hud.flags & 16u) != 0u) {
        c = pow(c, vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(c, 1.0);
}
