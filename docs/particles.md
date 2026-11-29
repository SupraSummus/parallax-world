# Particles, an experiment

The crate `particles/`, quick and dirty:
a world of particles alone, no voxels,
to walk in, see drawn, fell trees in,
and to learn how a world generator is written for it.
It stands apart from the rest; only worldgen's PNG encoder is shared,
and worldgen's generators are not to be ported to it:
it is to have a contract of its own (below).

```bash
cargo run --release -p particles
cargo run --release -p particles -- --world forest --shot out.png --fell --seconds 6 --shots 4
```

Its options are in `particles/src/main.rs`.
The window is like native's, and its panel lists the keys
(`particles/src/window.rs`).

## The model

One primitive, the particle:
a portion of matter with a place, a velocity, a mass and a material,
and one colour.
Matter of two colours in one piece is not two particles overlapping:
roof tiles' centre of mass is near the house's middle, not on its roof.
How a coarse particle shows more than one colour is left open.
One interaction: bonds, which keep their length and break stretched too far,
and contacts, which keep particles apart.
One solver, XPBD, in substeps of one iteration each
(`particles/src/sim.rs`).

**Places are fixed point**, 2^24 units a metre in `i64`:
as exact everywhere in the world.
The solver sees only differences between places,
taken in fixed point and then made floats, small.

**A particle is a box** along the world's axes,
as large as its piece says (`sides` in `particles/src/generator.rs`).
It meets others, is struck by rays, is drawn and casts shadow as it is:
what one sees of it is what there is,
as light is to be a mechanic, not a picture (below).
A piece that fills a box says that box:
a column of ground, a box of a thing's sites,
so that pieces side by side meet, and a trunk far off is a pole.
Particles were spheres as large as their matter:
a coarse piece of a trunk, a few metres of it,
was a ball wider than the trunk, with gaps between the balls,
and the ground a heap of them.
Other pieces, mostly empty (a square of trees far off),
are boxes of their bounds' proportions, as large as their matter.
A thing turned on its lattice keeps its height and its footprint's area;
a particle has no orientation of its own to turn with,
as it does not turn, its neighbours do.
Bonds have no size: their length is the distance at birth.

**Born overlapping stays so.**
Pieces of different things overlap (roots in the ground):
a contact keeps two boxes apart,
or as little of them as kept them apart as they were generated
(their nodes keep where),
so what was generated overlapping rests as it was,
and nothing comes closer.
Kept no closer than they were as each step began,
a house sank into the ground, pressed in a little more each step.
Overlapping, a contact pushes out the shortest way, along an axis;
the walker is a ball, a box rounded, to roll up the steps it walks into.

**The solver is local.**
Its iterations are Jacobi's, not Gauss–Seidel's, and gathered:
each awake particle reads its neighbours' places as they were,
works out its own correction from each of its bonds and contacts,
in an order of its own, and takes their mean.
What moves a particle is its neighbours alone;
particles are moved on threads,
the same bit for bit on any number of them.
A bond is worked out by both its ends, each to the same bits,
so both find it broken together: twice the work, and no waiting.
Sleep is local too:
a particle that has kept within 3 cm of where it was for a second,
among bonded neighbours as still, sleeps,
and is fixed from then on, bearing what is bonded to it.
The air holds each particle back by how wide it is for how heavy,
so leaves settle and trunks hardly feel it.

**What is far moves as soon as what is near.**
Each substep, before particles settle their own,
groups of them are moved together, coarse to fine:
a multigrid (`particles/src/sim/coarse.rs`).
Its levels are not the tree of detail, which is how matter was generated:
they are groups of awake matter, by the cells of the grids that find it
and by what is bonded within each, made anew each step,
so what is cut apart is two groups at once.
A group moves as a rigid piece, and turns:
particles do not turn, groups of them do.
A bond is as stiff to a group as one iteration takes it to be to a particle:
stiffer, the two pulled toward different rests, and fed the motion energy.
A contact only pushes, and a linear system does not know that:
it is among what groups settle each substep while pressed in.
Left out, groups pressed into what it meets,
and what was pushed out again flew off;
kept in for a step, they held down what lifted off it,
and a cut post would not topple.
Friction is as strong as the push, by groups or by particles,
and its mean is over contacts alone:
over bonds too, it was as weak as they are many, and a fallen post slid on.

