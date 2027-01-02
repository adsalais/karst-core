# Working in this repository

karst-core is Karst (`../karst`) written again from an empty project. Karst stays
beside it, as the source to take from and the picture to compare with.

This file holds rules, not a history: what was made, and what each thing
measured, is in the commit messages. Keep it short.

## Where things are

- `src/world/`: the land, the octrees it is written into, the rings round the
  camera and the loading of them.
- `src/world/atlas.rs`: the land of a generated world, read from its store on the
  disk, and what the ground is there (`Atlas::ground`: bare rock, fallen stones or a sandy coast, hollow or crest, near water). Bare rock cannot be worked out from slopes as wider
  cells have gentler ones. `rock_share` in `materials.wgsl` then breaks that share into rock and
  ground by noises, so that as much rock is seen from any distance: keep that when noises change. Only worlds of format 1 have their mountains made taller (`tall`). `src/bin/karst-world.rs` is the game in such a world: no trees
  or built. world-builder, which must be beside this folder, makes the worlds and
  holds the store's crate. Shaders tell the two games apart by `GENERATED`: what one
  does not need goes behind it, or the other pays for it.
- `src/world/water.rs`: the lakes and the sea of a generated world, as flat pieces round the
  camera. The land has their beds: the shore is where the two meet, so never write water into
  the octrees. `sea_seen.wgsl` finds the pixels that see some, `light.wgsl` lights the bed as
  water lets it be seen, `water.wgsl` draws the surface over that: the land mirrored by a ray, the
  ripples, and the look from under water (`Globals.dived`). How clear it is comes from the
  world's `mud`. Ripples smaller than a pixel are left out, or they flicker. Holes near a shore fill, and
  further off those joined to them under the water's level (`flooded`): nothing flows, and a
  lake never sinks. The store tells of water only some way past the shore: where it stops, `held` in `atlas.rs` keeps the ground over it, or the water ends in the air
  along the straight edges of the cells. `spots`, which stones are laid by, does the same.
- `src/gpu/ocean.rs`, `src/sky/sea.rs` and `src/world/shore.rs`: the waves of the sea and the lakes. The weather makes the wind (`Sea`), and wind, swell and season
  the spectrum: waves of the wind after Horvath 2015, and a swell that is higher in winter. `ocean.wgsl` turns it into three squares of waves (1109, 151 and 17 m wide,
  an inverse Fourier transform each) on the graphics card; a test reads them back and compares their height to the spectrum. A tempest has waves of 11 m.
  `shore.rs` tells how open each place is to wind and swell, how deep it is and how long a wave takes from there to the shore. `sea.wgsl` holds the waves back
  by that (`sea_weights`): fjords and small lakes stay calm. Breakers (`surf_at`) follow that time, so their crests bend round capes; they fall where they are
  0.78 times as high as the water is deep, then run up the beach.
  Foam is kept in two maps round the camera and fades. It must fade sooner than the next breaker comes, or the surf is one white sheet. One net of cells alone
  looks like a giraffe: `foam_looks` has three, torn by noises, in rafts. What the waves mirror far off lies high in the sky, or clouds look like flat islands.
  All waves take 0.3 to 1 ms. The game asks for the height at the eye (`feel`), a few frames late, for swimming.
- `src/world/coast.rs`: beaches and dunes of flat coasts. All of it goes by how far the sea is, from the finest tiles alone, whatever the ring. Sand needs an open sea
  within 6 km and shallow water, so fjords have none, nor have mangroves, swamps and ice. The map of the ground tells it in the lower half of the
  channel of fallen stones (`Coast::shows`). No slope there is steeper than sand lies: a test looks.
