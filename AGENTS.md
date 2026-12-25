# Working in this repository

Karst8 is Karst (`../karst`) written again from an empty project, a piece at
a time, so that nothing is carried over without being read. Karst stays
beside it as the source to migrate from and the picture to compare with.

## Flickering and clipping are the worst enemies

A picture that flickers, standing or walking, and a thing that changes
at one step as a ring takes it over from another (clipping), are worse
than anything else that can be wrong with it. A less realistic look is
always preferred to either: a fir that is fuller than a fir, a crown
with fewer and larger sprays, a twig thicker than it is. Read this
before drawing anything new, and add to it what is learned.

Nothing is drawn thinner than a pixel and a half.

- What is thinner than that is on a pixel or beside it as it falls,
  and each frame falls a part of a pixel aside of the last
  (`taa.wgsl`): it flickers with the camera still, and more when it
  moves. The more its colour differs from what is behind, the more:
  snow on needles, a twig against the sky.
- So a thing is made as thick as it is seen, where it is seen. A
  ring's wood is never thinner than three quarters of its cells
  (`Skeleton::wood`). Nothing of a fir's spray is thinner than a pixel
  and a half (`frond_seen` in leaves.wgsl).
- A pattern of fine parts, needles, leaflets, the grain of a texture,
  is closed into the shape its parts fill before they come down to a
  pixel: the needles of a frond widen into a strip, a leaf card
  dissolves into the mass behind it (`LEAVES_GO`). Not cut off, and
  not left to go under a pixel.
- It holds a step away as much as far off: the player walks up to
  things. A row of fine parts, the needles along a frond, is drawn
  part by part only where each part, and each gap between two, is two
  pixels wide and more: a fir's needles within a metre of the eye, and
  closed into the frond's strip by 2 m. Closed from 2.3 m to 7 m the
  fronds of a fir a few metres off still flickered.
- A row of thin parts is the worst there is: all of it is edge. What
  flickers goes by how much edge there is and by how far the two sides
  of it are apart in colour. Fewer and wider parts do not help while
  they are still a pixel or two wide (needles 1.3 cm apart for 0.8:
  the same); what helps is to have no such parts.
- When it cannot be both as thin as it is and steady, it is thicker.

What changes with the distance changes by the distance, a little at a
time.

- How many, how large, how thick, how detailed goes by how far the
  thing is or by how large a pixel is on it, worked out where it is
  drawn. Never by which ring draws it: a ring takes a place over from
  another at one step, some metres further when walking away than
  when coming near, and whatever goes by the ring jumps there.
- A ring holds what is drawn at its near side, as large as it is drawn
  at its far side (`Card::in_ring`), and the shader brings it to what
  the distance asks. A ring is drawn to 1.7 times where it hands over
  (`RING_OUT`), not only to there.
- The rings draw the same things: the same cards, fewer of them, not
  cards of their own. What is added to a tree takes random draws of
  its own, so that the rest of the tree is what it was.
- A pattern is laid by the place in the world, never from a ring's
  window or a chunk's corner: the bark was laid from each ring's
  window, and changed at every hand-over.

It is what is drawn that is made steady, not the picture afterwards.

- A flicker is not hidden by blending more frames together: what
  moves would trail, and it does nothing for a camera that moves.
  (Tried for the firs, a frame counting for 0.004 of a standing
  picture where it is fine in place of 0.03: it steadied them, and
  was not taken.)
- Nothing is random from frame to frame, and nothing is denoised.

How it is measured. Looking at one picture shows neither.

- Standing: the last frames of one run (`--frames N --kept 4`), and
  the pixels that change from each to the next by more than 4 and by
  more than 8 levels. Of one run: a frame counts for 0.03 of a standing
  picture, and nothing changes by 24 levels in a frame. Several pairs:
  they differ, by where each frame fell.
- Not two runs a frame apart. Two runs of one build differ by
  themselves, by thousands of pixels, and that was read as flicker: a
  standing fir was said to change in 16 000 to 32 000 pixels by more
  than 8 levels, and in one run it is 400 to 1 400.
- Moving: two pictures a few millimetres apart, each one frame
  (`--no-taa`), counted the same way. Not a step that moves the
  picture by pixels: that counts the picture, not the flicker.
- Clipping: the same thing from distances either side of each
  hand-over (5.14, 10.3, 20.6 and 41 m at 1280 x 720), brought to one
  size, side by side.
- Where it shows most: under snow, against the sky, under a low sun.
- Against the build before, the same view and the same frames. Where
  two runs are compared (moving, clipping), two runs of one build
  differ too: count that first.
- From where the player stands: at eye height, a step from the thing
  and then further off, not only from where it was first seen wrong.
- What is done against a flicker or a step says so in a comment where
  it is done, with what was measured.

## It is an octree, everywhere

Everything that divides space divides it in two along each axis:

- A ring's cells are twice as wide as those of the ring before it: 1 cm,
  2 cm, 4 cm, and so on (`rings::cell`).
- A chunk of one ring covers eight chunks of the ring before it.
- A chunk is a power of two of cells wide, and the tree of its voxels is
  an octree.

The octree is the world, and the only place it is kept. A chunk is its
octree (`octree.rs`): which of its cells are empty or solid, and in the
cells the surface passes through, how far the corners are from the surface
and what it is made of. The land is written into the octrees (`land.rs`);
the mesh is made from the octrees and from nothing else (`mesh.rs`); the
rays go through the octrees and are tested against the same surface. No
second description of the world beside it, and no rule that makes one
reader see the octree differently from another.

Whatever needs a ray uses the octree: shadows, light that bounces,
reflections, what is under the crosshair, what the walker stands on, and
anything of the kind that comes later. A ray is never tested against the
land's meshes, and the pass that draws the meshes traces nothing: it only says
what is seen in each pixel, and the passes after it send their rays
through the octrees (`trace` in `shaders/rays.wgsl`; on the program's
side, the octrees kept in `stream.rs`). The land's meshes are for the eye only.

What moves is the one exception: it is a mesh and in no octree, so the
rays go through its triangles, in a tree of boxes (`movers.rs`,
`through_movers` in `shaders/rays.wgsl`). All that is only a mesh is to
be done so, the same way: a falling tree now, people and creatures when
they come. They are the same rays from the same places as the land's, and
give the same kinds of answers (stopped, or so much foliage). There is no
shadow map. A thing that changes shape each frame keeps its tree of
boxes and has them fitted again round its triangles: not written yet, but
tried on 14 509 triangles, 0.18 ms on one thread. When a thing comes to
rest the octree takes over, and it must then look as it did: compare the
brightness in the frames before and after.

Collision uses the octree, whenever it can: what the walker stands on,
what stops it, and later whatever else must not go through the world
(what falls, what is thrown, what is placed). It asks the octrees how far
a place is from the surface (`Streamer::distance`), never the land's
generator and never the meshes. The one place the generator's height is
still asked is where nothing is loaded yet: to put the camera `--cam`'s
metres above the ground at the start.

This is not a setting. Do not make the factor a parameter, a constant with
a name that suggests it could be another number, or an argument; write the
doubling as what it is (a shift by one, a division by two), in one place
where that can be done (see "Reuse" below).