**Matter is born asleep, as generated,** in equilibrium.
Only what is struck wakes:
a chop, a push, or moving matter,
and with what is struck, all of one piece of matter with it
(`wake` in `particles/src/lib.rs`).
The engine knows no bodies; what moves together is what holds together.
Two pieces near each other hold if either one's says so,
their boxes touching or near, and are then bonded;
if both say so, they are of one piece of matter, and wake together.
Whether they hold is judged as they were generated:
judged as they are, leaves hanging from their clumps slept on
as their tree woke again, fixed, and held it up once cut.
Roots hold to the ground, and the ground to nothing:
a tree is anchored, and wakes alone,
and a river of water, holding to nothing, wakes where struck.
Coarse matter struck is split, and what of it is struck then wakes:
waking a square of trees would wake them all.
Being near is not being bound (sand):
nearness only says which to ask, the generator whether,
and their materials how much.
A bond is a rod as long as the two are apart,
as wide as the narrower box across it, half of each material,
as strong as the weaker (`bond` in `particles/src/lib.rs`):
so matter is as stiff and as strong coarse as fine,
and a generator says nothing of stiffness.
Physics is on the particles as points, bonded:
boxes do not turn, so they only meet, and show.
Trees hold together where their sites touch,
across faces, edges and corners
(a leaf held by two bonds swings on them as on a hinge,
and keeps its neighbours from sleeping),
and their wood holds to the ground it touches.
Touching was judged by spheres as large as pieces,
and a coarse piece of a trunk touched none of the fine ones beside it,
so half a tree woke.

## The tree of matter

No chunks, and no octree of matter:
the world is one tree of pieces (`particles/src/lod.rs`),
its root one particle as heavy as the world.
The particles are a cut through it:
a piece nearer than 32 times its size is split into its parts,
each with a particle, and merged back farther than that.
Nothing is ever unloaded, only coarse.
The eye says when a piece is split, the piece into what, and into how many:
a block of ground halves, a tree is a trunk and a crown,
a boulder could stay whole.
Particles are of any size; grids of cells 2^ℓ·0.25 m wide only find them.

Never woken matter is the generator's, and comes back the same;
what was woken or taken away is the world's,
and its nodes stay split, pinned.
The world's memory is what changed.

## Generators

A generator is a piece, the root:
what it is (mass, volume, centre of mass, material, which thing),
where it is, whether it splits and into what,
and what it holds to woken (`particles/src/generator.rs`).
A piece is made from its parent alone,
so it is the same whichever way it was reached: there are no seams.

**What a piece says it weighs is an estimate.**
Splitting a node weighs its parts:
their masses and volumes as they are to each other,
adding up to its own (`weighed` in `particles/src/lod.rs`).
So nothing a generator misses is lost or made,
and a generator need only estimate well:
the ground's columns are as high as the land would like them,
not exactly their children's mean,
and a tree's leaves are counted as about so many.

Generators are written of a few kinds of piece
(`particles/src/ground.rs`, `particles/src/thing.rs`):

- **Layers**, columns of a quadtree from a land,
  a plan saying how high the ground would be anywhere,
  what lies on top, and how deep water stands on it:
  the ground's columns from the bottom up to its height,
  the water's from there up as deep as it stands.
  A column taller than wide parts off what is under it
  as a box of its layer, out of sight, halved as it nears.
- **Things**, on lattices of their own,
  at any place and turned any way:
  a site is of a material or empty.
  Split, a thing is its materials,
  then boxes of their sites halved till a site each.
- **Squares that hold things**, as heavy as what stands in them.

The forest world (`particles/src/forest.rs`) is rolling ground,
and trees on it.

### The valley

The valley (`particles/src/valley.rs`), as rich as worldgen's
and written anew, not ported, to learn what a generator needs:
a river winding down it into a lake, between mountain ranges,
rock and snow on their tops;
a road along it, over the river by a stone bridge;
towns along the road, houses facing it, a church in one;
fields round them, haystacks in some;
woods wherever nothing else is, boulders on the slopes
(`particles/src/buildings.rs`).
It is a plan of functions of position,
and its ground, its water and what stands in it
are each told down the quadtree on their own, reading the plan:
woods grow where no road, field or house is,
the ground is levelled where the road and houses are,
and none reads another's pieces.
The plan is where the generator's complexity is,
as the world's is.

What writing it asked of the framework:

- **That generators only estimate.**
  The ground then follows the plan as it is,
  and a river cut in it needs no care to keep its volume.
- **Estimates that agree from level to level.**
  A square sampled coarsely misses a river ten metres wide,
  so wide squares estimate their water by the river's length in them.
  Slivers at squares' edges are estimated badly,
  and only weigh less.
- **Things turned any way.**
  Houses face a winding road, and the bridge crosses the river squarely,
  each on a lattice of its own: particles have no grid to align to.