- `src/world/rivers.rs`: the rivers of a generated world. World-builder has carved their beds into the 41 m ground and tells
  where they run, how wide, how high and how fast, every 4 m. `world-store` opens that into cells of 2.5 to 10 m (wider from afar)
  when a tile is read. `Rivers::shape` cuts bed, banks and bars into the ground from these cells, the same in every
  ring: it only means over the cells round a place, so there are no hatches. `Rivers::mesh` draws the water as pieces of the
  same cells, and no river ends where cells get too wide for it: it thins out by `share`.
  `river_seen.wgsl`: the patterns lie in the time the water takes to a place, less the clock, so foam goes as fast as the water.
  Far off a river is drawn a little higher and nearer than it is, and ends at its own shore, or rings of wide cells hide it in dashes.
  Before any ray, `land_from` asks the map of the highest land round the camera (`Climate::peaks`, third layer of the map of the sky) whether there is land to be met
  that way at all, and a look that leaves the picture upwards through the sky meets none. Where the water mirrors less than `PLAIN` the sky does. Together: 3 ms for 10 on
  the sea, with the same picture. Rough and far water shows clouds by their outlines alone (`clouds_mirrored`).
  What water mirrors is looked for in the picture first (`seen_mirrored`), and a ray goes through the octrees only from where that does not know, in wider
  cells: rays for all of it took 2 to 7 ms. No random start for each pixel there, or there are dots.
  Foam is one from near and far: `foam_of` in `river_seen.wgsl` and `torrent.wgsl` share the patterns of `flow_patterns.wgsl`, and running water has at least the foam the river has laid. Change them together.
  `ragged` leaves the water clear between its white places: with foam all over, near water looked like stirred paint. Its pictures are carried by the water of a metre round them (`foam_near`), for the same reason.
  Within some 40 m of the eye the water of torrents really runs: `src/gpu/torrent.rs` and `torrent.wgsl` keep a square of 512 by 512 cells of 16 cm, moved with the
  eye by whole cells. Each step (1/120 s, 4 a frame at most) lets the water run over the bed that rays find in the octrees (`look_down`, 32 rows a frame), so it
  goes round stones, piles up before them, leaves an eddy behind, and follows what was dug. It is drawn back to the river that the store tells of, or it would run dry.
  Foam is made where water is pressed, sheared or falls, and is carried along. `vs_uneven` raises the surface by it. Nothing is made without such a river near.
  A direction along a river becomes one in the world by `downstream` (`globals.wgsl`) alone: with its sign wrong, all water ran uphill and falls were lit from inside.
  Falls are marched as a soft volume in 7 steps (`Fallen`, `strands_at` in `river_seen.wgsl`), not painted on the wall: ledges, and plumes with a round head and a tail from a
  picture (`plumes` in `torrent.rs`). Where a fall has a gap it fades out and is never discarded, or the blending of frames breaks it into dots and lines. What is behind it is no river bed.
  The simulation takes 0.2 to 0.6 ms, told within "the water seen".
  WGSL: no entry point may call another, and `from` is a reserved word; the driver only says "parsing error". Names must differ in all files that are put together.
  Water mirrors less the more it is ruffled (`RUFFLED` in `globals.wgsl`): by its speed and width, in patches, by gusts on lakes, and more where it is muddy.
  It then takes a smeared reading of the picture, and the sky instead of a ray. The time of the water's surface is told apart from the light pass.
  Water flows for the eye only: digging does not turn a river. `--dry` leaves the rivers out. Worlds before format 6 have none.
  Behind falls and all steep water the rock lies back, more in wide cells (`behind` in `shape`): it came through the water, and the fall seemed to vanish into it.
  A fall is a round body (`round_of` in `river_seen.wgsl`): its sides bend back into the rock and are ragged, or it was a flat slab with a thin line on either side.
  The river's surface tells four things in one number (`river_packed`, `river_told` in `globals.wgsl`): air, ruffled, falls, covers. Rock behind a fall is wet and dark.
  Where a river nears the sea or a lake it becomes it (`sea`): bed, colour and waves go over into those of the lake, and marsh
  lies along its sides. Where the sea's own water is there already (`Still::much`), the river lies a hand over it, goes over into it pixel by pixel and then sinks (`BECOMES`), and there are no waves
  until it has (`Rivers::ends`). Both must be lit the same way there (`as_sea` in `water.wgsl`): dark shapes with sharp edges in a bay come from that.
  Large rivers have islands (`Cell::isle`): their shores count in `off` like the banks, and the ground stands over the water there.
  Bars and the rise of the bed near a shore go by metres in wide rivers, not by their width. A wide river is ended by the ground, a small one by its own shore (`told_by_ground`).
  `bend` puts gravel bars inside the bends and steep banks outside, `braid` parts the water into threads (`threads`).