Nothing may depend on a ring having a particular cell size. A rule such as
"twigs are drawn up to 4 cm cells" is written as what it means, by
comparing the thing's own size with the cell's ("a shape thinner than a
cell is left out"), so that it holds for every ring, and for rings that do
not exist yet.

## A map of the ground, where a ray would be sent every frame

Before sending rays every frame for something that does not change
from one frame to the next (what stands over the ground: crowns, a
roof, foliage), consider a map: a picture of the ground round the
camera, one column of the world a pixel, filled by rays through the
octrees, and read by the passes with a lookup. It is still the octree
that answers; the answer is kept.

- A column keeps its place as the camera moves: the picture comes
  round, and a column is found in it by its number in the world. So
  nothing in it changes when the camera does, which a ray from each
  pixel cannot promise.
- A band of rows is made again each frame, the whole map in half a
  second to a second: trees load, things are built and cut. What is
  made again must not depend on where the camera is, or it comes and
  goes (the streaks under the oak's limbs did).
- Read between the columns, never the nearest one, and let it count
  for less and less toward its edge: no squares, no line where it ends.
- Where the height matters, keep heights in it (a top, a bottom) and
  let the reader compare its own.
- A fine map near and a coarse one beyond, when an edge must be true
  near the camera.

The three there are: `shaders/crowns.wgsl` (where the leaves fall, and
the foliage over the ground for the sky's light) and
`shaders/cover.wgsl` (what rain and snow do not fall through). What
they gave is told with each under "What has been migrated". Not for
what moves with the sun or the camera: the sun's shadows stay rays.

One more is not filled by rays: where the land's own ground shows
rock (`ground.rs`). That ground is one material in the octrees, and
what it shows is a look, by where it is, as its textures are. Its maps
are made from the land's heights, on a thread, a cell when it comes
into a map, and what is dug or built is not in them: it has its own
material in the octrees. Several maps, each of cells twice as wide as
the one before, and the reader goes from one to the next with the
distance. So each holds the same thing, fixed in the world, and as how
far a place is from the border, not as the slope the border is drawn
by: then the next map draws the border where this one does, and it
stays put as one flies. A border between grounds added later goes the
same way.

## Keep it simple

- The simplest thing that does the job, first. No option, layer, cache or
  generality before something needs it and a measurement shows it pays.
- One way to do each thing. If a second way seems needed, change the first.
- Short functions with one purpose, named for what they do. A comment says
  why, not what.
- Remove what is no longer used, in the same change that stops using it.

## What must come at once is not made simpler

When trees can be cut: the mesh of what has just been cut (the falling
piece, the stump, the chunks the cut went through) is shown at once,
made without simplification if making it simpler would make it wait.
(Written when the processor made the meshes, and making one simpler was
six times the work of making it, 6.7 ms against 1.1 ms. The graphics
card makes them now, mesher.rs, simpler in the same pass: what a cut
must not wait for there is the chunks still loading ahead of it.) The
same goes for anything else the player does and must see answered in
the next frames, edits above all.

# Reuse

- Before writing a function, look for the one that already does it, here
  first, then in Karst. Each fact about the world (a cell's size, where a
  ring's window lies, how a position is packed) is worked out in one
  function, and everything else calls it.
- The same holds between the program and its shaders: a number both need
  is sent from the one to the other, not written twice.
- Migrating from Karst means reading the piece, keeping what it does, and
  writing it to these rules. Do not bring over a constant, a special case
  or a comment's measurement without checking that it still holds here.

## Branches and commits

- Every feature and every fix goes in its own branch (`feat/...`,
  `fix/...`, `perf/...`, `docs/...`), and is committed there. Do not leave
  finished work uncommitted, and do not mix two unrelated changes in one
  branch or one commit.
- Merge to `main` only when asked.
- Claude is never added to a commit: no `Co-Authored-By: Claude ...` line,
  no "Generated with Claude Code" line, and Claude is neither author nor
  committer. The same holds for any other AI model or agent. Its part in
  the project is recorded in `CONTRIBUTORS.md` and nowhere else.

## Testing

- Always run the program headless: `--screenshot FILE` renders a picture
  and exits without opening a window; `--run M_PER_S --metres M` goes
  forward first and says how the streaming kept up. Never start the
  windowed program to check a change. Look at the picture before believing
  anything measured on it.
- Give it a world of its own, `--world DIR`, the same one from run to run.
  Without, it opens the player's, as the game does: refused while a game
  has it open, and its baked trees made again for the program tested,
  and again for the game after. A new one takes 11 s and 717 MB.
- Only measured numbers go in comments and commit messages.

To measure performance, build with `cargo build --profile perf` and run
`target/perf/karst8`: the program's own code as one unit, slower to
build. Compare two versions built the same way, never one of each.

To see where the processor's time goes, use the profiler: `perf record
-g PROGRAM ...` then `perf report`. It needs the setting
`kernel.perf_event_paranoid` at 2 or less (`cat
/proc/sys/kernel/perf_event_paranoid`), which is lost when the machine
restarts. If it is higher, ask the user to run `sudo sysctl -w
kernel.perf_event_paranoid=2`: they have agreed to be asked. Do not
change it any other way. Timers written into the code for a
measurement come out again before the commit.

To test what bare land does not show (rays among things, meshes of
things that stand and hang over), pass `--scene clutter`: the land with
pillars, lumps in the air and slabs all over it (`terrain::clutter`). It
is a test scene only: nothing of the world is to depend on it. Run it
with `--rings 8`: with the usual rings its octrees need more room on
the graphics card than there is at first (`stream::nodes`). More is
made (`Streamer::fit`), if the card has the memory; those that find
none cast no shadow until they do (see below).

To look at a ground's texture or at a tree, or to change one, use the
viewer, the second program (`target/release/karst8_viewer`,
`src/viewer.rs`): a texture at a time on a floor, a cube and a ball, or
a tree on a floor, drawn by the game's own renderer and shaders, chosen
in a menu that scrolls. The sliders are the game's, with the snow that
lies for a texture, and for a tree its seed and its age. A texture's
scene loads in 0.3 s where the world takes 7.3 s (a headless run is
1.2 s in all with `--frames 1`: the rest is the program starting), and
in its window shows as it arrives. (The time a headless run says it
loaded in is taken after its frames are drawn: compare loads with
`--frames 1`.) Headless it takes `--texture NAME` or `--tree NAME`,
`--seed N`, `--age A`, `--orbit " yaw,pitch,metres"`, `--look M` (how
high the camera looks: by default the middle of the tree, which is in
its crown; `--look 1.5` for the trunk), `--moved " x,y,z"` (metres:
where the keys W A S D E Q have flown what it looks at), `--snow CM` and
the game's `--hour`, `--month`, `--temp`, `--weather`, `--ui`. Which
ground a texture's scene is shown as is told to mesh.wgsl, not written
in the voxels. A new texture or tree is a line in `viewer::MENU`. The
viewer's scene and its menu are for looking only: nothing of the world
is to depend on them.

A headless run says how full the octrees' store is and how many octrees
were left out. Left out must be 0 for a picture or a timing to count.

# Baked trees

The land's trees are made once and kept in the world's store: each
species, five seeds, four ages (`trees::VARIANTS`, `STAGES`), each as
meshes for its nearer levels and as pictures of itself from 24 sides for
further off (`bake::far`), and its cells for the land's octrees, from
cells of 4 cm (`bake.rs`). Its meshes are made by bake.rs alone (`tubes`
for the wood, `masses` and `Simpler` for the foliage), never by the
land's mesher.

The game makes them as it starts, before it loads anything, if the store
has not got them all (`bake::Making`, 11 to 12 s; the title screen
names them). They are made again when the program they come from has changed:
the store keeps a number worked out from the sources (`bake::version`),
so a baked tree is never an older one than the code says. A source file
that what is baked comes to depend on is added to that list.

On the disk they are 717 MB, compressed (lz4) by the store, for 860 as
the program has them: the grids' rows 35 for 137, and the meshes hardly
smaller than they were.

One rule draws every plant, by how large it is on the screen: meshes
down to `bake::FAR_PIXELS` high, its picture down to `GONE_PIXELS`, then
nothing. The picture is of what the plant's last level of meshes shows,
its leaf cards, masses and wood, and each texel is drawn as what it came
from, and where: how near the eye it is, from the picture's square, is
kept with it, and its sun rays start from the mesh's surface, not from
inside the crown. Do not give a species or a layer a rule of its own: change the one
rule, or what the plant is baked from.

Each tree is drawn as a mesh where it stands, any of four ways round
(`forest.rs`): it is baked one way, and turned as it is drawn. The land
makes no surface from a tree but its roots, which it lays on its own
ground. How far the rings reach (`--rings`) changes nothing of what is
baked: it only says how far off each level is drawn.

What each plant is drawn as, frame by frame, the graphics card works out
(`choose.rs`, `choose.wgsl`): the program sends the squares of plants
once, and each frame says which squares to go through; it reads back
which levels of which trees were wanted, and reads those from the store.
Do not bring that back to the processor plant by plant: it was 0.41 ms a
frame over a wood, and 2.54 ms with every tree a mesh down to 4 pixels,
against 0.12 and 0.10 ms now.

The trees and the chunks are drawn by draws the graphics card is told
of in a buffer, each saying from which of the things drawn it starts,
and the trees' also how many there are (`gpu::DRAW_FEATURES`). A card
without one or both (a browser's, some phones', a Mac's for the second)
draws them another way, and the picture is the same: the chunks a call
each, the far squares too; the trees' meshes with the mesh in each draw's
base vertex, their vertices and places read by the shader
(`vs_pulled_cards` in mesh.wgsl); and without the count, as many draws
as there are levels of trees on the card, those past the frame's empty.
`--without first-instance,draw-count` draws so on any card: try a change
to how the trees or the chunks are drawn that way too. (At six views,
each way the same chunks and trees, and no more pixels apart from the
usual way than two runs of it are.)

The rays go through the land's octrees and never through a mesh, so the
land holds the baked trees in its octrees all the same, and they cast
their shadows, shelter the ground from the snow and drop their leaves on
it as the land's own trees do:

- In the rings with cells of 4 cm and wider (`bake::GRIDS_FROM`) the tree
  is not worked out again: what was baked of it in the ring's cells, its
  distances on the ring's lattice, is copied point for point
  (`bake::Grid`, `land::Stands`). For that a tree stands on the ring's
  lattice, half a cell from where it is drawn at the most, and is turned
  by quarter turns only.
- In the two finest rings its wood is written from its skeleton, as the
  land's own trees are (`Column::trunks`).
- No surface is made from either. They are laid over the land last
  (`Column::lay_baked`), and a chunk that holds any has two octrees from
  the one writing of the land: as it was before them, for the meshes,
  and with them, for the rays (`Column::written`).

A hole or a block is in the land's octrees, and what is baked of a tree
is whole. So a baked tree that a change by hand reaches is the land's
from then on (`Standing::own`, `Skeleton::reached`): the land makes all
of it as it does where nothing is baked, turned as it stood, and it is
drawn from what was baked no more. Which trees those are is worked out
from the changes themselves, with nothing more kept in the save. The
first change to reach a tree asks again for every chunk the tree is in
(`Game::click`, `Streamer::again`); the tree is drawn as it was baked
until the land shows them all, in the same frame (`Forest::hand`).

Not so in the viewer, nor of a wood planted to try things on
(`--forest`): those trees are the land's own, as it makes them.

# Tried and dropped

Read this before trying to make something faster; add to it whenever an
attempt is measured and dropped. (Karst's own list is in its `AGENTS.md`.)

Measurements that misled:

- The longest frame after a click (`--dig`), with baked trees: 119 to
  178 ms for 41 to 55 with the land's own trees. The click is made 50
  frames after the load, and those frames do not wait for the graphics
  card: the trees' meshes were still being read and sent in the frames
  that were timed. After 600 frames that do wait, 24 to 37 ms for both.

- Flicker under a standing camera counted between two runs of the
  program, one a frame longer than the other: see "Flickering and
  clipping are the worst enemies". Between frames of one run
  (`--kept`).
- Leaf cards added with draws from the generator's own sequence: every
  card after them changed as well, gaps closed here and opened there,
  and one place before and after said nothing. Cards added to a tree
  take draws of their own (the tip cards in `Skeleton::cards`).
- The frames of a walk (`--run 6 --metres 60` from the start, rings high)
  compared between builds: it grazes a tree 28 m on, and the same build
  passes it in one run and is stopped by it in the next, 263 frames in
  10 s or 832 to 865 in 20. Compare the runs that went as far.
- A headless picture with `--hour` and no `--weather`: the weather goes
  its own way and was overcast, the whole view dark with no shadow in
  it. Hold it (`--weather 0.2` is fair) to look at the sun's shadows.
- A headless load that sent its frames without waiting for the card
  to draw them: once a frame took the card longer than the loop took
  to send one, the frames queued and each batch of meshes waited
  behind them, longer every time (99 ms, then 135, 179 ... 3244). A
  wood of 25 trees seen from 50 m off loaded in 14 to 100 s, the
  start view once in 89 s. The game in its window was never so: the
  screen holds it back. The loading loop waits for each frame now
  (4.7 to 5.0 s for that wood).
- Two pictures of the card's meshes compared as if a build made one
  picture: two runs of one build differ, on the start view, in 6500
  to 7500 pixels by more than 8 levels and in 760 to 800 by more than
  24 (the meshes depend on which chunks were there when each was
  made). A difference of that size between two builds says nothing.
- The time `--screenshot` printed as "loaded in" was read after the
  90 frames drawn for the picture, each read back from the graphics
  card: 0.7 s that had nothing to do with loading, in every load time
  noted before this (the oak from 16 m said 1.4 s and loads in 0.7 s).
  Changes that took a tenth of a second off the work seemed to give
  nothing. It is read when the loading ends now.
- A net of lit and dark squares on a trunk, taken for a fault of the
  light: three changes to the sun's rays and to the relief's light left
  it as it was. It was the shape itself (the joins of the wood cut
  short). The steps view (`--steps`) shows a surface's own lumps, and a
  build with the suspected part left out says whether it is the cause:
  do both before changing the light.
- Flicker under a moving camera counted as the pixels that change
  between two pictures a step apart: near the camera most of that is
  the texture rightly moving. What says how much a view will shimmer is
  how far the picture is from one made with four times the pixels
  (`--width 2560 --height 1440`, averaged two by two), by bands of rows.
  Anything that fades by a pixel's width must be given the same width
  in both, or the two pictures differ by the fade itself. And it
  also counts a texture that is merely less sharp than it could be:
  the rock's fine detail texture came out at 3 to 4.7 levels by it and
  is steady. The surer measure is three pictures half a pixel of turn
  apart (`--cam` with the yaw 0.0008 further each time), and how far
  the middle one is from the mean of the other two, in the middle
  columns, by bands of rows: grass 4.2, 3.4, 2.0 before the relief
  faded, 0.8, 0.6, 1.0 after, 0.4, 0.1, 0.3 before the textures; rock
  1.0 to 1.2 throughout, 0.4 to 0.7 without its detail texture; the
  near grass, which looks steady, 0.9.
- A change of lighting judged by still pictures only: the sky gave the
  ground less than half the fill light it had, every grain of the
  ground stood out more, and the whole picture shimmered more under a
  moving camera (pixels changing by more than 24 levels for a step of
  3.5 cm: 86 795 against 62 998). After a change to the light, render
  two pictures 3.5 cm apart, before and after, and count.

- A flicker looked for in two pictures a frame apart with nothing
  changing: the clouds' flicker showed only while the weather moved.
  `--frames N` gives the picture after N frames; to find that one, a
  build that moved the slider and compared each frame with the last was
  needed.

- A part timed alone on one thread, when all the threads do it at once
  in a load. The mesher's table of 65 x 65 x 65 places, made anew for
  every chunk, cost 3 % of the mesher's time alone (0.480 against
  0.466 ms a chunk) and was dropped; under a load it was 30 % (1.37
  against 0.95 ms), and it was put back. What writes much memory is
  timed in a load.
- The cluttered scene with the usual rings: 2092 of its octrees found no
  room on the graphics card (96 M numbers; bare land takes 67.9 M) and
  cast no shadow, so that it had patches of light where all is shade.
  Every timing of that scene in this list up to the soft shadows was
  made so, the two sides of each comparison alike. A stepped edge seen
  on those patches was taken for a fault of the soft shadow; with every
  octree there (`--pixels-per-cell 4`, which is `--rings 8` now: 46.8 M numbers) it is not seen.
- Views in which the fault does not show. A soft shadow's edge was cut
  into teeth where its ray came into a solid cell, and letting the ray
  go on was tried and dropped for "little gained": 61 abrupt steps to
  42 in a view of far things, the mean difference the same. In a view
  from eye height looking down at the shadow of a boulder under a high
  sun, where it was plain to see, it is 223 steps to 29. A fault of
  shadows is looked for from close, on the ground, under more than one
  sun.

- The start of a program under another name, or the first after its
  shaders have changed: the driver has them all to compile, 6.0 to 7.3 s
  where a second start is 0.86. It keeps them by the program's name, so
  that a copy of a build called something else baked its trees "in" 16.4 s
  for 12.9 and did as much work. Start each build once before timing it,
  or give it a cache of its own (`__GL_SHADER_DISK_CACHE_PATH=DIR`, with
  an NVIDIA card).

Tried and dropped:

- A falling tree in octrees of its own, in its own frame, the ray turned
  into them: the same picture and shade as through its triangles, but
  10.5 ms of light pass for 10.2, and an old oak's wood took 234 ms to
  write in cells of 4 cm where its triangles and their boxes take 8. Nor
  would it do for what changes shape.
- The foliage of what moves over a place found by a ray straight up from
  each pixel: 13.8 to 14.0 ms of light pass while an oak falls. The
  columns of the crowns' map it is over are made again each frame
  instead: 10.5 to 10.7 ms (both with the octrees).
- Under bare trees and a low sun (a wood of 100 at the end of December,
  ten in the morning), where the light pass is 16.4 to 17.0 ms for 8.4
  in summer. A ray for every pixel is 18.4 ms there: the picture is all
  outlines and thin shadows, and one ray in four saves next to nothing.
  5.4 ms of it is the bare broadleaves' masses, which are still in the
  octrees and count for nothing (measured with oaks grown without
  them: 13.7 ms to 8.3, and the mesh pass 6.4 to 4.1), 4.2 ms of that
  in `leaves_near` alone.
  - a second bit in a chunk's first number, "needles in it", for
    `leaves_near` to go by a chunk without any when the broadleaves are
    bare: 13.8 to 13.9 ms either way. A chunk of the foliage's ring is
    10 m wide, as far as `leaves_near` goes, and with firs among the
    oaks nearly every chunk at the height of the crowns has needles.
    What it wants is the same thing told of a part of a chunk, and a
    node has no bit left for it.
  - the masses that have gone left out in the vertex stage, as the
    fallen sprays are: a mass's corners are also those of the
    triangles of wood and needles beside it, which were drawn out
    across the picture.
- Made (the difference was judged invisible; it is no dropped
  attempt, and stays here for its numbers): bark
  made simpler without the way it faces counting (`FACING`, the
  library's plain edge collapse for the meshes that are mostly bark).
  The oak loads in 3.03 s for 3.30 from 1.6 m, 2.06 for 2.21 from 7 m,
  0.53 for 0.55 from 16 m, with 2.07 M triangles for 3.13 M, 1.64 for
  2.29 and 0.89 for 1.02. The light on the trunk changes: 33 654
  pixels by more than 8 levels from 1.6 m, 1907 from 7 m.
- What the library's simplifying takes away, the oak from 7 m: of 9.1 M
  triangles 1.7 M are left, the viewer's flat floor going from 4.5 M to
  0.3 M and the bark from 4.6 M to 1.4 M, in 6.0 s and 5.5 s of the
  threads' time. A floor that flat is the viewer's alone: a way of our
  own that only joins what lies on a plane would be measured on it and
  give little on real land.
- A tree's wood (`wood` in land.rs), after the blocks of 8 points:
  a second level of blocks of 2 inside each (10.0 to 8.8 s of the
  threads' time for the oak's foot from 1.6 m), and the joins bounded
  stick by stick from how far apart the sticks are (to 8.4 s): the load
  itself went from 5.7 to 5.5 s, and both were taken out. What is left
  of that time is not distances (215 M of them): it is each chunk's
  own arrays.
- A chunk's foliage points gathered in a list first, to tell an empty
  chunk before anything is written: the oak's foot loaded in 13.8 s
  for 7.8 s (lists of 4 MB a chunk on 15 threads). The grid is asked
  instead (`Foliage::touches`).
- That table wiped whole before each chunk (`fill`) rather than only
  where it was written: 1.37 ms a chunk, the same as making it anew. It
  is the megabyte written by every thread that costs, not the asking
  for it.

- The table of which lattice points are a boulder's (`stone` in
  `land.rs`, a quarter of a megabyte zeroed for every chunk) made only
  for the chunks a boulder reaches into: writing a chunk's octree
  1.60 ms instead of 1.73 ms under a load, 0.8 s of work in a load, and
  the wait the same (5.4 to 5.6 s both).

- A ray taking its way down a chunk's octree again from the last node
  its new cell shares with the one before, not from the root at every
  step (Karst's tracer did). Slower everywhere: on bare land the light
  pass 2.19 to 2.23 ms instead of 1.66 to 1.70 ms; on the cluttered
  scene 2.95 to 3.05 instead of 2.38 to 2.47, from above under a low
  sun 3.91 to 4.04 instead of 3.22 to 3.31, the voxel view 2.53 to 2.59
  instead of 2.17 to 2.30. Keeping the way without ever using it
  already costs 0.3 ms (2.72 ms), and using it 0.24 ms more: reading
  the upper nodes again is cheaper than working out where to start.
- The grid saying of an empty chunk how many chunks deep it is empty
  all round, so that a ray crosses them in one step (Karst's tracer
  did). For rays toward the sun, nothing: 2.38 to 2.40 ms against 2.36
  to 2.45 on the cluttered scene, 3.22 to 3.27 against 3.23 to 3.51
  under a low sun. For rays from the eye (the voxel view) 2.21 to
  2.37 ms against 2.36 to 2.40 there, 2.52 to 2.58 against 2.84 to
  2.88 on bare land. But the grid was worked out again whenever chunks
  arrived, and walking at 8 m/s drew 368 to 374 frames in 10 s instead
  of 859 to 867. Worth another try when there are rays that go off
  into open air (the sky's light, bounces), with a cheaper way to keep
  the grid.

- What a ray toward the sun costs, counted (a counter in the shader,
  1280 x 720): from bare land 67 steps on average for each pixel that
  traces, 87 under a low sun, 53 on the cluttered scene. The graphics
  card runs pixels in groups, each waiting for the longest ray of its
  group (Karst's notes: 32 at a time, and over half the steps were
  waiting, which its queue of rays cured). Here, in groups of 32, 7 % of
  the steps are waiting on bare land, 5 % under a low sun, 20 % on the
  cluttered scene: rays toward the sun all go one way. A queue is for
  when rays go every way (bounces, the sky's light).
- A chunk's tree with nodes of 4 x 4 x 4, three levels instead of six
  (its branch deleted, the code not kept), a ray crossing an empty block
  of 2 x 2 x 2 children in one step. Against the octree, the light
  pass: bare land 1.70 to 1.82 ms against 1.67 to 1.69; low sun 4.46 to
  4.51 against 4.62 to 4.73; voxel view 2.76 to 2.80 against 2.81 to
  2.88; cluttered scene 2.36 to 2.41 against 2.40 to 2.43, from above
  under a low sun 3.20 to 3.21 against 3.25 to 3.49, its voxel view
  2.27 to 2.37 against 2.36 to 2.45. Four hundredths at most, for a new
  format: the octree is kept. On that tree:
  - without the block of 2 x 2 x 2 crossed in one step, slower than the
    octree: 2.75 to 2.84 ms on the cluttered scene, 5.28 to 5.35 under
    a low sun on bare land;
  - the way down taken again from the last node shared: slower, as on
    the octree (2.17 ms against 1.72 on bare land, 2.81 to 3.01 against
    2.36 to 2.45 on the cluttered scene), and still slower kept in two
    plain variables rather than an array (2.02 and 2.66 ms);
  - the grid of empty chunks (see above) with its working-out made
    cheap: frames while walking at 8 m/s 808 to 813 in 10 s against 875
    to 878; rays toward the sun the same; rays from the eye 2.44 to
    2.55 ms against 2.78 to 2.81 on bare land, 2.20 to 2.26 against
    2.28 to 2.36 on the cluttered scene.
- A ray going up leaving a ring as soon as it is over all the ring has
  (each ring's top sent to the shader): 54 steps instead of 67 from
  bare land, and the light pass the same (1.60 to 1.80 ms against 1.68
  to 1.86; nothing under a low sun or on the cluttered scene). The
  steps it saves are the cheap ones, through empty chunks.
- The test of a ray against a cell's surface, four places along it,
  with one branch at the end rather than one at each place: 1.67 to
  1.73 ms against 1.68 to 1.72, the other views the same.

- Softer shadows than the near miss gives (see "What has been
  migrated"), each against 64 rays spread over the sun, under a low sun:
  - distances kept a cell further from the surface, for the near miss
    to see further: the same picture (mean difference of a pixel from
    the 64 rays 0.014 levels either way on the cluttered scene, 0.011 on
    bare land), 163 M numbers of octrees for bare land instead of
    67.9 M, and the light pass 7.0 ms instead of 5.0;
  - the sun as a square of 8 x 8 places, a bit each, and five rays
    (its middle and corners) whose cells hide the places behind them:
    light pass 8.31 to 8.35 ms on bare land against 1.69 to 1.85 for the
    hard shadow, 6.81 to 7.15 against 4.62 to 4.74 under a low sun, and
    further from the 64 rays than the near miss (0.048 against 0.010 on
    bare land);
  - the same with one ray, looking at the cubes beside it where its beam
    is out of its own: 62 ms going only as far as each side's cube
    reaches (the steps of five rays, each with up to five descents),
    17.7 ms looking beside only from cubes of two cells or less. A cell
    of an octree does not know the cell beside it: a beam pays a descent
    for each.
  - the five rays again, the four to the corners sent only where the
    first came near a surface and only over that stretch of its way: 2.19 ms on bare land, but
    6.76 under a low sun, and on the cluttered scene 5.53 against 2.31
    to 2.37, from above under a low sun 7.75 against 3.21 to 3.31; and
    still further from the 64 rays than the near miss (0.172 levels
    against 0.113 from above, 1456 pixels off by more than 24 against
    142).
- For the slit between two things, which the soft shadow shows too
  bright: what surfaces on opposite sides of the ray hide added up. Abrupt steps of more
  than 20 levels between two pixels where 64 rays have under 6, under a
  low sun: 173 against 61 on the cluttered scene from above, 21 against
  32 from the ground, 30 against 3 on bare land; 339 pixels off by more
  than 24 on the first against 142; light pass 4.60 ms against 3.73 to
  3.82.
- For sun rays that leave the ground at a low angle. They are the
  dearest rays there are: such a ray stays in the layer of smallest
  cells along the ground, for the 128 cells of each ring in turn. In a
  view from eye height down a slope that faces away from the sun at
  the sun's own height, 94 % of the rays take 128 to 510 steps and the
  light pass is 20.3 to 20.7 ms, against under 128 steps and 2 ms at
  the start (the steps view shows it). Two cures, neither kept:
  - A ray moves to the next ring after so many steps in one: 18.31 ms after 48 steps, with
    the picture the same; 14.24 ms after 24, with 10 468 pixels off by
    more than 8 levels from 64 rays, against 4: false shade on the
    slope.
  - The ray starts one ring coarser for each halving of the sine of
    its angle to the ground, under 0.5 or 0.25, up to one, two or three
    rings: 14.24
    to 17.44 ms, and 33 to 551 pixels off by more than 24 levels
    against 0, along the lines where the starting ring changes; at the
    start, 1 to 63 such pixels against 0 for 0.05 ms.
  How many cells such a ray crosses goes as one over its angle, in any
  ring: the cells free of surface are only as large as the ray is high
  above the ground. What was kept in the end sends fewer rays, not
  cheaper ones: one pixel in four (see what has been migrated).
- A step that goes down the octree from where the step before went,
  not from the chunk's root:
  the same picture, and slower. In the view above 26.06 ms with the
  node of every level kept in an array, 26.68 with the last node
  alone, against 20.28 to 20.70; at the start 2.67 and 2.60 against
  2.03. What the way down reads is not what a step waits for, and the
  loop with a fixed start is the faster one. Nor is it the test against
  the surface: with no sample taken in the cells (a wrong picture, and
  rays that go further) the same view is 18.0 ms.
- `break` in place of every `return` inside the loops of a ray: the
  same (1.74 to 1.82 ms against 1.69 to 1.80 on bare land, the other
  views alike). But in the shader of the 8 x 8 places a `return` inside
  two loops made the pass 67 ms for one ray, and 4.8 ms with `break`s:
  if a new shader is slow beyond reason, look there first.
- The foliage of a ray's first 10 m (`leaves_near`), other ways:
  - read from inside the ray's loop, only by the rays that get as far
    as the 16 cm ring: the light pass 10.7 to 15.7 ms for 3.5 to 4.2,
    as with a `return` inside two loops above;
  - read before the ray, for every ray, so that the ray knows what it
    is in when it comes to the 16 cm ring: 4.18 to 4.39 ms on a view
    where reading it after, for the rays nothing stopped, is 3.95 to
    4.42, and no simpler;
  - a plain half for a cell the mass's surface passes through, in
    place of the share of the way that is under it: 4.22 to 4.36 ms
    for the same, nothing.
- A chunk's lattice kept by blocks of 8 points, only where the surface
  is near, and the octree built from the blocks (branch
  `perf/lattice-by-blocks`, not merged): the pictures the same to the
  pixel, the oak from 16 m 0.49 s for 0.52 and the fir 0.90 for 0.96,
  but the oak from 7 m 2.14 s for 2.03 and from 1.6 m 3.28 for 2.99.
  Where most blocks have surface in them, near a crown, it is more to
  go through, not less.
- The land's noise (`terrain::noise`, 16.7 % of the start view's load
  by the profiler): the remainder taken from the division already
  made, nothing; the hashes of a cell's corners kept from one point
  to the next along a row, 3.27 s for 3.31, and more to read. Neither
  kept.
- Looked at and not made, the octree's cells in two numbers in place
  of three. The cells are nine tenths of the octrees' numbers (start
  view: 8.0 M numbers of nodes, 72.7 M of cells; the oak from 7 m:
  5.2 M and 48.0 M, before its foliage left the fine rings). Two
  numbers leave 7 bits a corner in place of 10, or a plane in place
  of eight corners; the rays' soft shadows read the corners, and what
  that does to them has not been measured.
- What the old Karst's loading was compared on (its viewer, the oak,
  profiled): a chunk costs it much the same as here (33 s of the
  threads' time for some 1500 chunks, a third of it in its mesher,
  16 % clearing memory). It is not faster by the chunk: it has fewer
  of them, three rings a tree (1, 4 and 16 cm), and it asks for
  distances only at the points of the surface, its trees being shapes
  and not voxels. Nor has it fewer leaf cards: 50 626 on its oak in
  the 4 cm ring, for 47 173 on the oak here (88 949 on the fir).
- A cell of an octree in two numbers in the program too, seven bits a
  corner in place of ten (branch `perf/cells-in-two-numbers`, not
  merged): the start view 421 MB for 505, loads and passes the same,
  1 to 494 pixels more than 24 levels off and 7623 in the bark's fine
  shadows from 1.6 m. Dropped: it leaves one byte for the material and
  the wood's direction together, so 16 materials and no more.

- Build settings, inline hints and wider instructions, the parts timed
  on one thread (the land's heights of a column, a chunk's octree, a
  chunk's mesh: 1.23, 1.25 and 2.83 ms as it is):
  - the processor's AVX2 allowed (`target-cpu` x86-64-v3 or native):
    1.23, 1.25, 2.82 ms. Nothing;
  - `#[inline]` and `#[inline(always)]` on the octree's small functions
    (`at`, `child`, `pack`, `unpack`): nothing; forced on the noise's
    (`hash3`, `fade`, `lerp`, `grad2`, `noise`): the heights 1.40 ms,
    slower;
  - `lto` fat or thin: nothing;
  - `codegen-units = 1`: a chunk's octree 0.89 ms, the rest the same.
    But a load is 5.5 to 5.7 s with it and 5.4 to 5.7 s without
    (alternating runs, four each), and building after a change takes
    7.8 s instead of 2.6 s. Not in the everyday build: it is the
    `perf` profile (see Testing).

- `#[optimize(speed)]` (Rust 1.101) on 18 of the functions the profiler
  names most: the program's 11.3 MB of code the same to the byte. It
  only undoes, for a function, a build made for size (`opt-level` s or
  z), and this one is made for speed.
- Another allocator, a wood loaded: jemalloc 12.96 and 13.32 s, mimalloc
  12.57 and 12.62, the system's 12.15.
- The compiler told what a run does (profile-guided optimisation): the
  same wood in 11.9 s for 13.0, where the `perf` profile gives 12.3. Not
  taken: a build in several steps, with a run of the game between them.

- The land's heights worked out on the graphics card (branch
  `perf/heights-from-the-graphics-card`, not merged): a compute
  shader for whole columns, 64 at a time, the sums of
  `terrain::height` written a second time. With each thread asking
  for its column and waiting, nothing: 3.94 s to load the start view
  either way, the wait in place of the work. Asked for ahead, when a
  column is queued: 3.86 to 3.89 s for 4.01 to 4.08 (alternating,
  three runs each), 59 s of the processors' time for 63. The threads
  are busy all through a load either way; the heights are not a large
  enough part of it, and 216 pixels of the picture came out more than
  8 levels off (the card does not round as the processor does). What
  a load is made of, by the profiler, with the heights gone: making
  the meshes simpler (meshopt) 38 %, the rest of the mesher 12 %,
  building the octrees 7 %. None of that is the graphics card's kind
  of work as it is written.

- A ray going on from the cube it was in at its last step, in place
  of going down the chunk's octree from the top at every step (branch
  `perf/rays-go-on-from-where-they-were`, not merged): the node come
  to at each level kept in a small array, and the next step begun at
  the smallest cube the two points share. The pictures the same to
  the pixel; the light pass 2.37 to 2.45 ms for 2.01 to 2.09 on the
  start view, and 9.92 to 10.46 ms for 8.31 to 8.74 in a wood of 100
  trees (A B B A, twice). Keeping the way costs the shader more than
  the few reads from the top it saves.

- Against the stutter of a run (6 m/s through a wood of 25 trees,
  where 547 to 605 frames were drawn in 10 s and 767 to 818 now),
  tried on top of what was kept (the meshes in slabs, the sends
  gathered, `mark` on bytes) and without a gain that showed over the
  difference between two runs: the threads that make the land at the
  lowest priority; 13 or 12 of them for 15; no more than 1, 2 or 4 MB
  of meshes sent a frame. The frames of 25 to 50 ms that are left
  have no one part that is long: sending, encoding and submitting
  each take 4 to 8 ms in one frame and 0.5 in the next for the same
  work, with all the processors busy.

- Towards meshes made on the graphics card, measured on the
  processor first (nothing of it kept in the code):
  - what there is to gain: with no mesh made at all the start view
    loads in 2.12 to 2.19 s for 4.52 to 4.63, and a wood of 25 trees
    in 5.2 to 5.8 s for 13.2 to 13.7 (alternating, the machine busy
    with something else that day), 32 s of the processors' time for
    68 and 71 for 129. The mesher is over half of a load;
  - the whole surface with only `joined` and no edge collapse: 24.5 M
    triangles for 10.4 M on the start view, 680 MB for 369, loaded in
    2.30 s for 4.00; in the wood 50.0 M for 25.9 M and loaded in
    12.0 s for 8.3, slower;
  - `joined` again with blocks of 4, 8, 16 and 32 cells in place of
    the edge collapse (vertices made one by blocks of the octree, the
    kind of simplifying a graphics card can do, each block by
    itself): 20.8 M triangles with its rule as it is, 16.7 M with the
    larger blocks allowed to be as far off a plane as the tolerance
    (and no fewer with the facing looser), loaded in 3.35 s; the
    picture 3165 pixels more than 8 levels off the edge collapse's
    and 191 more than 24. So 1.6 times the triangles of the edge
    collapse.

- The meshes made on the graphics card (mesher.rs, merged: it is how
  meshes are made; the processor's mesher it replaced is gone). What it
  is and what it costs:
  - the threads send a chunk's cells, three numbers each; a compute
    shader makes the surface nets, makes them simpler (in rounds:
    two neighbouring vertices that choose each other become one, if
    the one kept is near enough to the planes of both) and writes
    the mesh, 64 chunks at a time; only how
    many vertices and indices each has comes back;
  - the start view loads in 1.99 to 2.03 s for 4.0 to 4.1, a wood of
    25 trees in 4.8 to 4.9 s for 7.8 to 8.2; on a 60 m run through
    that wood at most 214 to 229 columns wait for 400, and a coarser
    chunk is seen in 49 to 54 frames for 131;
  - it costs triangles: 17.0 M for 10.4 M on the start view (514 MB
    for 369), 40.4 M for 25.9 M in the wood (1199 MB for 882); the
    mesh pass 1.42 ms for 0.48 on the start view and 3.7 ms for 2.1
    in the wood (A B B A, twice); and some 400 MB of the card for the
    mesher's own buffers;
  - against the processor's meshes, 3947 pixels of the start view
    more than 8 levels off and 224 more than 24.
  Tried on the way and dropped: with no joining undone, 13.9 M
  triangles and 1491 pixels more than 24 levels off; a bad triangle
  undoing all the joinings of its corners and not the last, 33.1 M;
  the surface allowed twice and four times as far off, 17.1 M and
  16.0 M of 19.5 M, with 361 and 1343 pixels more than 24 levels
  off; the facing left out of the rule, 19.4 M of 19.5 M: neither
  how far nor which way is what holds the triangles; 32 chunks a
  batch for 64, as many columns waiting as with the processor's
  meshes.
  The numbers above are of its first form, which joined by blocks of
  the octree. With the far rings let a cell off and the joining in
  rounds: 10.2 M triangles on the start view (366 MB, mesh pass 0.90
  ms), 26.7 M in the wood of 25 (899 MB, 2.8 ms), the loads as
  before (2.1 and 5.2 s), an oak from 3 m 2.99 M for 3.52 M.
  The vertices and triangles written in the order of the cells
  (each cell told how many those before it write, by sums over runs
  of 1024 cells) and not in the order the threads came to them: the
  same triangles, a mesh pass of 0.45 ms for 0.88 on the start view
  (0.49 with the processor's meshes) and 2.20 ms for 2.75 in the
  wood of 25 (A B B A), the loads and the run the same.
  Tried with the rounds and dropped:
  - the cost of a joining as the mean of the squares and not their
    sum, or its limit twice as far: 8 % fewer triangles on the oak
    and 4 % more on the start view;
  - 24 and 32 rounds for 16: the same triangles within 0.2 %, the
    wood's load 5.1 and 5.6 s for 4.9;
  - a bad triangle still undoing joinings when it is further than
    the tolerance from a corner it had: 11.8 M and 31.3 M triangles
    for 10.7 M and 26.5 M, the pictures no nearer the processor's;
  - with no joining undone at all the oak's ring of 2 cm cells has
    0.65 M triangles for 1.37 M: the triangles turned over were what
    was left to gain near a tree. They are not left in, for the dark
    specks they could make: a joining that would turn a triangle is
    refused before it is made (`refuse`), and the oak has 2.20 M
    triangles for 2.99 M, the start view 9.5 M for 10.2 M, the wood
    25.5 M for 26.7 M, the loads and the run the same;
  - the neighbour chosen by the cells' own numbers when two cost the
    same: each vertex chose the one before it and few chose each
    other (the oak's ring of 2 cm cells 2.5 M triangles for 1.6 M).

- On the card's mesher, for trees seen from near: bark vertices
  made one whichever way they face. The oak from 3 m has 3.53 M
  triangles for 3.52 M: nothing. (It has 1.29 M with the processor's
  meshes. What held them was the blocks: see the rounds above.)

- The surface of the rings finer than the foliage's cells (16 cm)
  made from the next ring's cells as those cells are, masses of
  foliage and all: 31.0 M triangles from the ground at 1920 x 1080
  for the 34.3 M of stopping at that ring, and holes in the ground
  round every bush and low bough. Those rings leave the foliage's
  masses out of their meshes, and a wider cell that a mass shares
  with the ground is the mass's: from 50 m straight up, 4903 pixels
  with nothing drawn on them for 53. (They are made from a coarser
  ring's cells since, written without the masses for them:
  `mesh::bare`.)
- For the same meshes, a column's top chunk taking the wider cells
  over it too, and its bottom one those under it, drawn from a
  little under the chunk: not needed. No wider cell was there in any
  view tried, and a column now has the chunks they would be in.
- The columns of the far rings not going through the boulders'
  squares (no boulder is as wide as a cell there, and there are many
  squares under such a column): with 15 rings a load of 9.0 to 9.5 s
  for 9.3 to 9.5 from 1500 m up, and 13.7 to 14.1 s for 14.0 to 14.2
  from the ground. Less than two loads differ by.

- The waiting columns made in the order of their distance counted in
  their own ring's chunks, a coarser one first of two as far (a
  coarse column under the camera before a fine one at its ring's
  edge): flying at 300 m/s the land was 7.0 to 7.1 rings too coarse
  at the worst of a frame, for 5.4 with the coarsest ring first and
  7.6 with the nearest column first; at 30 m/s 425 chunks a frame
  stood in for finer ones, for 102 to 112 and 354 to 364.

- A baked tree's grid unpacked chunk by chunk when a chunk of land wants
  it, the last twelve chunks kept by each thread: the start loaded in
  262 s for 6.5. A chunk of land with cells of 2.56 m has hundreds of
  trees in it, each a few cells of a chunk of 275 000 lattice points.
  Each grid is unpacked once, into the rows of points that are not air
  (`bake::Rows`): 8.1 s.
- The land of a column made again for the octree no surface is made
  from, after it was let go: 15 269 columns of land in a load for 8 943,
  and 10.0 s for 8.1. Then that octree written by itself with the
  chunk: 9.0 to 9.5 s, four runs, for 7.8 to 8.1 with both made from one
  writing of the land (`Column::written`).
- A baked tree's grids kept on disk as the land's chunks are, and their
  rows made when first wanted: of 58 s that the threads spent writing the
  voxels of a load, 6 went to that and 14 to waiting for it. The rows are
  baked (`bake::Rows`).
- The grids of baked trees from cells of 2 cm, not 4: 480 MB on disk for
  137, 8.9 to 9.4 s to load for 9.1 to 9.2. In a flight 9 m over the
  ground through the crowns of 81 trees in 200 m, at 8 m/s: 191 to 198
  columns of the finest ring waited for a frame, for 235 to 240, but 33.4
  to 33.8 ms a frame for 31.8 to 32.4.
- A baked tree's grids packed as an octree before they are compressed
  (a node two bytes, which of its children hold anything and which are
  solid; the values in the order of its points). All 1529 grids from
  cells of 4 cm, each compressed by itself, from bytes in memory to the
  rows the land reads, one thread:

  | kept as | alone | lz4 | zstd, level 3 |
  |---|---|---|---|
  | the rows as they are | 137 MB, 13 ms | 61 MB, 64 ms | 41 MB, 125 ms |
  | the rows made small | 87 MB, 15 ms | 35 MB, 65 ms | 25 MB, 85 ms |
  | an octree | 68 MB, 262 ms | 29 MB, 305 ms | 23 MB, 311 ms |

  (Made small: a byte for how many stretches a row has, no place in the
  values for a stretch, and the values' low bytes, high bytes and the
  two of the material each by themselves.) Were the octree made into
  rows in no time at all, it would save 2 MB and 31 ms of a whole load's
  work. So: the rows made small, once the grids are compressed. Read
  from the disk for the first time, 137 MB are 128 to 136 ms and 25 MB
  18 to 21 ms: compressed, they are there sooner.
- Baked trees meshed by the land's own mesher
  (`feat/trees-baked-by-the-lands-mesher`, not merged): the surface of
  level l from the cells of ring l + 2, with ring l's normals, as the
  land's own trees are. A full grown oak's wood and masses: 68 968
  triangles for 24 999 at cells of 2 cm, 19 828 for 21 358 at 4, 2190
  for 13 477 at 8, 5310 for 10 619 at 16, 1170 for 4878 at 32. The
  triangles drawn in winter, clear, from the ground: 3.15 M for 4.66 M,
  and a mesh pass of 0.76 ms for 1.23. But they are fewer because a ring
  leaves out wood thinner than three eighths of the cells its surface is
  from (`Skeleton::sticks`): bare trees lose their twigs from some 10 m
  and are dark stubs further off, as without baking.
- A baked tree's leaf cards kept once for all its levels, 16 bytes each,
  their corners made by the shader (each level has its own now, every
  card four corners of 20 bytes and six indices, and every card of a
  level is in the levels before it too). Made, measured, and not kept.
  On disk 282 MB for 860. On the graphics card 79 MB of trees' meshes
  for 257 to 260 after 200 m through the crowns at 8 m/s, but 43 MB of
  them are there from the start whatever is near: 52 MB for 33 at the
  foot of one oak. The mesh pass and the load were no shorter.
- The surface's meshes simplified further, to draw fewer triangles:
  half a cell off in the rings of 2 and 4 cm for a quarter, and two
  cells off from the ring of 8 cm out for one. The wood of 100 draws
  7.19 M and 7.08 M triangles for 7.43 M, the open hillside 2.05 M and
  1.99 M for 2.06 M, and no pass is shorter. In a wood three triangles
  in four were leaf cards; the surface is not where they are.
- A ray toward the sun going down to finer rings where it meets
  something far off (one, two or three rings finer than its distance
  gives, never finer than the foliage's 16 cm, and only where that
  ring is loaded): against the shade of fir crowns in blocks a metre
  across, on snow at sunrise. A wood of 400, light pass: 9.67 to
  10.17 ms one ring finer, 10.43 to 10.65 two, 10.65 to 10.70 three,
  for 7.76 to 7.89; and the blocks are still there, other blocks. They
  are not the far rings' cells: inside a crown the octree of any ring
  has whole cubes of many cells, and a sun near the horizon runs along
  their faces, all of a cube's length through foliage on one side of a
  face and none on the other. (Counting only the cells the crown's
  surface passes through took the blocks away, and most of a far
  crown's shade with them.)
- A leaf card as a shape of five corners drawn closely round its
  spray, in place of its square: an oak's spray covers 0.22 of the
  square and a fir's 0.17 (counted on 800 x 800 places), and the shape
  was 0.73 of it, three triangles for two. The mesh pass in the wood of
  100, three views: 2.37 ms for 2.24, 3.30 for 3.26, 3.97 for 4.05;
  8.03 M triangles drawn for 6.45 M and 1337 MB for 1166. It is not the
  pixels a card leaves out that the pass waits for. (Nor its triangles:
  halving them gave nothing. Fewer cards did, 0.5 ms for a quarter
  fewer.)
- The baked trees hidden by the last frame's grid alone (one round, as
  the chunks were then): at 30 m/s through the wood, flying forward at
  1280 x 720, two frames of 24 had trees missing, 555 and 237 pixels
  off by more than 24 levels where two runs of one build differ by 0 to
  46: the camera had flown through a leaf card, which had filled the
  last frame's grid near the camera. A second round tests the trees
  left out against this frame's grid (`Chooser::encode_late`).
- The mesh pass drawn with 4 samples a pixel (a prototype, `--samples
  4`): the places, the normals and the depth of four samples (232 MB at
  1920 x 1080, for 58), a leaf card drawn in the samples its leaves
  cover (the leaves' shape at each), and the light pass lighting each
  surface among a pixel's samples once, the pixel the mean. The edges of
  leaves, boughs and trunks were smooth with the frames not blended. In
  the wood at 1920 x 1080, a run each: mesh pass 9.41 ms for 3.20,
  light pass 17.50 for 8.85. Of that, the leaves' shape at four samples
  was 5.1 ms of the mesh pass (4.31 with each card's samples all
  covered), each surface lit 7.1 ms of the light pass (10.36 with the
  first sample alone lit), and the samples themselves 1.1 and 1.5 ms. A
  browser could not have had it either: WebGPU draws no Rgba32Float
  (the places) at more than one sample.

- The shade of far trees told how far off its foliage is and whether it
  is needles, where a ray ends with foliage still to be counted (it says
  neither): in five views it was hardly any pixel. Painted black, they
  were no more than two runs of one build differ by.

Weighed and not made:

- The rays finding a cube by going down one tree of pointers, in
  place of a table for each level. A ray goes on to a coarser level
  the further it has gone, wherever it is, so it asks for a cube of a
  given level at a place: the table answers in one read, a tree from
  the top in up to eleven. The tables are that tree's index, kept in
  step with what is loaded (`Streamer::grid`).
- Cubes drawn a cube or its eight with nothing behind: bright threads
  where two levels meet (see "What has been migrated").

- The fallen leaves' two loops made cheaper without changing a pixel
  (`leaf_carpet`): the single leaves are 1.2 ms of the light pass
  looking down at them (6.65 to 6.72 ms for 5.51 without, the wood of
  100 in November), and it is the asking of 27 leaves twice, three
  hashes each, not what is done with those found. Kept: a leaf too far
  to reach the place is left before its outline is worked out, and the
  part of the hash the nine squares share is worked out once: 6.64 to
  6.88 ms for 6.74 to 6.97. Dropped: the leaves that lie there kept in
  an array of 27 for the second loop, 8.86 to 8.95 ms. What is left is
  the loops themselves; fewer leaves asked would be another carpet.
- The woods of the land too far for trees told cell by cell by the
  land (a material of their own, and how much of the ground the crowns
  cover in the cell's second byte), for the shader to draw the crowns
  from: 45.1 M triangles for 36.0 M at 1920 x 1080 from 400 m up, and
  1225 MB on the graphics card for 1026. The mesher makes one vertex
  of two only where both are of one material and one second byte, and
  the forest's thickness is another value from one cell of 10 m to
  the next. In six steps of cover, and without the noises narrower
  than two cells, it was still 44.1 M. The ground there stays grass,
  and the shader asks the trees' own rule (`far_wood` in
  materials.wgsl): 36.0 M.
- What the land's own ground is made of (grass, rock, sand, snow) said
  by each cell, from the slope across the cell: the border of rock and
  grass came in blocks of a ring's cells, and was elsewhere in the
  next ring, so that it jumped where a ring handed over. Read by every
  ring from one grid of 5.12 m it still did: on three mountains from
  200 m up at 1280 x 720 with no plants, 321, 627 and 997 pixels more
  than 24 levels off between two pictures whose rings hand over 10 %
  apart. It is one material now (`terrain::LAND`), and what it shows
  is worked out for the pixel (`ground_kind` in materials.wgsl).
- For that, the land's heights worked out in the light pass for every
  pixel of ground, three times, to have its slope (the formula written
  a second time, in the shader): 3 to 4.6 ms more of light pass at
  1920 x 1080. The slope is kept in maps (`ground.rs`).
- The maps read between their four nearest cells: the border of rock
  and grass had a corner wherever it left a cell. They are read as a
  smooth surface through sixteen.
- Each map holding how level the land is across its own cells: the
  rock grew and shrank as one flew toward a mountain. Then the slope
  across one width in every map, and the maps read by an interpolating
  cubic: the border still moved, the slope crossing the rock's on a
  flank so slowly that a hundredth off moved it by tens of metres. The
  numbers are at the top of `ground.rs`; the maps hold how far a place
  is from the border.
- The slope across 10 m in every map, and a cell wider than that the
  mean of its squares of 10 m, each counted as rock or grass with a
  little between: 12334, 7847, 11440, 11553 and 231 pixels off when
  the maps are read as from 10 % further, for 14115, 9196, 13844, 12105
  and 291. And 4.2 M heights for the map of 41 m alone, 2.9 s of the
  thread.
- The land's noises taking their widths by shifts where they are
  powers of two, to make the maps cheaper: 567 ns a height for 697,
  19 % (all ten maps, one thread).
- The border of the rock three pixels wide, the rock going over into
  the grass: see `ground_kind`.
- In `far_wood`, the rule's noises asked only where their answer
  counts (the treeline's near the treeline, the species' bands near
  their heights, a grove's where its trees could stand): 4.33 to
  4.37 ms of light pass from 1500 m up for 4.27 to 4.29 with them all
  asked.

- For the plants that were in no mesh in the last two rings that
  drew them (a ring's surface is made from cells two rings coarser,
  whose own ring no longer draws the ferns, the bushes or the young
  trees), two ways before the one kept (`mesh::wooded`), at 1.5
  pixels a cell and 1920 x 1080:
  - Those rings' surface from cells with the plants in them, the
    next ring's or their own: 40.71 M triangles from the ground for
    23.36 M, 2218 MB on the graphics card for 1812, and a mesh pass
    of 2.71 ms for 2.37.
  - Every ring's own land holding its plants two rings further than
    it draws them: 23.61 M triangles and 1836 MB, but 228.9 M numbers
    in the rays' octrees for 224.7 M, and the rays went through
    plants that nothing drew: from 120 m up, the shadow of every bush
    between 82 and 329 m lay on the meadow as a dark smear with no
    bush.

- Shadows on built blocks (`smeared` in mesher.wgsl, `BURIED` in
  rays.wgsl), tried before what is kept:
  - a ray that starts in solid let out before it sets off, by looking
    up to six places along it, in place of a test in `trace`'s loop: the
    same picture, and a light pass of 6.47 ms both times at the start
    for 6.21 and 6.44, 5.64 and 5.80 for 5.31 and 5.44 in winter;
  - a triangle told to be smeared by how far a corner is from the side
    across from it: in a long narrow triangle that is little, and
    teeth a metre long were left under the overhangs. It goes by the
    length of each side.

- For the flicker of thin shadows with the sun's rays several pixels apart
  (a birch and a small tree as the camera moves, 1280 x 720, one ray in
  four; pixels a frame that come or go: the birch's lit side 15, the small
  tree's shadow 13):
  - the rays staggered in their squares, and no more: the shadow 3, but
    the birch 13, and 26 for 21 with one ray in nine;
  - with that, a ray of its own for a pixel that has none on its surface:
    the birch 11, and the light pass 1 to 3 ms longer at 1920 x 1080; for
    one that has fewer than three: 1.4 to 4.6 ms;
  - with that, the rays of the two frames before rather than of one (which
    is what was taken: 3 and 7): 2 and 6, for up to 0.8 ms more.
- For the patches of leaves that went brighter and darker at few rays
  toward the sun (what was taken: the rays by how near their leaves are;
  an oak at one in nine, standing, 1280 x 720: how far squares of 8 pixels
  go up and down, on average and the worst, 0.23 and 5.3 levels before,
  0.17 and 1.9 with it, 0.17 and 1.8 with a ray for every pixel):
  - the rays of the leaves begun from fixed points in the crown, 32 cm
    apart: 0.24 and 7.6, and with the rays by nearness too nothing more;
  - every pixel of a square having the ray in its turn, frame by frame
    (merged, and taken out with this): 0.23 and 5.3 for 0.20 and 2.6 with the same pixel
    each time, nothing either way with the rays by nearness, and no fewer
    holes in thin shadows;
  - near as 20 or 60 cm rather than 10: as calm standing; moving, 0.72 and
    0.88 levels from a frame to the next for 0.60.

# What has been migrated

Update this list with each piece.

- The land's height (Karst's `natural_height`): `terrain.rs`. Not yet: the
  house's plot, the rivers, the fine relief, the lakes' water.
- Rings, chunks and their hand-over: `rings.rs`. How far each ring
  reaches is asked for, ring by ring, as so many of its chunks from one
  side to the other (`--rings`); only the columns a ring reaches into
  are loaded. Any whole number will do, another for each ring, and
  nothing may count on one ring being as wide as another, on a width
  being a round number or on the finest ring being there at all (it may
  be 0 wide): ask `rings::reach` and `rings::wide`. What has to look the
  same on both sides of a hand-over goes by how far a place is between
  the two rings' ends (`crown_pixel` in mesh.wgsl), not by how wide a
  pixel is there: so do the woods drawn on the grass past the last ring
  of trees, which take over from that ring's trees' shade over the whole
  of it (`woods_share` in light.wgsl). The rings can change while the game runs (the player's
  detail slider: `Game::set_detail`, `Streamer::refit`), so nothing may
  work out a size from them once and keep it: how wide the windows are is
  sent to the shaders with each frame. What the rings still show stays
  where it is, and only what they lack is made. (At the start: 48 ms to
  change to the widest, then 16 s for its 43 000 chunks with the world on
  the screen, and one frame of 0.2 s as the octrees are moved; back to a
  narrower one it is all there within 0.3 s.) (They went by the picture's height, `--pixels-per-cell`,
  the same number of cells for every ring, and the baked trees were made
  for that number.)
- A chunk as an octree, with the surface in its cells: `octree.rs`. The
  land written into it: `land.rs`. Its mesh, made from the octrees:
  the cells in `mesh.rs`, the triangles on the graphics card
  (`mesher.rs`), where they are made simpler where the surface is flat
  or bends gently.
- A chunk made from the eight chunks of the ring before it, from their
  octrees alone: `octree::coarser`. Nothing uses it yet; it is how an
  edit will reach the coarser rings.
- Streaming, a column of chunks at a time, nearest the camera first, and
  a coarser chunk drawn in place of finer ones that have not arrived:
  `stream.rs`.
- Drawing: `gpu.rs`, its pipelines in `gpu/pipelines.rs`. The mesh pass (`shaders/mesh.wgsl`) draws what is
  seen in each pixel and traces nothing. The light pass
  (`shaders/light.wgsl`) traces: a ray a pixel toward the sun, through
  the rings' octrees; the sky's light is a plain tint, of the sky's colours.
- The voxel view (V, `--voxels`): the octrees themselves, a ray a pixel,
  each chunk in its colour: `shaders/voxels.wgsl`. What the passes share
  is in five files, each put before every such pass: what they are
  told and the octrees (`shaders/globals.wgsl`), the seasons
  (`seasons.wgsl`), the light and the air (`air.wgsl`), foliage and
  the leaves on a card (`leaves.wgsl`), the rays (`rays.wgsl`).
- A ray toward the sun for one pixel in four, or for as many as the
  player's slider says, from one in nine to every one (`SHADOWS` in
  `gpu.rs`, with what each costs; `--shadows`, kept in the save)
  (`shaders/first.wgsl`, a pass as many times less wide and less high,
  timed with the light pass); the
  light pass gives the pixels between the light of the nine traced ones
  around them, and of the nine of the frame before round where the same
  place was in its picture: what sun a place gets is the same in both, so
  they are read as this frame's are, by where they lie and which way they
  face, and nothing older is kept: no trail, no denoiser. Which pixel of
  a square has the ray goes by the square's place (`ray_pixel` in
  `globals.wgsl`), so that every row and column has its
  share: with the first pixel of each the rays were on every second row,
  and the shadow of a thin stem came and went as the camera moved.
  Leaves take the light of the rays' leaves by how near those are in the
  world (`LEAF_NEAR` in `light.wgsl`), not all alike: between an outer
  leaf and one deep in the crown, seen through a gap beside it, the light
  has nothing in common, and patches of leaves and ferns went brighter
  and darker even under a standing camera, as each frame's shift of a
  part of a pixel sent other rays through the gaps.
  Light pass 10.30 to 10.49 ms against 20.15 to 20.73 looking down a
  slope the sun grazes, 1.63 to 1.76 against 2.01 to 2.04 at the start,
  4.00 to 4.23 against 4.49 to 4.55 on the cluttered scene from above;
  pixels off by more than 24 levels from a ray for every pixel: 0, 2
  and 1. In the steps view such pixels are dark blue. `ultra` sends a
  ray for every pixel: to tell whether a fault of the shadows comes
  from this. The mean of the rays round a pixel is by a smooth curve: by
  straight lines from one to the next a shadow's slanting edge had
  teeth, and what crawls from frame to frame was the same either way.
- The falling rain and snow, from Karst (`shaders/fall.wgsl`): squares
  turned to the camera, drawn over a copy of the finished picture after
  the frames are blended, and only while any falls: none under a roof,
  fewer under foliage, by the map of what is overhead (below).
- Wet ground is darker and shines (the sky at a low angle, the sun's
  glint: the end of `shaders/light.wgsl`), where the rain gets to; and
  the snow that lies does not lie under a roof, and under foliage as
  little as a fifth of it. Both by the map of what is overhead.
- What is overhead is a map of the ground (`shaders/cover.wgsl`, read by
  `sheltered` in `shaders/light.wgsl`): for each column, how high the
  topmost solid thing stands and how much foliage is over it, a ray
  straight down for each. Two maps of 256 x 256 columns, of 32 cm out to
  41 m and of 1.28 m out to 164 m, of which 8 rows are made again each
  frame. A tree's wood is not cover, but for a trunk. (First the drops
  had a map of 64 x 64 columns made whole every frame it rained, the
  wetness a ray straight up for one pixel in four, and the snow lay under
  anything. In rain, nine trees in view: light pass 5.86 to 6.12 ms with
  the maps, 5.98 to 6.45 counting the passes that make them and the
  crowns', for 6.91 to 7.36 with the ray; display pass 0.15 ms for
  0.33 to 0.35.) Not seen under a roof: there is no house yet.
- The fallen leaves of autumn, from Karst (`leaf_carpet` in
  `shaders/materials.wgsl`, laid in `shaders/light.wgsl`; a leaf's
  outline and relief are the trees' own, `shaders/leaves.wgsl`): single
  leaves up close, a colour of their own far off, thick under the
  broadleaf crowns and a scattering in the open. Karst marked its meshes
  with where the crowns are; here it is a map of the ground 655 m each
  way round the camera, 1.28 m a column, five rays straight down for
  each, of which a band of 16 rows is made again each frame
  (`shaders/crowns.wgsl`). (First by rays from the ground for one pixel
  in four, every frame: light pass 6.99 to 7.15 ms in November, nine
  trees in view, for 6.46 to 6.56 with the map and 5.43 to 5.56 without
  the leaves. The map's own pass is outside that measure.)
- The sky's light under foliage is read from a map (`sky_light` in
  `shaders/light.wgsl`, filled by `shaders/crowns.wgsl` with the
  crowns'): how much foliage each column of 1.28 m holds, and how high
  it begins and ends, so that a place knows how much is over it at its
  own height. (It was three rays upward for one pixel in four, through
  cells of 1.28 m, which drew the cells on the ground as squares.
  Light pass, the wood of 100: 5.19 to 5.27 ms for 6.73 to 6.81 in
  July, 7.85 to 7.94 for 9.28 to 9.41 on December snow.)
- The sky, from Karst: the sun's course by the hour and the date, the
  moon as the light once the sun has set, its phases, the stars, the
  Milky Way and the shooting stars (`sky.rs`, tested there;
  `shaders/sky.wgsl`, with the noise of `clouds.rs`); the plain sky and
  the main light's colour are in `shaders/air.wgsl`, and light the
  ground. The clock in the top right corner, and while the mouse is free
  sliders at the bottom, the time of day and the date first
  (`sliders.rs`); `--hour`,
  `--month`, and `--ui` for a picture with them. Until a slider or
  `--hour` sets the hour the sun is where it was placed by hand, as
  before. Rays go to the sun or the moon only, and none where there is
  no light to bring (the moon down, a new moon). Light pass 1.58 to
  1.73 ms against 1.52 to 1.60 at the start, 10.40 to 10.70 against
  10.29 to 10.39 down a slope the sun grazes; 0.48 ms on a moonless
  night. Not yet: the exposure that follows
  the brightness of the view (a night is as dark as it is; the ground
  has the sky's light twelve times over at night, moon or no moon), the glow
  round bright things.
- The weather, from Karst: one number from clear to storm that wanders
  by the season or is held by its slider (`weather.rs`, whole, with its
  tests), and what follows from it. Drawn: the clouds (a march of 40
  steps through their layer, `clouds` in `shaders/sky.wgsl`), cirrus,
  the grey sky under a closed deck, the clouds' shadows on the ground
  (from their outlines seen from above: no ray), fog, mist and the
  blue of distance (`fogged`, `hazed` in `shaders/air.wgsl`), the
  sun's rays in the haze; on the ground the snow that lies, as a look
  (patches first, then all white; no depth), hoar frost and wet
  (`shaders/light.wgsl`). The clock says the temperature and the
  weather; two more sliders, the weather and the temperature at the
  lake; Y lets the weather go again; `--weather`, `--temp`, `--mist`,
  `--fog`, `--rays`. The clouds' steps are shifted by a number that is
  the same every frame for a pixel: nothing here blends frames, and two
  runs of a cloudy view give the same picture to the pixel. The billows
  are read from a level of the noise as coarse as the march's steps are
  long (`clouds::levels`): read at the finest, billows 50 m across were
  caught or missed by steps of a kilometre low over the horizon, each
  pixel by itself, and while the weather changed the clouds behind the
  far mountains flickered. Counted in the strip of the picture that
  holds them, colour values that change by more than 6 from one frame to
  the next, in the worst frame of 7 s after the slider is moved: 38
  against 659 (to 0.57), 173 against 759 (to 0.9), 70 against 662 (to
  0.2). The far clouds are softer for it. It costs 0.2 to 0.3 ms: 2.72
  to 2.98 ms against 2.36 to 2.80 under broken cloud. Light pass
  1.74 to 1.75 ms under a clear sky, 3.03 to 3.39 under broken cloud,
  2.09 to 2.14 at the start (where the weather now is what the season
  gives) against 1.62 to 1.75 before. Not yet: the rain and the snow
  that fall, the lightning, the lake's ice, the snow's depth, cover
  from the weather under a roof or a tree.
- Trees (`trees.rs`): a tree is a skeleton, straight parts each
  starting on the axis of the one it grows from, roots and trunk to
  twigs, with the wood's radius round each part and the masses of
  foliage the twigs carry. How it divides is the species': the oak is
  Karst's, grown backwards from the places on its dome where foliage
  should be (with more of them over the top, where Karst's was thin);
  the fir is a leader with limbs of each order set by a few numbers.
  Where wood divides, what leaves is about as thick, taken together,
  as what came (`SHARE`: Karst's limbs were nearly as thick as their
  trunk). Each ring writes the parts as thick as its cells, run into
  one another where they fork (`Stick::blend`): by a rounded hollow,
  not a crease. The roots are Karst's, ridges down the foot that run
  out along the ground.
  The foliage is a formula (`trees::Foliage`): each mass a soft ball,
  the balls added up, the surface where the sum passes a level, made
  uneven by a noise. For cells wider than 16 cm the balls are blurred
  to the cells, which is the same formula with other radii: nothing is
  sampled or averaged, and a tree far off costs its masses (an oak has
  some 150) for the lattice points they reach. The rings of 16 cm and
  finer read the formula from a grid of 16 cm, a byte a point, made
  when a tree first comes that near (2.4 MB an oak, 0.5 MB a fir), and
  so draw the same surface as one another. (First each ring had its
  own masses, and the hand-over showed; then the grid was averaged
  down, eight points into one, for the wide cells: the picture held,
  but every tree needed its grid, however far.) The outline, by a
  test: the sky an oak hides seen from the side is 190 m2 at 16 cm and
  finer, 189, 189, 200 and 223 m2 at 32, 64, 128 and 256 cm; a fir's
  80, then 84, 91, 108 and 151 (its tiers close up into a cone, and at
  256 cm it is a cell and a half wide). The direction of a part is
  kept in its wood's cells (the eight bits that were left in a cell).
  The foliage is solid green for now: what is finer than 16 cm is to
  be the leaves' own, not the voxels'. Trees are in the viewer only,
  not placed in the world: when they are, a grid is a tree's, so trees
  alike (species, seed, age) must share one.
  What a tree costs, alone on the viewer's floor, 1280 x 720: an oak
  from 30 m is 2.5 M numbers of octrees and 16 MB, loaded in 0.3 s;
  from 150 m 0.1 M and 1 MB, in 0.1 s; from 7 m, under its crown,
  42.2 M numbers (of the 96 M there is room for), 200 MB and 5.1 s. A
  fir from 6 m: 31.6 M, 175 MB, 2.9 s. Not right yet: a trunk goes
  from the picture where the cells are twice as wide as it (an oak's
  at 128 cm, some 500 m off), before its crown does; the last twigs
  are thin straight lines; a limb still leaves the top of the trunk
  with a shoulder.
- Leaves: what is finer than the foliage's 16 cm is leaf cards, set out
  and drawn as in Karst. Each leafy twig carries a row of cards along
  it with a side shoot at each, and each mass of foliage is filled by
  twigs too fine to be wood, fanning from a hub in three tiers, with
  cards along them and side shoots (`Skeleton::cards`: an oak's rise, a
  fir's lie flat). mesh.wgsl draws Karst's `shoot` on each (leaves left
  and right of the twig up its middle), or its fir spray; the fir's
  foliage is `terrain::NEEDLES`. The cards are the tree's, made once,
  and every ring to 16 cm draws some of the same ones (`Card::in_ring`:
  all at 4 cm and finer, half at 8 cm, a quarter at 16 cm, larger by as
  much). The mass is only the room they fill: it is not drawn near, it
  fades in as the cards dissolve by the size of a pixel (`LEAVES_GO`),
  only past where the ring of 16 cm takes a tree over from the ring of
  8 cm, which has none (`MASS_IN` in mesh.wgsl), and is
  whole (Karst's ragged outline, cut out of it, showed the sky here:
  back faces are not drawn) and lit as its leaves are, which face every
  way, not by the way it faces (`MASS_SUN` in leaves.wgsl), with their
  mean tint, and the rings finer than 16 cm make no
  triangles of it (`land::Column::draws_foliage`). To a ray toward the
  sun foliage is not a wall: the light gets through, less with depth
  (`through_leaves` in leaves.wgsl), so the leaves inside a mass are lit
  and the shade under a tree is soft. The seasons are Karst's: new
  leaves pale, each spray turning in its own time, sprays falling one by
  one and the mass a cube of 32 cm at a time (`leaf_gone`; to the
  rays it is thinner all over, `leaf_left`). No wind yet. Not right yet, and not measured in
  the A B B A order: the cost. One run each, alone in the viewer: an oak
  from 9 m, mesh pass 0.53 ms and light pass 4.40 ms; a fir from 7 m,
  mesh pass 3.58 ms and light pass 8.69 ms (its many cards, and rays
  that cross foliage cell by cell in the fine rings). In every ring
  foliage gives way within two cells of wood (land.rs): taken as one
  solid with it, a limb had no surface inside a mass and stopped short
  there wherever the mass is not drawn (near, or bare in winter). It
  leaves a hollow in a far mass along the limb, seen as a small dark
  dimple where the limb comes near the mass's surface. And a ring
  writes wood down to three eighths of its cell, at three quarters of
  a cell thick (`Skeleton::wood`): thinner, a stick was meshed in
  pieces, and a bare crown lost its twigs ring by ring. An oak's limbs divide by their
  sections, a little over (`SHARE` 0.44: at 0.5 a divided limb looked
  starved), and leave the trunk one after another up its
  upper half, the highest-reaching being the trunk going on; the wood
  is conserved there too (the trunk's section above a limb is what the
  limb left of it), and a limb divides before the nearest place it must
  reach. Only the trunk bears several limbs: any other wood gives off
  one side branch at a time and goes on toward the larger share of its
  twigs, the thinnest twigs are bent too (two parts), and a limb's
  end always forks once more, into two twigs that thin to their tips,
  one of which gives off a third one time in two (small twigs left its
  end all together, every way: aerials, in a bare crown; then one at a
  time along its side, and it ended blunt). Each leaf card knows the part of the skeleton it grows on
  (`Card::part`), for the wind and for cut limbs.
- The shade of foliage is drawn with its leaves (`leaf_shade` in
  light.wgsl). The sun's ray says how much foliage it came through,
  from how far, and whether it was needles (first.wgsl keeps the three
  beside the light); the light pass takes the foliage as layers, one
  every 30 cm, and draws each layer's sprays with the leaf cards' own
  functions (`shoot`, `fir_spray`, now in leaves.wgsl) over the plane
  that faces the sun, with clumps half a metre wide. Under thin foliage
  single sprays show, under a deep crown a mottled shade with the
  boughs' shadows in it, as dark as 0.04 of the sun. (It was one grey,
  never under 0.15, beside the black of a bough's.) The sprays fade
  where a leaf is under a pixel and, in part, far under the foliage.
  Light pass on three views of the oak, four runs each, A B B A: 2.91
  to 2.93 ms before and 3.10 to 3.18 after; 2.50 to 2.56 and 2.61 to
  2.77; 2.32 to 2.41 and 2.50 to 2.54. With a layer every 17.5 cm the
  whole shade was as dark as the boughs' and they did not show.
- A column is given every stick that reaches it with its swelling at a
  joint (`Stick::blend`) and two cells more, not only by its plain
  thickness (land.rs): left out of the column next to it, a bough was
  torn from its trunk along the chunks' sides, with holes in both.
- A chunk a tree's box takes in and that holds only air is known at
  once, before its lattice, its materials and its octree are made
  (`Column::voxels`): a column makes every chunk from the ground to
  the crown's top, most of them air. And the wood's distances are
  worked out by blocks of 8 points, only near wood and only for the
  sticks that count there (`wood`). The oak loads in 1.2 s for 2.3 s
  from 16 m bare, 1.4 for 2.5 in leaf, 5.4 for 7.7 from 1.6 m; the tall
  oak in 2.8 s for 4.5 from 7 m, the fir in 2.4 for 2.9 (two runs each,
  alternated). The oak's pictures are the same to the pixel without
  the blending of frames; the fir's differ by as much as two runs of
  one build do (some 70 pixels).
- The levels are one tree: a cube of a level is cut into the eight
  of the level before, and a cube is drawn whole or as all its eight,
  once all eight are there (`Streamer::mark`). A level loads all eight
  of each cube of the next that it reaches into (`rings::cube_off`).
  No place is drawn twice: the pixel-by-pixel hand-over between two
  levels is gone from mesh.wgsl, and so is the rule for a coarser
  chunk standing in for finer ones. Where the eight of a cut cube lie
  beside a coarser cube the two meshes do not end on the same points,
  and the sky showed through as bright threads across the ground and
  the trunks: there the cut cube itself is drawn behind its eight,
  two of its cells further along the line of sight. With that, among
  25 trees 6.42 M triangles are drawn from the start for 7.30 M
  (5.20 M without what is drawn behind), and on bare land 2.76 M for
  2.82 M. More is loaded: 9 549 chunks for 8 149 among the trees, in
  7.4 to 7.6 s for 6.7, 882 MB on the card for 816; on bare land
  4 987 for 4 367, 3.94 s for 3.45, 369 MB for 330. Walking 40 m out
  and back: on bare land 714 and 824 frames for 621 and 699; among
  25 trees 362 and 568 for 365 and 528, but a cube is drawn where
  finer ones should be in 64 frames of the way out for 11 (all eight
  must have come, where each column was shown as it came). What a
  level changes into is no longer mixed in over a distance: it
  changes a cube at a time, where its cells are two pixels wide. Not
  looked at in motion. The rays are as they were: they find a cube
  through a table for each level, which is the tree's index (see
  "Tried and dropped").
- The streamer works from a cache of cubes (`Cache` in stream.rs): a
  cube is a chunk of one level, and all that is worked out of it is
  kept there, its octree, its mesh and its octree as the rays have
  it. What the streamer wants it takes from the cache, which makes
  what it has not. Leaving a cube behind only takes it off the
  graphics card: walking back, it is sent again and nothing is made.
  When the cache holds more than its room (`--cache`, MB; 1000) the
  cubes past what their level shows are forgotten, the furthest first,
  then those shown that nothing is about to read (`idle` in stream.rs):
  what is shown is on the graphics card, and only what is made next to a
  cube, or in a finer ring over it, reads it again. What is about to be
  read stays, and may be more than the room. With rings 40 wide,
  flying 120 m out and back at 6 m/s, the program takes 3.3 GB at most
  for 4.9 when those shown were all kept (1.5 to 1.8 GB in the cache
  for 3.5 to 3.9), and loading there and cutting trees 4.2 GB for 6.2,
  as fast; on the flight the longest frame 38 and 41 ms for 38 and 35, and no
  coarser chunk seen in place of finer ones either way. The pictures are the same to the pixel (the start
  view, 25 trees, frames not blended). Walking 40 m at 6 m/s and back
  the same way (`--run 6 --metres 40 --back`): on bare land 12 chunks
  made of 5 464 asked for on the way back, for 5 577 of 5 577 on the
  way out; among 25 trees 116 of 20 833, 470 frames on the way back
  for 350 on the way out, the longest 26 ms for 40, a coarser chunk
  seen in place of finer ones in no frame for 9. It costs memory: the
  program took 2.93 GB at most on that walk among trees, for 1.39 GB
  on the way out alone without the cache, and 1.58 GB on bare land;
  the cache held 1 794 MB and 896 MB. Every mesh on the graphics
  card is also in the cache. This is the first step toward one world
  octree in place of the rings: selecting cubes through one tree, the
  rays on it, a compact form for what is kept and edits are still to
  do.
- A chunk no ring shows any more stays on the graphics card, mesh and
  octree (`parked` in stream.rs), and is taken back from there when it
  is wanted again: nothing is sent. Parked chunks may take 1000 MB
  (`--parked`); over that, or when the octrees' room runs out, the
  furthest from the camera are let go. On the way back of the 40 m
  walk among 25 trees, 124 chunks were sent to the graphics card and
  20 767 found still on it (bare land: 26 and 5 454), in 526 frames
  for 470 without, 13 columns waiting at most for 123; 454 MB were
  parked at the far end. Sending had taken 0.23 s of that way back.
- What is on the graphics card is not in main memory too: a chunk's
  mesh and its octree for the rays are handed to the card and let go
  (`Streamer::pump`); the cache keeps the chunk's octree, from which
  they can be made again. (One that comes too late to be wanted goes
  back to its cube until it is.) On the 40 m walk out and back the
  program takes 1.48 GB at most among 25 trees for 2.95 GB, and
  0.84 GB on bare land for 1.57; the cache holds 821 MB and 474 MB
  for 1 795 and 897. A chunk the card has let go is meshed again
  when it is wanted: with 100 MB of parked chunks in place of 1000,
  18 707 chunks were meshed again on the way back among the trees,
  in 397 frames for 528, and a coarser chunk was seen in no frame.
  Not made: reading a mesh back from the card when it lets it go.
- Of a column, a ring loads only the chunks it can show: those within
  its reach of the camera over and under as well as across, a ball
  of chunks and not a column to the top of what stands in it
  (`rings::band`, stream.rs). A column's chunks are written when
  first wanted, and as the camera moves a column is given those that
  have come within reach and loses those that have left. Where a ring
  has no chunk the rays go on in the next, as where it is not loaded.
  The pictures are the same to the pixel (the start view, 25 and 100
  trees round it, five views of one tree, frames not blended).
  Walking 40 m at 6 m/s among 25 trees, a coarser chunk was seen in
  place of finer ones in 11 frames for 91, the longest frame 42 ms
  for 80, 150 columns waiting at most for 445; the finest ring had
  made 25 675 chunks, 4 708 with anything in them, in 63 s of the
  threads' time. Loads: 25 trees 7.03 s for 7.89 (817 MB on the card
  for 925), 100 trees 9.56 for 10.14 (1420 MB for 1554), the oak from
  7 m 0.69 for 1.01 (42 MB for 63), from 1.6 m 1.26 for 1.70 (58 for
  90), a crown from under it 0.87 for 1.45, the start view the same.
  Tried first: the same heights for every column of a ring, as far
  over and under the camera as the ring reaches (a drum, not a ball):
  51 frames for 91, 10 412 chunks loaded for 13 063, where the ball
  has 8 298. The program's own memory is 1.39 GB at most on that walk
  for 1.19: a column more than three chunks high keeps its land, to
  write its other chunks later. Not tried: flying up and down, which
  no test does.
- The chunks are drawn the nearest first (`Renderer::render`): what
  is behind something already drawn is thrown out by its depth before
  its pixels are worked out. They were drawn in no order. The mesh
  pass with 100 trees round the start is 3.85 ms for 6.8 (eight runs,
  A B B A), with 25 trees 2.77 for 4.2, a crown seen from under it
  0.67 for 0.98, the fir 0.57 for 0.62, the oak from 7 m 0.23 for
  0.27, the start view the same (0.51 and 0.50). With frames not
  blended, 5 pixels of the wood of 25 differ, none by more than 8
  levels: two surfaces at one depth, and which is drawn first.
  (With frames blended two runs of one build differ by more: some
  2400 pixels by more than 8 levels and none by more than 24, with
  the order the chunks arrived in while loading.)
- Occlusion culling, Karst's as it was (occlusion.rs): a chunk whose
  box is wholly behind what an earlier frame saw is not drawn.
  `--no-occlusion` leaves it out. It hides little: with 100 trees
  round the start 260 to 280 chunks of 3810 and 1.0 M triangles of
  14.9 M, a crown being full of holes that show what is far; on the
  start view 10 to 19 chunks of 1389. With frames not blended the
  pictures are the same but for 7 pixels of the wood and 1 of the
  start view, none by more than 8 levels. The grid it uses is a frame
  or two old: flying forward through the wood at 30 m/s, two frames of
  24 had the ground and trunks behind missing, 1535 and 374 pixels off
  by more than 24 levels from the same flight with none hidden, where
  two runs differ by 0 to 46 (the camera had flown through a leaf card,
  which had filled the grid). So the chunks it hides are tested again on
  the graphics card against this frame's grid once it is made
  (`DepthReduce::again`): those not hidden are given their instance
  and drawn after the rest, with the trees drawn late (below). Then 4
  and 28 pixels. It costs the mesh pass 0.00 to 0.06 ms at 1920 x 1080
  (four runs each, A B B A twice, six views).
- The baked trees hidden behind nearer things, on the graphics card,
  in two rounds (choose.rs, `Chooser::encode_late`): a tree that the
  last frame's grid hides is left out of the mesh pass; the grid is
  made again of what this frame has drawn, the trees left out are
  tested against it, and those it does not hide are drawn in a second,
  short mesh pass. What is seen in a frame is never left out for what
  was in the last. `--no-occlusion` leaves it out too. At 1920 x 1080,
  four runs each, A B B A twice, the mesh pass (now with the grid in
  it, 0.10 ms) for the one with the grid after it: the start 3.10 to
  3.14 ms for 3.56 to 3.59, the wood 3.17 to 3.20 for 3.64 to 3.70,
  winter 1.43 to 1.45 for 1.60 to 1.63, autumn the same (7.10 to 7.24,
  7.06 to 7.24); with nothing to hide, the tower 1.67 to 1.71 for 1.53
  to 1.57 and from 300 m up 1.33 to 1.36 for 1.14 to 1.22. In the
  wood 3346 trees of 4396 are left out, and 3.24 M triangles drawn for
  5.42. The pictures are as far apart as two runs of either, standing
  and flying, and with each of `--without`'s ways.
- Which pixels send their own ray toward the sun (light.wgsl): a
  pixel takes the light of those of the nine rays round it that are
  of its own surface, if three at least are and they agree; a leaf
  takes what the leaves near it get (below). All nine had to be of its
  surface and agree, and in a wood, where every other pixel is an
  outline or a leaf, nearly every pixel sent its own: 12.7 of the
  pass's 17.8 ms with 100 trees. They agree, too, when none gets more
  than the least that foliage leaves (`LEAF_LEAST`): a ray stopped by
  a bough behind deep foliage beside one that got through, 0 and
  0.04. And a ray that has crossed 17 m of foliage ends as one that
  got through (`LEAVES_DEEP`, 30 m before, and stopped): past that
  the light left is the least whatever follows. The light pass with
  100 trees is 8.1 ms for 17.8; step by step, 13.1 with the leaves'
  rule, 10.6 with the least light's, 10.0 with the 17 m, 8.1 with
  three of nine. The start view 1.99 ms for 2.33; six views of one
  tree 2.59 for 2.99, 1.44 for 1.49, 2.39 for 3.17, 2.66 for 3.41,
  3.34 for 3.53 and 2.10 for 3.52 (four runs each, A B B A). The
  pictures: 3 pixels of the start view more than 24 levels off, 0 to
  87 of five views of a tree and 484 of a crown seen from under it,
  whose leaves are lit a little more evenly; none of the wood's. Of
  the 8.1 ms left with 100 trees, about 4 are the rays of one pixel in
  four, 3 the pixels' own and 1.6 the foliage of a ray's first 10 m
  (each left out in turn). Not looked at in motion.
- A wood to try loading on: `--forest N` plants N trees round the
  start, one to a square of `--spacing` metres (8 if not said), of six
  trees grown once (`trees::plant`). A column holds every tree that
  reaches it. It is not how trees will be placed. The start view in
  July, one run each:

  | trees | cells at most | load | triangles | on the card | mesh pass | light pass |
  |---|---|---|---|---|---|---|
  | 0 | 2 pixels | 3.29 s | 9.5 M | 334 MB | 0.48 ms | 2.9 ms |
  | 25 | 2 pixels | 7.68 s | 27.3 M | 926 MB | 3.96 ms | 16.9 ms |
  | 100 | 2 pixels | 9.82 s | 47.6 M | 1555 MB | 6.05 ms | 18.0 ms |
  | 100 | 3 pixels | 6.60 s | 31.6 M | 1016 MB | 4.95 ms | 18.7 ms |
  | 100 | 4 pixels | 5.04 s | 24.7 M | 785 MB | 4.56 ms | 19.0 ms |
  | 25 | 4 pixels | 3.67 s | 13.7 M | 454 MB | | 17.1 ms |
  | 0 | 4 pixels | 1.18 s | 3.1 M | 111 MB | | 2.7 ms |

  (`--pixels-per-cell`, which `--rings` replaced, was how wide a ring's cells are where it hands over: with
  4 every ring is seen half as far and its window is 16 chunks wide
  for 24.) The light pass is what a wood costs most, and wider cells
  do nothing for it: see the entry above for what was done about it
  since this table was made.
- The graphics card has an octree's cells as one number each, not
  three: the plane nearest to the cell's eight corners, with its
  material (`Tree::for_rays` in octree.rs, made by the threads that
  make the meshes; `plane` in rays.wgsl). The program keeps the
  corners: the mesh is made from them. The idea is hy3d's, a surface
  kept as where it is and how it faces. The start view's octrees are
  27.1 M numbers on the card for 67.9 M, and it takes 334 MB for 505;
  the oak from 1.6 m 90 MB for 149, from 7 m 63 for 99. A ray is
  tested where it comes into a cell and where it leaves, the distance
  to a plane going straight between the two, in place of four places
  between eight corners: the light pass is 2.25 ms for 2.36 on the
  start view (eight runs, A B B A), 2.97 for 3.23, 2.35 for 2.55,
  3.10 for 3.45 and 1.46 for 1.59 on four views of trees (four runs
  each). The start view loads in 3.31 s for 3.25. The pictures: 1
  pixel of the start view more than 24 levels off, 1 to 76 of the
  four views; the 76 are the shadow of a far bough, thinner than the
  cells it is read from, which is a little fuller and darker. Not
  looked at in motion.
- A foliage mass is written only into the rings whose cells are as
  wide as its own, 16 cm, or wider (`Column::voxels`). It has nothing
  finer in it, and written into the finer rings for the sun's rays it
  was most of what a tree's octrees held: 49.4 M numbers for 14.5 M,
  the oak from 7 m. A ray toward the sun from a finer ring reads the
  foliage of its first 10 m from the 16 cm ring (`leaves_near` in
  rays.wgsl, called by `sun_ray` for the rays nothing stopped), and
  counts it itself from where it has gone on to that ring. The oak
  loads in 1.60 s for 2.64 from 1.6 m (149 MB on the card for 325),
  0.94 for 1.80 from 7 m (99 MB for 245), 0.27 for 0.47 from 16 m
  (32 MB for 73); the fir in 0.31 for 0.40 from 12 m (58 MB for 96).
  The pictures: 0 to 6 pixels of five views of the oak more than 24
  levels off, 152 of the fir's, where a dark stepped patch on the
  ground is gone. The light pass, A B B A twice: 3.38 ms before and
  3.78 after, 2.95 and 3.22, 3.70 and 3.97, 2.32 and 2.66 on four
  views of the oak in leaf, the same in autumn from above (2.48 and
  2.40), the fir 3.93 and 3.51; the start view, where no tree stands,
  2.25 and 2.37. An octree's first number says in its top bit whether
  it holds foliage, so that `leaves_near` goes by a chunk that has
  none in one step: without it the start view was 2.58 ms. Not looked
  at in motion, nor while the finer rings load.
- Where the start view's triangles and meshing time are, ring by
  ring: each ring makes 3 to 4 M triangles whole; the five finest are
  left with 0.3 to 0.6 M each and the five coarsest, the mountains,
  with 1.9 to 2.6 M each: 11.7 M of 15.5 M, and 15 s of the 24 s of
  the threads' time the library takes. So every ring but the finest
  has a looser tolerance, a quarter of a cell, which is a quarter to
  half a pixel there (`mesh::TOLERANCE_COARSER`, with its numbers).
  The bare oak from 16 m has 0.67 M triangles for 0.89 M, its twigs
  whole. Not looked at in motion.
- The mesher joins the vertices of each block of 2 x 2 x 2 cells into
  one where they are one smooth sheet, before the library makes the
  mesh simpler (`mesh::joined`): the library's time goes by the
  triangles it is given. The start view loads in 3.86 s for 4.7 with
  15.5 M triangles for 16.3 M; the oak in 2.72 s for 3.01 from 1.6 m,
  1.83 for 2.04 from 7 m, 0.48 for 0.52 from 16 m; the fir in 0.78 for
  0.96. What was tried round it, and why a joined block must not take
  a triangle off the corners it had, is in its comment. Not looked at
  in motion.
- Load times of a tree with the timer put right (see "Measurements
  that misled"; the times in the notes below it are 0.7 s too long,
  on both sides): the oak from 1.6 m 4.28 s, from 7 m 2.73 s, from
  16 m 0.67 s, the fir from 7 m 1.2 s. Before any of the loading work
  they were 7.2, 5.2, 1.8 and 2.2 s.
- What a chunk's writing waits for is memory, not arithmetic: each
  chunk filled and read some 3.6 MB of arrays of its own, on 15
  threads that share 8 MB of cache. The wood's distances, 2.2 MB of
  them, are kept only for the blocks of 8 points near wood (`wood`):
  the oak loads in 3.5 s for 4.15 from 1.6 m, 2.3 for 2.75 from 7 m,
  0.56 for 0.68 from 16 m, the fir in 1.02 for 1.18 (two runs each,
  A B B A), the same pictures. A share in the profile says where the
  processor is, not what a change there will give: the same code
  with less memory under it is what gave.
- After it, a chunk's lattice written once, not cleared and then
  written, and no array of materials for a chunk of land alone: 3.40 s
  for 3.47 from 1.6 m, 2.25 for 2.29 from 7 m, nothing elsewhere nor on
  the plain land (0.31 s, 324 chunks). Kept, for it is no longer.
- The octree's cells and cubes are classed by rows of the lattice
  (`octree::build_with`), not one at a time through closures: 0.1 s
  off the oak's load from 1.6 m and from 7 m, the same octrees.
- Inside a mass of foliage, the grid's cells that are a ring's cell
  deep at every corner are written a row at a time without being
  interpolated (`Foliage::near`), and distances are rounded without
  the system library's `round`: the oak loads in 4.9 to 5.0 s for 5.5
  from 1.6 m and 3.6 for 3.8 from 7 m; nothing from 16 m (1.4 s) nor
  for the fir (2.3 s). Where the oak's load goes after that, from the
  profiler, from 1.6 m: writing a chunk's lattice some 45 %, the
  library's simplifying of the meshes 17 %, the octree 12 %, the
  surface taken from the octree 2 %.
- A stick's distance counts as far out of it as the joins near it
  swell (`known` in land.rs: 1.25 of the largest `blend` near). It was
  dropped two cells out, which cut the hollow of a join off there: a
  cliff where a root leaves the trunk, in terraces the size of the
  cells from 1.6 m, and in a different place in each ring, a stipple of
  the two where they hand over. The oak loads in 7.9 to 8.4 s from 7.2
  to 7.5 s (four runs each, alternated); the fir the same, 2.9 s.
  `a_join_of_wood_has_no_cliff` holds it.
- A second oak, `Species::TallOak` (" TALL OAK" in the viewer, `--tree
  "tall oak"`): the first way an oak was grown here, by the orders of
  limb that grow the fir (`Growing::limb`): a trunk that goes on to the
  top with boughs all the way up it. Its many small masses cost more
  near: one run from 8 m, loaded in 9.9 s, light pass 7.41 ms. Its
  limbs are a fixed share of the wood they leave, not yet by their
  sections as the other oak's.
- Near foliage (as it was before the leaf cards, which changed it: see Leaves): the rings with cells finer than the foliage's 16 cm
  do not draw it (`mesh::cells`), since there is nothing finer in it:
  the ring of 16 cm does, as near as the camera (mesh.wgsl), and what
  the finer rings hold of it in their octrees is for the rays. Two
  things go with it. Near the wood the ring of 16 cm writes too (two of
  its cells from it), the finer rings draw their own foliage after all
  (`land::Column::draws_foliage`): that ring's wood is left out near
  the camera, and its foliage had a hole round each limb wider than
  the limb, the sky through it. And where a finer ring does not draw
  its foliage it writes it 8 cm thinner, so that its twigs end inside
  the foliage that is drawn. An oak from 7 m, under its crown, alone in
  the viewer: 1.25 M triangles for 5.43 M, 252 MB for 353, loaded in
  4.9 to 5.0 s for 6.9 to 7.0; the mesh pass 0.17 to 0.18 ms for 0.33
  to 0.39, the light pass 1.14 to 1.27 ms for 1.38 to 1.63 (A B B A,
  four runs each). A fir from 6 m: 1.44 M for 2.85 M, 158 MB for 200,
  2.5 to 2.6 s for 3.2 to 3.5. The foliage's outline near the camera is
  that of the 16 cm mesh: in a picture from 9 m, 1 008 pixels of
  921 600 are more than 32 levels from the one before, along outlines
  and shadows' edges. (All of this measured on the oak as it was then,
  denser.) Not settled: the octrees. The finer rings still hold the
  foliage's surface cell by cell.
- Bark (`bark` in `shaders/materials.wgsl`): Karst's oak, streaks of
  colour and the ridges and furrows of a third detail texture
  (`detail::fibre`, 34 cm a repeat across and 272 along), with a second,
  finer reading of it (9 and 54 cm) for cells of 1 cm. Karst's furrows
  ran up whatever the limb: here they run the way the part does. The
  byte of that way goes from the wood's cell to the vertex (four more
  bytes a vertex, three of them free) and to the light pass after the
  point of the cell's width in `place`. What it costs the game, where
  there is no tree yet: 657 MB on the graphics card for 622, the mesh
  pass 0.71 to 0.73 ms for 0.64 to 0.66 (A B B A, four runs each), the
  light pass the same (2.18 to 2.23 ms both), the picture the same to
  the pixel; the program starts 0.12 s later (the texture). Not right
  yet: where one part of a limb ends and the next begins the pattern
  has a seam, since it is laid from the place in the world turned to
  the part's way, and a part's way is all a cell knows of it. To have
  none, a pixel must know its part (where it starts and ends), not
  only its way: with the skeleton on the graphics card, which the wind
  will want too.
- The frames blended into one another (`shaders/taa.wgsl`, from
  Karst): each frame is drawn a part of a pixel aside and blended into
  what the frames before made of the same spot of the world, found from
  where the mesh pass says the pixel's surface is (the sky: by its
  direction). The last picture is read with a sharp filter, kept within
  1.25 deviations of the pixel's neighbours while the camera moves and
  within their range while it stands. Not while the world loads, nor in
  the voxel and steps views. T or `--no-taa` shows each frame as it is
  drawn. Walking 3.5 cm a frame toward far mountains, pixels of them
  changing by more than 8 levels from one frame to the next: 24 against
  192; by more than 24: 0.8 against 26.4. A headless picture is now the
  mean of its 90 frames: pass `--no-taa` to compare with older ones.
  A piece of a tree on its way down is looked for in the last picture
  where it then was (`Frame::from_before` in gpu.rs, told by piece), and
  so are last frame's sun rays on it: it was taken as standing, and a
  falling crown was a smear. Whatever moves is to be told so. The clouds
  are not yet, and are held by the range alone. The picture kept tells
  which piece each pixel showed (its w), and what a piece has gone from
  begins anew: a bough left a row of itself on the wood behind it. Near
  a falling piece of a tree the frames are blended as when the camera
  moves, whether it does or not (`by_moving` in `shaders/taa.wgsl`):
  blended as under a standing camera, the crown left a trail of itself.
- Cutting trees, from Karst's `felled.rs` and `fall.rs`: a hole that
  cuts through a tree's wood (a section all dug, by its middle and
  rings of points round it) leaves pieces that no longer hold to the
  ground through the parts they grow from. One under 3 kg fades where
  it is, over 0.8 s from when the land has let go of it (`Fading`); the
  others fall, as one rigid body each (Rapier): the parts as capsules
  (cylinders where shorter than thick), the foliage as weight. They
  fall on the ground as it was made, on the trunks and boughs round
  them as thick as the weight coming down needs, on what stands of the
  tree and on pieces that lie there. A piece that stands on its sawn end
  is pushed over, as Karst's. While it falls it is drawn from meshes made
  as a baked tree's (`bake::meshes_of`), turned by its pose, at the
  level its distance asks for, and is in no octree: the rays go
  through its triangles (`movers.rs`: its wood, and its masses of foliage,
  which dim the sun and the sky by how far a ray goes inside them). The
  light pass takes 10.2 to 10.3 ms while an oak falls in three pieces, for
  9.0 to 9.1. At rest the land has it where it lies (`felled::lying`).
  Otherwise than in Karst: it is drawn wherever it goes, not by the
  chunks of the rings that had it (one that went past them was not
  drawn); the ground is made again round the pieces as they go (one
  that rolled out of it fell through the world: a tree cut on a slope
  was gone after 41 m); it is slowed hard once its crown has struck the
  ground (it tumbled down a slope of 25 degrees and was still going
  after 20 s). It leaves the land with the hole that cut it, in the
  same frame that its meshes are first drawn (`Streamer::hold`): 1.4 s
  after the click for the oak of seed 1, of which the land's 9822
  chunks made again were most. Fewer are made again since: only those
  in the rings' reach, at the heights its wood and leaves are at, and
  in the two finest rings only written over (`Column::written_over`).
  A hole in the oak at x 16216 m, z -218 m is shown after 1.35 s for
  2.50 s (rings 22 chunks wide, 2568 chunks for 6060), and 1.58 s for
  3.16 s (32 wide, 4225 for 7292). A piece keeps the shape the holes
  left it, falling and at rest (`Skeleton::cuts`, `bake::carved`: its
  sawn part is a surface made from the distances, as the land's, the
  rest of it tubes): it was drawn whole, with a round end like a dome,
  until the land made it at rest. A hole is made in the trees that lay
  there when it was dug, not in one that falls there after
  (`Column::fallen`): the trunk came to rest with the holes that had cut
  it bitten into it again, in two parts. And what is left of a tree
  keeps the girth it had: its roots are laid on the ground by it, and
  moved when the trunk was gone, with white dots of sky where the chunks
  made again met the others. The chunks round a hole are made before all
  the others and shown as soon as they have come (`Streamer::first`):
  the rest of the tree is drawn from meshes of its own meanwhile, and a
  piece that has come away only inside the box of those chunks
  (`fs_loose` in `shaders/mesh.wgsl`). What is clicked before they have
  come waits for them, and is then made together (`Game::click`: made
  at once, each had the same chunks made anew, and none was shown while
  one went on clicking). An oak in a thick wood (x 16217 m, z -41 m),
  the first hole: shown after 0.28 to 0.34 s for 1.16 to 1.25 s (rings
  22 chunks wide), and 0.27 to 0.35 s for 1.61 to 1.63 s (32 wide). Nine
  holes, three to a second: the first after 0.27 to 0.35 s and none
  after more than 1.41 s, for all at once after 3.8 to 4.7 s; 32 wide,
  1.73 s at the most for 4.9 to 5.3 s. The whole tree is there no sooner
  than before, and a piece starts to fall only then: 1.1 s after the
  cut at 22 wide, later while one goes on clicking. `fall.rs`,
  `felled.rs`. A piece that lies
  has no roots: it is cut again like a tree (`felled::dig`), and lies
  there because of what is under it. The pieces lying near a hole, or
  near what it cut away, are in the same world as what falls, asleep,
  and the land goes on showing them; one that is moved by more than
  10 cm leaves it and falls (`Falling::watch`). So a trunk goes down
  when the bough it lay on is cut, and a tree that hung in another
  when that one is. A hole in the ground under a piece does not move
  it: the ground they fall on is the land as it was made. What is cut
  is kept in the save, by place, as numbers (`felled::to_bytes`: 390
  bytes for an oak in two pieces), and one that was falling falls again.
  What a piece looks like is made when it is asked for, one of each at
  a time, and without its leaf cards but for the columns that draw
  them: with a copy for each column that asked, 300 cut trees took
  more than 10 GB and the system ended the program; now 3.7 GB, for 2.6 to
  3.5 with none, and a load of 20 s for 10 to 11 (all 300 within 76 m).
  The look of its bark and leaves is laid from where each place was as
  the tree grew (`frame_of` in globals.wgsl), on its way down and where
  it lies: from the world, it slid over the wood as it moved. Its cells
  say whose they are in their material's byte (`terrain::framed`), one
  of 14 numbers shared out so that two pieces whose boxes meet differ;
  a piece that has left lets its own go to the next that needs one.
  Where none is free it is laid from the world, and the way its bark
  runs, kept as it grew, is turned as it lies (in land.rs, and
  `axis_turned` in mesh.wgsl). Past the 128 pieces nearest it is wrong.
  What lies, and what still stands of a cut tree, is drawn from meshes
  baked of it as the baked trees' are, made on two threads once nothing
  has been cut for 2 s, and kept in the save: `lumber.rs`. The land has
  it for the rays alone then (`Column::apart`). A piece that comes to
  rest is drawn from the meshes it fell with. A hole in one gives it
  back to the land, as a hole in a baked tree does. What was cut of its
  wood is made simpler (`bake::carved`): of an old oak's trunk with a
  hole through it, 3462 triangles for 194 032 in cells of 2 cm, no
  further off than 2 mm, in 2.0 s on a thread. They are drawn before the
  trees: after them, a view from in a crown that lay there was 1 ms
  slower. With 40 trees felled within 20 m (102 things, rings 22 wide),
  against the land drawing them: 9177 to 10466 chunks for 11865 to
  15618, 2.79 to 3.06 M triangles of land for 4.66 to 5.91, the load
  9.9 to 11.6 s for 10.9 to 12.9, and in three views the mesh pass 3.96,
  3.67 and 4.51 ms for 5.16, 3.73 and 4.90. The graphics card holds 80
  to 95 MB of their meshes and 78 to 140 MB less of the land. The save
  is 39 MB for 0.2.
  What is laid on a piece by where it is (its bark, the leaves' shadows,
  the patches of snow) is laid by where that was as the tree grew
  (`as_grown`), or it slides over it as it falls.
  Not yet: a tree that was only notched is the land's own, and a piece
  that fades casts no shadow.
- The seasons, from Karst, as far as there is anything for them to
  change: the grass's colour (straw from autumn, fresh green in spring:
  `season_grass` in `shaders/seasons.wgsl`), with the sun's course and
  strength above. The snow is the land's own, high up, all year. Not
  yet: what belongs to the blades of grass, the flowers, the trees and
  their fallen leaves.
- The steps view (R, `--steps`): each pixel in the colour of how many
  steps its ray toward the sun took (blue under 64, green under 128,
  yellow under 256, orange above, red when it ran out of them at 512),
  darker where the ray was stopped, grey where the ground faces away
  and no ray is sent: in `shaders/light.wgsl`. Look at it before
  believing a light pass is slow for no reason.
- The title screen: `title.rs`. Its pages, its buttons, the settings and
  the bar that says how much is loaded are a list of marks, rectangles
  and lettering, worked out there for the window's size and drawn one
  over the other by `shaders/blit.wgsl`; the mouse is asked of the same
  places. Something new on it is a mark or a button there, and nothing in
  the shader. What the settings are at is kept in the save, through a new
  game too (`store::setting`); `--rings` and `--shadows` go over it.
- The sliders, the game's, the viewer's and the settings': `sliders.rs`,
  marks like the title screen's. A slider says in words what it goes
  between, and its ticks are where those words change and not the same
  way apart: sunrise and sunset of the day, the first days of the
  seasons, where the sky has another word for itself. They are worked
  out from what the world itself goes by (`sky::day`, `weather::FAIR` and
  on): never written a second time. At 1920 x 1080 the display pass is
  0.32 ms with them for 0.25 when the shader drew them, while the mouse
  is free.
- The readout and the clock: their texts in `hud.rs`, drawn
  by `shaders/blit.wgsl` too. `--overlay` and `--ui` put them in a
  picture, `--page` and `--loading F` the title screen.
- The camera, walking and flying: `game.rs`. The window, the keys and the
  mouse: `window.rs`.
- The sun's shadow, soft: `light.wgsl`, `trace` in `rays.wgsl`. One
  ray toward the sun's middle; in each cell it crosses that the surface
  passes through, how far it is from the surface as a share of the way
  gone, which is how wide a cone about it stays clear. The sun is 0.53
  degrees wide; a ray may go under a surface by less than the cone's
  radius, so that both halves of a shadow's edge are soft. Nothing is
  random: no denoising. Against 64 rays spread over the sun (low sun,
  cluttered scene from above), a pixel is 0.11 levels off on average
  (the hard shadow 0.27), and 142 pixels are off by more than 24 (3669).
  The light pass: 1.73 to 1.89 ms against 1.70 to 1.81 on bare land,
  4.97 to 5.12 against 4.70 to 4.77 under a low sun, 3.73 to 3.82
  against 3.21 to 3.31 on the cluttered scene from above.
  A solid cell holds no distance: a ray that comes into one straight
  from a cell the surface passes through, still within the cone's
  radius of the surface, is taken to go on sinking as it was. Stopped
  there, it cut the soft edge into teeth as large as the cells (abrupt
  steps where 64 rays have none, in three views from eye height under a
  high sun: 223, 60 and 57 without, 29, 0 and 2 with). That costs the
  light pass 0.1 to 0.3 ms (2.01 to 2.06 against 1.91 to 1.93 at the
  start).
- The land's textures (Karst's `detail.rs`, and of its `materials.wgsl`
  and `composite.wgsl` what the land's four grounds use): `detail.rs`,
  `shaders/materials.wgsl`. Worked out for each pixel in the light pass,
  from where it is in the world: the colour of grass, limestone (beds,
  partings, joints, lichen, moss), sand and snow; small relief that
  tilts the normal; and detail read from two small 3D textures. Nothing
  of it is stored or traced. The light pass with it: 1.89 to 1.90 ms
  against 1.73 to 1.86 at the start, 3.80 to 3.81 against 3.51 to 3.52
  looking down at the grass, 5.20 to 5.25 against 5.06 to 5.07 under a
  low sun. Not yet: the blades of grass and the flowers,
  the wet shore, the sun's highlight and how polished a ground is, the
  third texture (fibre: bark and planks, with the trees).
- What the land's own ground shows, rock where it is steep, snow
  high up, sand by the water and grass elsewhere: `ground.rs` and
  `ground_kind` in `shaders/materials.wgsl`. One material in the
  octrees, and worked out for each pixel from maps of how far each
  place is from the rock's border. The four grounds as materials of their own are what is
  built, what a hole lays bare, and the viewer's textures.
- Walking, with gravity, jumping and collision against the octrees:
  `walk.rs`. Not yet: swimming, the ice.

Not yet: light that bounces and its denoising, trees
and foliage, water, weather, edits.
