# Mechanics native to the lattice

An experiment, in Python (`scripts/flow/`, on numpy), not part of the engine:
mechanics whose whole state lies on the lattice's sites.
`local/` ([mechanics.md](mechanics.md), "By local rules") simulates
pieces of matter that lie anywhere, and then fits them to sites;
what it gets wrong comes from that seam.
Here no piece of matter has a place of its own.
Each voxel knows what matter is in it now, and how it moves;
matter flows through the lattice, which stays where it is.

## The seam in `local/`

`scripts/flow/hops.py` turns a block as one rigid body
and gives its cells sites as `local/` does:
a cell hops one axis at a time, into a free site.
A turn moves cells round in rings, each into the next one's site,
which no such hop can do.
So cells are left behind their matter, by three or four sites,
and are shown, and fall asleep, where their matter is not;
`local/`'s own beam spinning in the air shows the same.
Each cell bidding for the sites about it, the nearest winning,
leaves them one to three sites behind.
Either way a cell's neighbours across faces end up
across edges and corners of the lattice,
where the world keeps nothing of what holds on.

## What flows

A voxel with matter in it keeps where that matter came from,
its place at rest (ξ), and its velocity.
For matter never moved ξ is the voxel's own place, which costs nothing.
Strain is how ξ differs between neighbours;
a voxel is matter where the world at rest has matter at its ξ.
Nothing turns: where a body has turned, ξ is a turned map.
A body turned as one piece has ξ linear in place,
and linear interpolation carries that with no error,
so its shape is kept however far it goes (`scripts/flow/rasters.py`).
Mass carried instead, each voxel's fill flowing across faces,
is kept exactly but loses the shape:
unsharpened it is gone in one turn there and back,
and sharpened a third of the voxels are misplaced after four turns.

A raster of ξ is whole: a turned post is solid, not stairs with gaps.
Voxels side by side hold matter that at rest was the same voxel's,
or its neighbour's across a face, an edge or a corner, never farther.
But the count of voxels wavers as a body turns,
by a tenth for a post four thick at 45°.

On the face-centred cubic lattice (`scripts/flow/fcc.py`)
the count wavers as much, and no surface is ever flat,
where on cubes whatever lies along the axes is.
It was not tried further.

## Two models

Both are explicit, a step as short as sound takes to cross a voxel,
and both were run on a material twenty times softer than wood,
so that Python runs them in minutes.

**Fields at the corners** (`scripts/flow/corners.py`, `scripts/flow/bodies.py`).
ξ and the velocity lie at the corners of voxels, and a voxel is a finite element.
A voxel at a body's edge is the body's in part,
by how deep its middle lies in the body at rest:
with voxels whole or not at all, a beam two thick lost a quarter of its spin a turn;
with that share it loses a five-hundredth.
Each body has fields of its own, carried a few corners past its edge.
Where bodies meet there is one rule, the ground a body that does not move:
a voxel is not filled more than once.
Where two bodies' shares of a voxel come to more than one,
its corners are held from closing, pushed apart, and dragged as friction can.
So what is pushed stops where friction says, and stays;
a post topples off a stump, lies flat and comes to rest;
what rests lies along the lattice again, a raster with no steps.
It was run in 3D only spinning, where one voxel's strain leapt once, unexplained.

**One field, rules across faces** (`scripts/flow/faces.py`).
"A body" is not local, so here it is gone.
ξ and the velocity lie at the middles of voxels,
a voxel holds matter of one place at rest or none,
and across each face its two voxels alone say what happens:
matter that holds on at rest is strained as their ξ differ;
other matter may not overlap, and drags as friction can.
Then a voxel holds whichever matter fills most of it, its own or a neighbour's reaching in.
A face strained past its strength holds no more at rest:
breaking is that one condition, and what breaks off meets the rest as any matter does.
A rule across faces is what levels of detail want,
a coarse voxel having several faces to finer ones.
It does what the first model does where bodies meet and rest,
and keeps spin worse: a beam two thick loses a fifteenth in its first turn.

Matter too small to be solid is loose in it.
Where matter at rest that moves holds on to nothing along some axis,
it has no neighbours to tell how it is turned, so it keeps no ξ:
it is fill and momentum only, flowing across faces into what room there is.
Its mass is kept exactly; it falls, heaps no steeper than a voxel a voxel,
and what stops it takes its push.
So what is one voxel thick is loose as soon as it moves,
and so is rubble: without this, what broke lost half its mass or more,
a voxel shared by two pieces keeping one and writing the other's part nowhere.

## What is open

- What breaks becomes sand. A beam four thick, of a tough material, breaks off its wall in one piece;
  landing, most of it shatters, and what shatters is loose.
  The scripts' material is twenty times softer than wood with wood's strength for its stiffness,
  so every landing strains it past that strength; a real stiffness is too slow for Python.
  A beam two thick splits along its length, and each half, one thick, is loose at once.
- A tenth of what breaks is still lost, between breaking and becoming loose; where is not found.
- A voxel less than a fiftieth full holds nothing (`LEAST`): a constant, and bodies fall apart without it.
- Matter's shape at rest is a box in the scripts; in the engine it would be read from the world.
- The second model only in 2D; neither with a real stiffness, asleep, or at several levels.