- `src/world/pools.rs`: the small still waters, pools and old bends of rivers. Each is a thing of its own with a fixed outline and a level
  surface under the lowest place of its rim. As a noise in the ground, they grew and shrank as one came nearer.
  Marshes also stand under a film of water between their tufts (`film` in `grounds.wgsl`): only a look, without depth, where the cover has mud and dark earth. Pools alone left them lawns.
  In a swamp (`drowned`) the film joins into open water with rafts of green on it, round mounds that `isles` in `detail.rs` raises: no large pools there, as their rims showed in it.
  It lies on level ground only, in some parts of a marsh and hardly between them, brown rather than black: black and even, a marsh seen from above was a leopard's skin. Plants go by how wet it
  is: beds of reeds, sedge, then moss. By a lake the ground comes down to the water by mounds and pools (`drowned` in `detail.rs`), and leaves float on its shallows (`water.wgsl`).
  Old bends of rivers (`BENDS` in `pools.rs`) lie only beside a river that runs, and few: all over a plain they looked stamped, and so did the strips of old beds, which are gone.
- Making land stays on the processor. A second graphics card did it faster, but players may have none, and on the card that draws it took a fifth of the frames.
  `LAND=folder/tiles cargo test --release land_speed -- --ignored --nocapture` measures it on one thread and prints a fingerprint of the land: it must not change.
  `cargo build --profile player` gives the fastest game (6% less time to make land, over 2 minutes to build). `.cargo/config.toml` sets the oldest processor that will do.
- Land is made in this order (`Queue` in `src/world/stream/threads.rs`): coarse rings first, what is in sight before what is not, and what will soon be left behind last.
- The mesher (`src/gpu/mesher.rs`) makes one batch a frame, so what it holds (`SLOTS`) bounds how fast land can appear. Look at what waits there before making the threads faster.
- `src/world/detail.rs`: the relief of a generated world finer than its tiles (41 m):
  gullies, ledges, mounds, cracks, pillars on walls, and outcrops where hills are steep, by the kind of rock. Worked out from the place alone and
  kept nowhere. No sine or other function of the system there: they differ between
  computers, and every player must get the same land. `--flat` leaves it out.
  Rock too steep for soil is always bare (`detail::sheer`), whatever the tiles say.
  A ring may hand over less than one of its cells to the next, on walls too (a test).
  The outcrops are also in `Atlas::ground`, so the maps that colour rock have them; where cells
  are too wide for them these hold `detail::outcrops`, which must stay their mean (a test).
  What only some rocks and climates have is in `Near::own`: lava columns, hollows and cracks in
  limestone, shells of granite, lobes and rings of frost, ridges cut by the wind, low dunes. The
  wind blows one way all over the world: a direction that turned with the place, however
  little, drew them as endless stripes. So do lines of equal height, or of one noise: each step
  must have its own place and die out. Blocks with all their cracks open look like the skin
  of a giraffe: half are closed, and they bend.
- Dunes (`dune` in `detail.rs`): a slow rise to a sharp crest, then sand that slides and runs out into a hollow. Their two sides have one colour, only the light differs. A lee side
  that was one plane down to a crease had the same light all over, and looked like a painted ribbon. Crests wind because the noise that shifts them changes fast across the wind and
  slowly along it. Whatever stops the small dunes on a large one must do so over many metres: within a few it left a cliff, which the shaders draw as rock. `bared`: no rock nor
  scree shows in a sand sea.
  None stand in the valley of a river with water (`Way::river`, from `Rivers::valley`): it cut steep white walls through them.
- The octree keeps distances of up to one cell, so on steep ground some corners are cut off at 1. `Cell::slope` puts them where the others say they are. With them as they are, all steep
  ground had uneven normals: a grain on the lee sides of dunes under a low sun, which looked like a fault of the texture or of the shadows.
- No stones, gravel nor marram on dunes (`duned` in `detail.rs`), and no fallen leaves in a generated world, which has no trees yet.
- In deserts, sandstone walls stand in round columns (`flutes`), and most rock is red or orange.
- White water that falls takes in light from its spray even in the shadow of its wall (`foam_lit`), or sheer parts were flat grey ribbons.
  What only a biome has is its `habit`, one number for each shape, blended across borders like the rock: pools, creeks, old river
  beds, tussocks, frost cells, termites' hills, gullies of badlands, crevasses, salt ridges, broken lava (`Near::lived`). A new one
  must pass the test over all habits: little handed over from ring to ring.
  A sum of waves may be more than 1: cut off there, crests got a low wall that ran up the hills as a dark line.
