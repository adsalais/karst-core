// The exposure, as an eye or a camera has it: it follows how bright the
// picture is, so that a wood under cloud is not just dark, and it goes
// only part of the way, so that the wood stays darker than the meadow.
// It is one number, kept in a picture of one pixel from frame to frame;
// light.wgsl multiplies the light by it before it is shown. From Karst.
//
// Views with it (the picture's mean, of 255), in July: a meadow under
// the sun 86, a wood under the sun 35, the meadow under rain cloud 59,
// the wood under rain cloud 24; at 1 h with no moon, the meadow 10 and
// the wood 8 (2 at an exposure of 1: black). Through dusk the wood
// darkens at every step (ten pictures from 16 h to 20 h).
// (These with a strength of 0.4 by day, since made 0.25: the wood under
// the sun was 47, hardly darker than before the sky was shaded there.)
// Standing, the picture's mean moves by 0.02 to 0.06 of a level over 25
// frames of one run: it does not pump. A brighter picture shows more of
// the flicker there is: pixels changing by more than 4 levels from a
// frame to the next (the middle of 24 pairs), three views: 251, 242 and
// 1 539, for 196, 112 and 1 427 at an exposure of 1.
// (rays.wgsl comes before this file.)

@group(1) @binding(0) var scene: texture_2d<f32>;    // the picture the light pass has just drawn
@group(1) @binding(1) var before: texture_2d<f32>;   // x: the exposure it was drawn with, y: the seconds then

// The light, on average, at which the exposure is 1: a meadow under the
// sun by day; by night more than an open night under stars alone gives
// (0.0037), so that a night with no moon, and a wood by night, are not
// black. (The average of the logarithm, as measured below, at an
// exposure of 1.) By night it goes nearly all the way, never under 1,
// and further up: under trees at night a tenth of the light is left.
const KEY: f32 = 0.24;
const KEY_NIGHT: f32 = 0.006;
const STRENGTH_NIGHT: f32 = 0.9;
const MOST_NIGHT: f32 = 8.0;
// How far it goes toward making every view as bright (0: not at all, 1: all the way).
const STRENGTH: f32 = 0.25;
const LEAST: f32 = 0.6;
const MOST: f32 = 3.0;
// How many seconds it takes (to go 0.63 of the way): for a small change,
// to get used to more light, and to less. Getting used to the dark is
// the slowest. A small change is followed nearly at once: slowly, the
// picture went on brightening for a second after one stopped walking
// (Karst).
const SOON: f32 = 0.1;
const TO_LIGHT: f32 = 0.25;
const TO_DARK: f32 = 0.65;
// The picture is measured at this many places across and down.
const ACROSS: i32 = 48;
const DOWN: i32 = 27;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs() -> @location(0) vec4<f32> {
    let old = textureLoad(before, vec2<i32>(0), 0);
    if (globals.meter.x == 0.0) {
        return vec4<f32>(1.0, globals.clock.x, 0.0, 0.0);
    }
    let was = select(1.0, old.x, old.x > 0.0);
    // The average of the logarithm: a few very bright pixels then count
    // for little, as they do for the eye. Of the light itself: what is
    // shown, back through `shown`'s curve, less the exposure it had.
    let size = vec2<i32>(textureDimensions(scene));
    var sum = 0.0;
    for (var j = 0; j < DOWN; j++) {
        for (var k = 0; k < ACROSS; k++) {
            let d = textureLoad(scene, vec2<i32>((2 * k + 1) * size.x / (2 * ACROSS), (2 * j + 1) * size.y / (2 * DOWN)), 0).rgb;
            sum += log(max(dot(unshown(d), vec3<f32>(0.2126, 0.7152, 0.0722)) / was, 1e-4));
        }
    }
    let day = daylight();
    let goal = clamp(pow(mix(KEY_NIGHT, KEY, day) / exp(sum / f32(ACROSS * DOWN)), mix(STRENGTH_NIGHT, STRENGTH, day)), mix(1.0, LEAST, day), mix(MOST_NIGHT, MOST, day));
    var e = goal;
    if (old.x > 0.0 && globals.meter.y == 0.0) {
        let slow = select(TO_DARK, TO_LIGHT, goal < old.x);
        let takes = mix(SOON, slow, smoothstep(0.2, 0.7, abs(log(goal / old.x))));
        // (The clock starts again from 0 every `CLOCK_TURN` seconds.)
        let since = globals.clock.x - old.y;
        e = mix(old.x, goal, 1.0 - exp(-(since + select(0.0, CLOCK_TURN, since < 0.0)) / takes));
    }
    return vec4<f32>(e, globals.clock.x, 0.0, 0.0);
}