- **An index over the plan.**
  The ground asks of every place whether a house stands there,
  so plots are found by cells.

### The contract

worldgen's contract holds a coarse cell to look, on average,
as what is in it does, along six directions,
checked by statistics over surveyed regions.
Particles can be held to equalities instead
(`particles/src/tests.rs`):

1. **A node is a function of its address** and the seed,
   whichever way it was reached.
   Which nodes are split depends on the way, as merging lags splitting;
   what each holds may not.
   Checked.
2. **What adds up is kept:**
   a piece's parts weigh what it does, and take as much room.
   Kept by weighing, so it cannot be broken;
   what is checked is how much weighing changed what generators said,
   which is how well they estimate.
   A trunk estimated as a cylinder was off by half:
   the lattice holds fewer sites of a thin one.
   Looks and light, kept as what adds up
   (albedo times area, power emitted), would be weighed too.
   The centre of mass only near enough, within a tenth of a piece's size:
   moving parts to keep it would move matter off where it was generated.
3. **Born in equilibrium:**
   matter woken where it was generated stays.
   Checked on a tree: born with its bonds at rest, it sags under its weight,
   and sleeps again.
4. **What a piece says of itself holds:**
   its matter within its bounds, its parts within it.
   Not checked.

What does not add up is what stops light:
particles overlap, so their cross sections overstate their shadow,
and a wall a particle thick taken as a medium lets half the light through.
A coarse node's transmittance is to be measured from its children
along each direction (multiplied along, averaged across),
which is exact by definition.

## Light, to come

Light is to be a mechanic, not only a picture:
a quantity each particle holds, energy, not a colour on screen;
wherever play needs it, not only in view, coarse far off as all else is;
kept (what the sun gives is what is taken in and what escapes),
and what is taken in may warm or grow.
Relaxed locally, each particle with its neighbours,
again only around what changed (as `light/src/relax.rs` does).
Drawing then shows a particle's colour by its light.

Stiffness and light fail alike when relaxed locally:
a correction crosses one bond an iteration,
so a trunk was rubber and light would be slow and blurred.
The cure for both is a multigrid,
coarse levels carrying what goes far (as `statics/src/gather.rs`
measures a level from the one below, and `mechanics/src/solve.rs` cycles).
Stiffness has one (above).

## Drawing

Each particle its box, the three faces towards the eye, each shaded flat
(`particles/src/render.wgsl`).

## What was found

- **Stiffness is the price**, as foreseen, paid now by groups (above):
  Jacobi's iterations carry a correction one bond each,
  so a trunk of neighbours alone buckled like rubber under its crown.
  Long bonds within a trunk, to some of its wood up to a metre off,
  keep it straight, and the tree topples whole.
  A chop must then break the long bonds through what it takes away,
  or they bridge the cut.
- A post two particles wide and 4 m high topples by itself:
  an inverted pendulum on a base too soft.
  It stood only while sleep, judged by speed, fixed its base early.
  A post 0.9 m wide stands.
- **Contacts cost most**:
  looking up what is near each awake particle, at every level,
  outweighs the solver.
  Both are on threads.
- Over-relaxed (Jacobi's mean taken 1.5 times), a few leaves
  tremble without end between a bond and a contact;
  taken once, the world is too soft to stand.
  Stillness is judged by how far a particle goes, not how fast.
- Matter hidden inside matter (the ground's blocks)
  is split only as near as it would show.
- **A slab one particle thick does not bend, it sags:**
  bonds keep only distances, and a sheet of particles
  carries a load only stretched, as a membrane.
  A house's floor and roof fell in;
  two thick, held across the slab by long bonds, they stand,
  sagging a few centimetres.
  The bridge's middle sagged ten: stiffness again.
  Stone broke as it settled, stretched past a hundredth;
  a stiffer stone sagged no less, as Jacobi's iterations carry what they carry.
  Moved by groups too, the house and the bridge settle by millimetres,
  and a post cut not quite through stands on what is left of it:
  rubber had torn it.
- **What holds together must be generated connected.**
  A leaf held by two bonds swings on them as on a hinge,
  and keeps its neighbours from sleeping;
  leaves in clumps, held across corners, sleep,
  though a clump at a crown's edge held by a corner hangs from it.
  Real leaves hang from branches.
- A house is some ten thousand particles, all woken when struck.
- A felled tree wakes the trees its crown strikes,
  and the woken stay split for good.
  Waking all that holds either way woke the ground at its roots,
  and from the ground the next tree's: a forest at a time.
  A deep block of ground woken whole, tens of metres,
  made every contact look that far.