- `src/world/strata.rs`: the piles of beds that rocks lie in. The relief (`strata::step`: hard beds stand out as steps) and
  the colours (`strata` in the shaders) read the same pile, so a step has its bed's colour. Never give one of them beds of its own.
  Beds come in packets, massive ones and thinly bedded ones, and faults (`FAULTS`) throw them by some metres. `pile_lies` in `grounds.wgsl` must find
  the same as `strata::lies`. Soft beds are hollowed out from under hard ones in the octree itself (`strata::hollowed`, `Beds`), so walls have real roofs, up to
  2.3 m deep. How deep must change slowly from place to place, or thin posts are left under the roof; and never under a level top, or that hangs in the air.
- `src/world/crags.rs`: plugs, towers, fins and needles on mountains, each a heap of blocks cut by planes along the cracks of the country. `style` gives each
  rock its own shape. They stand on slopes and crests in some countries, never in the bed of a river. Look only at those that reach a place (`Crags::round`): going
  through all of them, a mountain took 30 s to load, not 10. `detail::fractured` parts their faces, and all walls, into blocks.
  Planes alone were boxes. `Crag::broken` parts them into columns that each stand as high as their middle, some fallen, more on one side than the next, and
  most on crests, where crags are also smaller (wind and frost). Their rubble must run out softly, or it ends in a ridge or a line.
  On hills they are low and in small groups (`hill`): the user found a lone tower on a meadow odd.
- Rock must not repeat over a massif: colours, stains, pale scars and how much the beds show change over 3 to 400 m (`skinned` and `rock_ground` in `grounds.wgsl`).
  Use `wide_noise` there, which goes to its mean before it is thinner than a few pixels.
- `Frozen` in `src/world/atlas.rs` tells how ice looks. Its middle is nearly level; it is torn along its sides, on steep slopes and before the water it ends
  in (`stirs`), into low lumps or broad domes, never spikes. Tall blades only stand at a front (`fronts`), which is sheer with a crumbled foot. Ice floats in water
  within 1.3 km of a glacier. The user chose photos for this, in `../images/glacier`.
  A face shows its years as level lines (`ice_years`), and columns only in parts, some aslant: upright all over, it was a curtain. Its top is smooth with few thin cracks
  (`G_ICE`), so any crease of the relief shows there: `blades` rounds them on calm ice.
- The fourth value of the ground map holds both how near water is (up to a half) and how much is ice (from there on). On ice the second is rubble and the third
  how much it is a tongue without snow. The biome does not tell where ice lies: its borders are frayed.
- What `coast.rs` adds must fade to nothing before `END`, or it stops there as a wall, or a line of colour, along the whole coast.
- `coast::bends` keeps shores from running straight. `PACE` in `src/sky/sea.rs` is how fast all waves go.
- `src/gpu/grounds.rs` makes the 17 pictures that all grounds of a generated world are laid out of (rock, scree, soil,
  turf, sand...), each a tile that repeats, the first time the game starts (kept in `~/.cache/karst-core`; no files of its own). `src/shaders/grounds.wgsl` lays them, each at two or three sizes at once,
  so there is as much to see at any distance; the higher ground covers the lower one. `src/world/covers.rs` tells what grows
  on each biome and in which colours: the grass to come should take them from there.
  `covers::bloom` holds the flowers of each biome. Snow that does not lie everywhere lies in drifts. All covers of a place are scaled
  to add up to one: where the main one falls to nothing, the least of the others is all there is (brown discs on snowy domes).
  They have shadows of their own (`relief_lit`): from each place the way to the sun is looked along over the picture's relief. It needs `deep` of
  `grounds.rs` in `DEEP`, and only follows the ground that a place has most of. Water, plants and far land have none.
  Do not shift the place seen with the eye (parallax): tried twice, 60 and 8 cm deep. It slides over the ground at each step, is wavy where two
  grounds meet and ends in a line that walks along with the player. Never end an effect at a fixed distance while it is strong.
  A picture seen larger than drawn fades (cracks were like worms), and so does one of which a dozen lie side by side (the land
  looked woven from the air). For the same reason none may have stains wider than an eighth of it (`even_out`).
- `src/world/rocks.rs`: how each rock looks (`LOOKS`, 32 at most) by climate and country, and what
  the climate leaves on it: varnish, streaks, lichen, moss. The shaders get these tables from
  `pipelines.rs`, so change them here only.
