//! karst-core: Karst's world on rings of octree steps.
//!
//! Keys
//!   Click          turn mouse look on      Esc or Tab  free the mouse and show the world's sliders
//!   WASD           move (Shift: faster)    F  walk / fly
//!   Walking:       Space jumps; in deep water one swims the way one looks, Space up and C down
//!   Flying:        W / S go the way the camera looks (the mouse steers,
//!                  up and down too), Space / C straight up / down,
//!                  Ctrl 100 times faster
//!   Mouse taken    left button digs a hole where the middle of the window looks, right button
//!                  builds a block there; the wheel makes both larger or smaller
//!   Arrows         move the sun by hand
//!   Mouse free     the sliders at the bottom set the time of day, the date, the weather, the temperature
//!                  how far the detail goes and how many rays the sun's shadows are made of
//!   Title screen   the mouse, or the arrows with Space or Enter, and Esc to go back
//!   Y              the weather goes its own way again
//!   V              voxel view: the octrees themselves, each chunk in a colour of its own
//!   R              steps view: how many steps each ray toward the sun took
//!   T              the frames blended into one another (steadier) / each as it is drawn
//!   X              the exposure follows how bright the picture is / stays as it is
//!   F1             readout (frame time, the mesh and light passes' time, the threads' time making land and
//!                  reading it from the disk, triangles, memory)
//!   N              (karst-world) flies to the next natural wonder; with Shift, to the one before
//!   (The settings list those one plays with: `title::KEYS`.)
//!
//! Options
//!   --cam " x,y,z,yaw,pitch"   where from: x and z in metres, y metres above
//!                              the ground, the angles in radians
//!   --sun " azimuth,elevation" where the sun stands, in radians
//!   --hour H                   the hour of the day (22 for night): it places the sun, and the moon, not --sun
//!   --month M                  the date, in months since the new year (5.5, mid-June, if not said)
//!   --weather W                the weather, held there: 0 not a cloud, to 1 a thunderstorm
//!   --temp T                   the temperature at the lake (C)
//!   --mist M --fog F --rays R  mist over the low ground, fog, the sun's rays in the haze, held at that strength (0 to 1)
//!   --scene clutter            a scene to test on: the land with pillars, lumps in the air and slabs all over it
//!   --flat                     a generated world without its small relief (world/detail.rs), to compare
//!   --dry                      a generated world without its rivers (world/rivers.rs), to compare
//!   --rings N,N,N              how far each ring of the land reaches: how many of its chunks (64 cells)
//!                              it is wide, from one side to the other. The first number is for the ring
//!                              with cells of 1 cm, the next for 2 cm, then 4 cm and so on, and the last
//!                              for all the rings after it. The first may be 0: that ring is left out.
//!                              Each is half the one before it at the least. Or low, medium, high or ultra:
//!                              16, 22, 32 or 40 for all, which is what the settings' slider does (as that was
//!                              left, if not said, and medium at first). What each ring then costs is printed
//!                              with --screenshot
//!   --shadows NAME             how many rays the sun's shadows are made of (lowest, low, medium, high or
//!                              ultra, a ray for every pixel), in place of what the save has
//!   --change-rings NAME,NAME   with --screenshot: once loaded, the rings are made that wide with the game on,
//!                              one after the other, as the slider does it, and how it went is printed
//!   --plant "kind,x,z,seed,age,clear"  first plants a tree in the world (--world), kept there: of
//!                              that kind (oak, fir, tall-oak, ginkgo, maple, cherry, birch, pine,
//!                              bush, juniper, fern), its foot at x, z (metres), the one of its
//!                              kind that seed gives (1 to 5, then the same ones turned a quarter, 1 if not said), that old (0
//!                              to 1, full grown if not said), and the land's own trees kept that
//!                              many metres from it (4 if not said)
//!   --forest N --spacing M     a wood to try things on, in place of the land's own trees: N trees round the start, one to a square
//!                              of M metres (8 if not said)
//!   --save DIR                 the folder the game is kept in: what was dug and built, and where
//!                              the player is. In a window it is karst-core/save in the user's data
//!                              folder if not said; without a window nothing is kept if not said
//!   --world DIR                the folder of the world's own store: the baked trees, which are made there
//!                              as the game starts if it has not got them (11 s), and what was added to the
//!                              world by hand, shapes kept as octrees and changes. karst-core/world in the
//!                              user's data folder if not said. One game at a time has it open
//!                              (karst-world: the generated world to play in, as world-builder's `bake`
//!                              makes it. It is only read. In a window the menu asks which one if not
//!                              said; a picture is of world 42, beside this folder)
//!   --new-world SEED           (karst-world) the world of that seed, made first if it is not there yet (6 minutes)
//!   --worlds DIR               (karst-world) where the player's generated worlds are: karst-core/worlds in the
//!                              user's data folder if not said
//!   --menu PAGE                (karst-world) with --screenshot: the menu of worlds, at worlds; at new,SEED with the
//!                              map of that world; at map,SEED while that is drawn; at making,SEED after 20 s
//!   --wonder N                 (karst-world) starts over that natural wonder, by its number in the list
//!                              printed at the start
//!   --edit-world               what is dug and built now is the world's, kept there, not the player's
//!   --arch " x,z,span,cell"    first adds an arch of rock that wide (metres) to the world, standing
//!                              at x, z, kept in cells of that many cm at the finest (a power of
//!                              two): a shape to try the world's octrees on
//!   --cache MB --parked MB     how much the streamer's cache may hold (1000), and the chunks kept on
//!                              the graphics card when no ring shows them (1000)
//!   --without FEATURES         drawn as on a graphics card without them (a browser's, a phone's):
//!                              first-instance, draw-count, or both with a comma between
//!
//! Without a window
//!   --screenshot FILE          load, write a picture and leave
//!   --width W --height H       the picture's size
//!   --frames N                 after this many frames, a 60th of a second each (90 if not said)
//!   --kept K                   the last K of those frames written too, FILE.0.png the last, FILE.1.png
//!                              the one before: what changes from frame to frame is counted between
//!                              these, of one run, not between two runs, which differ by themselves
//!   --creep ASIDE,AHEAD        the camera goes so far (cm) with each of those frames: for what crawls
//!                              as it moves, with --kept
//!   --voxels                   the voxel view
//!   --steps                    the steps view
//!   --no-taa                   each frame as it is drawn, not blended into the frames before
//!   --no-occlusion             every chunk in view drawn, hidden behind a nearer one or not
//!   --fixed-exposure           the light shown as it is, whatever the picture's brightness
//!   --overlay                  with the readout
//!   --ui                       with the clock and the sliders
//!   --page PAGE                with the title screen, once loaded: start, erase or settings
//!   --loading F                with the title screen at F done (0 to 1; 1: ready). Where trees are
//!                              still to be made: as it is once F of them are there, and no further
//!   --dig / --build            a click first, where the middle of the picture looks: a hole, or a block
//!   --brush CM                 with the brush that size (20 if not said)
//!   --clicks " yaw,pitch,frames;..."  after that click, more holes, each aimed so far aside (radians) of where the
//!                              camera looks, so many frames after the one before (0: once that one is shown):
//!                              to cut a trunk through with a small brush
//!   --then " x,y,z,yaw,pitch"  after the click the camera goes there (as --cam): to watch a tree fall
//!   --every N                  with --kept: of the frames, one in N kept (FILE.0.png the last)
//!   --run M_PER_S --metres M   first go forward that far at that speed, on
//!                              foot, in real time, and say how the loading kept up
//!   --back                     with --run: and back again the same way

mod app;
mod gpu;
mod sky;
mod store;
mod trees;
mod ui;
mod world;

pub use app::{Program, run};