- `src/world/stones.rs`: the stones of a generated world, cut by planes. `rock_face` in
  `materials.wgsl` gives each kind of rock its look. Balls pressed flat are not wanted as stones.
  Stones obey gravity: they lie at the foot of steep bare faces (`Spot::foot`), the large ones
  too, and none stay on steep ground: large blocks under 20 degrees, small stones under 33. Each rests on the lowest ground under it.
  Boulders also lie in rapids. Only the points near a stone's surface are worked out (`Stone::told`): with all of its box, a torrent took 13 s to load, not 9.
- `src/app/menu.rs`: the menu of `karst-world`, before any world is open: it asks for
  a world or a seed. `src/app/making.rs` has world-builder make one, as programs of
  their own, and reads how far they are. They are looked for beside the game, then
  in `../world-builder/target/release`: build them there first.
- `src/app/opening.rs`: opens a world on a thread of its own. The thread of the window must
  never be kept for long, or the system calls the program dead. The menu stays all the while, first
  drawn by its own canvas, then by the game (`Game::cover`), with one bar for all.
- `look_in_space` in `materials.wgsl`: the look of each ground of the old game, and of wood. Read "A ground looks the same
  in every ring" below before changing it.
- `src/gpu/compiled.rs`: keeps the compiled shaders in `~/.cache/karst-core`, as compiling them
  takes 13 s. The driver's own cache takes no more once it is full (1 GB with Nvidia).
- `src/app/map.rs`: the map of a generated world, for that menu and, over the game
  (Esc then MAP, or M), to go where one clicks on it, or to a wonder by its name. `--page map` pictures it.
- `src/trees/`: how trees grow, stand, are baked, are cut and fall.
- `src/gpu/`: the graphics card: meshes, textures, what is hidden, the passes.
- `src/shaders/`: the passes themselves.
- `src/sky/`: the sun, the moon, the stars and the weather.
  `climate.rs` tells what weather each place of a generated world is made for, from its latitude, biomes and mountains (wet to windward, dry behind), evened out over
  kilometres. Seasons go by the latitude alone (`strength`): in the north warmth, snow, length of the day, plants; none of it in the south, where only the rains come and go.
  The shaders have the same by the place, not the camera (`seasons_at`, `season_of` in `seasons.wgsl`, `in_season` and the snow in `grounds.wgsl`, ice on lakes in `water.wgsl`).
  `weather.rs` works out one number for any place and time (`sky_over`: fronts, afternoon storms, blizzards, dust), and each frame some rows of a map of 64 cells of 2.6 km each way
  round the camera, that the shaders read (`sky_at`). So a storm stands where it is, seen from afar too. Tests hold how often it rains in each climate, and that nothing changes at a line.
  A fourth layer of that map holds fog in banks (`bank_at`; how much of it each biome has by day and by night is `banks` in `climate.rs`). `through_banks` in `sky.wgsl` walks
  through it: thin over marshes, thick along the slopes of cloud forests and on the coast of a fog desert. It gathers at dusk and goes in the morning. `--mist 0` takes it away.
  Most land has a veil at the most, gone soon after sunrise; true fog is the habit of a few biomes, and comes elsewhere on about one day in twenty or less (`rare`). It hides by the square of
  how much there is. The user found it everywhere before: look at ordinary land at 6:30 and 9:30 after any change.
  It has its season (`fog_season`): late autumn in the north, the rains in the south, summer on dry coasts. And its weather (`fog_weather`): most in a clear calm night after rain, none in a storm.
- Fresh lava is dark whatever rock lies under it (`fresh` in `grounds.wgsl`), and young volcanoes have one look (`rocks::FRESH`). Its relief is `heaps` in `detail.rs`: tongues of four sizes, one
  over the other, the long ones with a channel between banks (`tongues`), blisters that split and a few holes (`swollen`). Its skin is ropy and a little glassy (`Ropes`), or clinker, brown with rust.
  Fronts drawn along the zero of a noise lay on it like worms. Each place looks at nine tongues of each size, so they are kept from one place to the next (`Round`): without that lava loaded
  a fifth slower. So a tongue may only depend on its own middle, not on the place that asks.
  The air itself goes by the climate (`milky`): pale over warm wet land, deep blue and sandy low down in deserts, clear in hard frost.
  Also there: northern lights north of about 55 degrees, rainbows where rain is seen opposite the sun, rings round the sun in ice cloud and frost, fireflies on warm evenings (in `fall.wgsl`).
  Volcanoes that the world's sheet tells of smoke (`through_smoke`), and the one with `fire` 1 has lava in its crater (`lava_light` in `light.wgsl`). Only the three nearest are told.
- Clouds (`sky.wgsl`): their outlines are three readings of one noise, turned and of sizes that share no measure (`OUTLINES`), or rows of the same cloud showed from above. Each cloud has a
  top of its own (`cloud_column`), and light by how far under that top a place is: by its height in the layer, all were flat from above. When the readings change,
  `clouds_cover_what_they_should` says how to set the level.
  One more call of `plain_sky` in `clouds` made the whole light pass a third slower on an integrated AMD chip, as it ran out of registers: time each change there.
- `src/store/`: what is kept on the disk.
- `src/ui/`: what is written over the picture.
- `src/app/`: the game, the viewer, the window, and pictures without one.

## Flickering and clipping are the worst enemies

A picture that flickers, standing or walking, and a thing that changes at
one step as one ring takes it over from another (clipping), are worse than
anything else that can be wrong. A less realistic look is always preferred
to either.

**Nothing is drawn thinner than a pixel and a half.** Each frame falls a
part of a pixel aside of the last (`taa.wgsl`), so what is thinner flickers
even with the camera still, and more the more its colour differs from what
is behind it.

- A thing is made as thick as it is seen, where it is seen
  (`Skeleton::wood`, `frond_seen` in leaves.wgsl).
- A pattern of fine parts (needles, leaflets, a texture's grain) is closed
  into the shape its parts fill before they come down to a pixel. Not cut
  off, and not left to go under one. Part by part only where each part and
  each gap is two pixels wide or more.
- When it cannot be both as thin as it is and steady, it is thicker.

**What changes with the distance changes by the distance, a little at a time.**

- How many, how large, how detailed goes by how far a thing is or how large
  a pixel is on it, never by which ring draws it.
- The rings draw the same things, fewer of them. What is added to a tree
  takes random draws of its own, so that the rest of the tree stays as it was.
- A pattern is laid by the place in the world (on a piece of a tree that has
  moved, by where that was as it grew), never from a ring's window or a
  chunk's corner.

**A ground looks the same in every ring.** Otherwise squares of other colours go along
with the camera, and the ground changes as one flies up or down. All 13 grounds did.

- `base` is the ring's own corner and `local` the way from there. Only both together are a place.
  What is worked out from one goes for the other too: gneiss leaned by `base.x / 5` without
  `local.x / 5`, and each ring had other bands. `vnoise3(base, local, ...)` does it right.
- A remainder of `base` (`pmod`) must hold a whole number of the pattern's repeats, along each axis:
  layers of 5 cm came out right with 4000, not with 4096. If they are numbered or drawn by lot, count
  them in whole numbers, as slate does.
- Rings do not have the ground at the same height: each lacks the small relief finer than its cells,
  some decimetres to a metre or two. On level ground that is another slice of a noise in space, or
  another bed. So level ground goes by x and z alone (`own_look`, from `LEVEL_FROM` to `LEVEL`), and
  only steeper faces by height too. (In `grounds.wgsl`: `lying_ground` from above, and wide beds are blurred on level rock.)
- What the mesh says there (normal, height, width of a cell) differs from ring to ring. Never choose
  a colour or a material by it with a sharp limit: pass from one to the other smoothly.
- Call `look_in_space` in one place only. Written out three times, it took 0.5 ms more.
- `a_ground_looks_the_same_in_every_ring` (`pipelines.rs`) draws every ground and rock as two rings
  do. Add each new ground or pattern there. It does not see the relief: for that, take two pictures of one
  place from 20 % higher and lower (`--cam`), and look for straight edges.
- The same goes for the relief (`atlas.rs`): what fades it, as water does, must do so by weights that go to
  0, not by asking whether a cell has it. That left walls along the edges of 41 m cells.

**What is drawn is made steady, not the picture afterwards.** No flicker is
hidden by blending more frames, nothing is random from frame to frame, and
nothing is denoised. Whatever moves is told to the blending of the frames
(`PieceFrame::from_before`), or it leaves a trail.

What is done against a flicker or a step says so in a comment where it is
done, with what was measured.

## The world is an octree

The octrees are the world, and the only place it is kept.

- **Each level is twice the one before.** A ring's cells are 1 cm, 2 cm,
  4 cm and so on, and a chunk covers eight of the ring before. That is not a
  setting: write the doubling as a shift by one, in one place (`rings.rs`).
- **A place is drawn once.** A cube is drawn whole, or as all its eight once
  all eight are there.
- **What reads the world reads the octrees.** The land's meshes are made from
  them; shadows, reflections, what is under the crosshair and collision ask
  them (`trace` in rays.wgsl, `Streamer::distance`). Never the land's meshes,
  never the land's generator, and no second description of the world beside
  them.
- **Nothing depends on a ring's number, size or width.** A rule is written as
  what it means ("a shape thinner than a cell is left out"). A ring may be of
  any width, or 0 wide, and that can change while the game runs: ask
  `rings::reach` and `rings::wide`, and keep nothing worked out from them.

Two things are drawn from meshes of their own:

- **Trees**, from what was baked of them. The octrees hold them all the same,
  for the rays and for collision.
- **What moves** (a falling tree), which is in no octree until it comes to
  rest: the rays go through its triangles (`through_movers` in rays.wgsl).
  It must look the same once the octree takes over.

## Trees are baked

Each species, seed and age is made once and kept in the world's store, as
meshes for the near levels and pictures for the far ones.

- One rule draws every plant, by how large it is on the screen. Do not give
  a species a rule of its own: change the one rule, or what is baked.
- They are made again when the sources they come from change: a file that
  baking comes to depend on is added to `bake::version`.
- A tree that a hole or a block reaches is the land's own from then on.

## Keep it simple

- The simplest thing that does the job, first. No option, layer, cache or
  generality before a measurement shows that it pays.
- One way to do each thing. If a second seems needed, change the first.
- Short functions with one purpose, named for what they do.
- Before writing a function, look for the one that already does it, here and
  then in Karst. Each fact about the world is worked out in one function.
- A number that the program and a shader both need is sent from the one to
  the other, not written twice.
- What is no longer used goes in the change that stops using it.
- What the player does is answered in the next frames: it does not wait for
  the chunks still loading, or to be made simpler.

## Comments

- A comment says why, not what, and stands on its own: it never points to
  this file.
- Only measured numbers go in comments and commit messages.

## Branches and commits

- Each feature and each fix goes in a branch of its own (`feat/`, `fix/`,
  `perf/`, `refactor/`, `docs/`) and is committed there. Unrelated changes
  are not mixed.
- Merge to `main` only when asked.
- No AI model or agent is ever added to a commit: no `Co-Authored-By`, no
  "Generated with", neither author nor committer. Claude's part is recorded
  in `CONTRIBUTORS.md` and nowhere else.

## Testing

Never open a window on the user's screen. Look at the picture before believing a
number. For the land, the light and timings, run the program without a window:

    cargo test --release
    target/release/karst-core --world DIR --screenshot FILE

One heavy thing at a time: a build, tests, pictures, or anything of `../world-builder`. The
machine has 15 GB, and two builds at once filled it: the system killed the session and
the browser. Look at `free -g` first, and wait or ask under 4 GB available. Cap what a
build may take:

    systemd-run --user --scope -q -p MemoryMax=7G -p MemorySwapMax=0 cargo test --no-run -j 4

Files of a trial (pictures, worlds, scripts, old builds) go to `target/trial`. Empty that
folder once done with the trial: old worlds had filled it with gigabytes.

- Give it a `--world DIR` of its own, the same from run to run: without, it
  opens the player's. A new one takes some 10 s and 717 MB for the trees.
- `--run M_PER_S --metres M` goes forward first and says how the loading
  kept up. All the options are at the top of `src/lib.rs`.
- "Octrees left out" must be 0 for a picture or a timing to count.
- `target/release/karst-world --wonder N --screenshot FILE` shows a natural wonder of
  the trial world, `../world-builder/worlds/game-42`, and starts in 3 s.
- `--menu worlds`, `opening`, `new,SEED`, `map,SEED` or `making,SEED` with `--screenshot` shows
  the menu. Give it a `--worlds DIR` of its own. `--new-world SEED` makes a whole
  world, in 6 minutes.
- The viewer (`target/release/karst-core-viewer --tree NAME` or
  `--texture NAME`) shows one tree or one ground, and starts in a second.
- A change to how trees or chunks are drawn is also tried with
  `--without first-instance,draw-count`.

What only a window does (the keys, the mouse, the menu, a change of size) is tested
in one on a virtual screen, Xvfb:

    xvfb-run -a -s "-screen 0 1280x720x24" ./script.sh

The script starts the program in the background, drives it with `xdotool` and takes
pictures with `import -window root FILE.png`:

- `unset WAYLAND_DISPLAY` first, or the window opens on the user's screen.
- No window manager gives the window the focus, and keys do not reach it without:
  `xdotool windowfocus $(xdotool search --name karst-core | head -1)`.
- Set `XDG_DATA_HOME` to a folder of its own: without `--screenshot` the program keeps
  a save, and it would be the player's.
- Do not take timings there: each frame is copied to the virtual screen.
- Stop the program by its process id at the end.

Comparing two builds:

- Two runs of one build differ by thousands of pixels. Count that first.
- Hold the weather (`--weather 0.2`) and the hour (`--hour 12`), or the light changes: a generated world begins with the weather of the place. `--month` shows the seasons, `--cam` far north or south.
- Flicker: the last frames of one run (`--frames N --kept 4`), standing, and
  with `--creep`. Clipping: the same thing from either side of a hand-over.
- Time the graphics card over 400 frames or more: a laptop's card does not reach its full clock in 90.
- Give each run a time limit (`timeout`), and look at `journalctl -k` for "Oops" between batches. On this laptop the NVIDIA driver crashed as its card woke from
  power saving, between two runs of a long series: the next run hung, then the whole machine. Keep the card awake meanwhile (`nvidia-smi dmon -d 2`).
- Time in the order A B B A, both built the same way, each started once
  before: the first start compiles the shaders, for several seconds.
- For the processor, `cargo build --profile perf`, then `perf record`. If
  `kernel.perf_event_paranoid` is over 2, ask the user to lower it. At 2 the
  kernel refuses call chains: `-g` fails with "Failure to open any events",
  and works without. For the callers, ask the user for level 1.

## Tried and dropped

Each was measured and was slower, or gave nothing. Look here before making
something faster, and add one line when an attempt is dropped; its numbers
go in the commit message.

Rays:
- going down an octree from the last node and not from the root;
- nodes of 4 x 4 x 4; a grid of how deep the empty chunks are;
- a queue of rays for the sun; leaving a ring early, or starting coarser;
- several rays or a wide beam for soft shadows, in place of the near miss;
- foliage read inside the ray's loop.
- wider cells or a shorter reach for what water mirrors: the time went on the long way to the sky;
- clouds: halving the way in to where a ray enters one, a look at two of the three outlines first, a third look towards the sun.

Ground:
- not reading a picture where it is too small to count (`few` in `read_ground`): 0.3 to 0.5 ms slower;
- asking for AVX2, and sharing the hashes of a noise's corners: loading took as long.

Meshes and drawing:
- simplifying the surface further: most triangles are leaf cards;
- leaf cards cut closely round their spray, or kept once for all levels;
- baking trees with the land's mesher; four samples a pixel;
- culling by the last frame's depth alone: trees went missing in flight.

Loading, in generated worlds:
- one unit of code for the whole build (`codegen-units = 1`): as long;
- what helped, 7.3 s for 9.3 s over six places: several batches of meshes a frame (`mesh_for`), the maps of the ground in bands on several threads, and the middles of
  coarse rings last (`behind` in `stream.rs`), as finer rings hide them. Until such a middle is there it must count as there in `marks`, or a coarser chunk is drawn over
  the fine ones, and rays take a finer ring there (`trace`). Look at the tenth frame (`--frames 10`), not only at the time, when changing this.

Loading:
- the land's heights on the graphics card;
- a cell in two numbers: it leaves room for 16 materials and no more;
- grids of baked trees unpacked chunk by chunk, or packed as octrees;
- fewer threads, lower priorities, or a limit on what is sent each frame.

The land's look:
- grass or rock said by each cell: the border jumped from ring to ring;
- the slope worked out for each pixel: 3 to 4.6 ms.

The build:
- inline hints, but where a profile names the function and the load is timed
  (`Stick::distance`, `Grid::within`, `unpack`; `mesh::vertex` gave nothing);
- wider instructions, `lto`, `#[optimize(speed)]`, other
  allocators, profile-guided optimisation.
