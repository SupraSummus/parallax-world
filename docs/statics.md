# Statics

The crate `statics/`, an experiment, kept here without its code
(the engine has mechanics instead, [mechanics.md](mechanics.md)):
does what stands in a world hold, and what falls when it does not?
A tree cut through at its foot should fall,
a house should come down with its columns,
nothing should hang on nothing,
and no beam should reach further than its material lets it.
The lattice stays where it is; matter moves between its sites.
Dynamics matters only as far as it brings things to rest,
and things should be cheap to simulate however large they are,
in a world of voxels only ("A world without structures", below).
The experiments were `statics/examples/statics.rs`, one per argument;
here is what they found.
The code, and every name in backticks below, is in git as of commit 5201e12
(`git show 5201e12:statics/src/gather.rs`).
What stands and what falls, `flow/` now finds by moving matter till it rests
([mechanics.md](mechanics.md));
its beams are sway's too ([sway.md](sway.md)),
where statics had beams of its own.

## The model

The cells are the worlds' voxels and their octree
(docs/architecture.md, section 1):
a cell of level l is a cube of 2^l level-0 cells a side,
inside one cell of level l + 1, its parent.
Every level is the same: a node is a face between two cells,
or a piece of one that a cut parts,
and a cell joins its faces by beams, one to a pair of them, 15
(`statics/src/model.rs`, `statics/src/lattice.rs`).
A beam is four bonds, springs at points of its section
that keep the section's area and second moment,
so it bears a moment as well as a pull,
and its stress is what it bears over its section.
Its share of its strength is the greatest of
tension, compression and shear, whichever way that stress lies.
A cell's weight hangs on its faces.
Strengths and stiffnesses are in pascals,
so cells of any size are the same material.

Level 0 is given, not found from anything finer:
a cell full of a material has a beam between every pair of its faces,
its section by the angle between them (`SECTION`), its strength the material's.
So level 0 needs nothing but what is in each cell;
it costs three nodes to a cell, where voxels were one.
`SECTION` is not fitted to anything measured:
it is what makes a block of full cells,
strained along an axis, as stiff as its material.
So made, a cell's faces joined by beams
hold a beam out of a wall to 0.9 to 1.1 of beam theory's length
(`statics cantilever`).
Statics was first tried on the face-centred cubic lattice the worlds were on,
12 faces and 66 beams to a cell;
there voxels joined on their faces held such a beam to 0.7 to 0.9,
faces and beams to about 0.95.

What settles (`settle`):
the forces under weight;
every beam with a bond over its strength breaks, whole;
what no longer holds to the ground falls;
again, until nothing breaks.
A beam with only some of its bonds left
would be a ball joint, a mechanism statics cannot answer
(one cut tree took minutes to solve where it took a second);
broken whole, whatever is joined is joined rigidly.
Breaking everything over its strength at once,
rather than only what is near the worst,
gives the same answers in a few rounds instead of tens.

## The forces: all nodes, at once

Every node is in equilibrium under its weight and its bonds,
all at once (`statics/src/bodies.rs`):
conjugate gradients, preconditioned by V-cycles over bodies within bodies.
A body of level l is a connected piece of the nodes
whose cells are in one cell of level l,
so bodies nest as the octree does.
What a level leaves unbalanced goes up to its bodies, and comes back as their motions,
each body moving as a rigid one would,
smoothed by a step of what its neighbours ask
(smoothed aggregation, as algebraic multigrid has it);
a body's stiffness is what its parts' is under those motions;
the top level, a few bodies, is solved directly.
Rigid bodies alone are a poor guess at how a net of beams bends:
on the face-centred lattice, a tree of ten thousand cells
took over 300 iterations, smoothed under 30,
and 4 s on four cores where it took 55 s.
Its verdicts were the same to a millionth of the load as to a trillionth.

## What was tried, and not kept

Each failed the same way: a coarse level holding forces,
not only finding them.
What a structure weighs, and where, adds up exactly from fine to coarse;
what it holds does not:
it is its weakest section's, which a coarse cell averages away.
These were measured with an earlier check of each face's corners.

A beam as strong as it showed itself pulled alone,
each finer bond's share of its strength weighed by the work it did,
averaged a cut away too:
a cell cut 70 % measured as strong as a full one,
and a trunk cut 70 % stood from 0.5 m, cut through from 1 m.
A beam no stiffer than its weakest cut lets it be
kept a tower on two legs standing at 0.25 m,
and let a stone beam of 6 m fall at 1 m.

Coarser voxels, each its cell's fill, were wrong both ways:
a stone beam that holds fell,
and so did an uncut tree, its trunk a few voxels joined at their corners.

Rigid bodies of level-0 voxels, with the faces between them kept,
are exact wherever the weak section lies between bodies:
two bodies split at a tree's cut said whether it falls
as all its voxels did in every case tried,
the upper one weighed from voxels as coarse as 1 m.
But a cut inside a body is invisible:
a tree cut 70 % through stood as bodies of any coarser level.
Refining where a face is loaded over a share of its strength
found it only at a quarter;
checking each body's voxels alone
under the forces on its boundary (global–local)
found it at 0.8, and refined only around what is loaded:
the soil overhanging a rock, a quarter as many bodies as voxels.
Both rest on a threshold, and break by approximate forces.

Forces from the top down, each body's parts rigid
and its boundary found before it,
leave every voxel in equilibrium:
so where nothing is over its strength, the structure stands
(a lower bound, as limit analysis has it),
which proved an uncut tree with a third of the work.
But bodies of a few voxels, star-shaped, are no rigid parts:
they bore what their joints do not,
and nearly everywhere else the structure had to be solved whole anyway.

## A world without structures

The engine knows no tree, tower or bridge:
voxels only, in a world as large as integers let it be,
and statics is to be had, as light is, around the camera,
fine near and coarse far,
where small collapses far off do not matter
and a tower bigger than the fine levels reach still falls on the coarse ones.

What holds is what lies deep in bulk (`hold_bulk`):
a voxel all of whose sites within a radius are filled
is ground that never moves.
A mountain holds what stands on it, a lattice tower never holds itself,
and nothing need say where the ground is.
Without it the world would fall whole:
soil gives way under its own weight a few metres down.

Each level is a statics of its own, by the same rules,
each cell keeping as many numbers as any other:
for each pair of its faces a beam's section and strength, 15 of each,
and what it weighs on each face.
Where a cell's numbers come from is the generator's to say,
as a coarse site's light is:
a forest may give its far trees as it likes,
or measure them from finer cells (`statics/src/gather.rs`),
as a scene does (`Far::measured`, docs/generators.md);
what weight loads them with, the engine finds.

Measured, a cell's beams are what its matter does between its faces:
each face held as one and moved alone along each axis,
the matter inside comes to rest where that leaves it
(one elimination of what is inside the cell),
what holds the faces is the cell's stiffness between them,
and the beams are those whose stiffness is nearest it.
Each beam bears what the weakest cut between its faces does,
against a full cell's (max-flow, min-cut, through the finer beams):
so a cut inside a cell weakens the beams across it, and only those.
Matter that only lies near other matter in a cell does not join it,
so a truss stays a truss;
a beam is only between faces the cell's own matter joins.
A face's finer nodes are one node as either cell's matter joins them,
so a face that a cut parts is a node for each piece,
and a cell's weight hangs on the faces its matter reaches
(as virtual nodes and composite elements are made, [reading.md](reading.md)).
A cell is held if all in it is, a face if anything on it is
(a cell holding anything held, held, grew ground a cell a level,
up a column past a cut).

Faces held rigid stiffen a cell,
and leave the matter where two of them meet carrying all they move:
measured as it is, a full cell of stone a level up
had beams between faces at right angles two and a half times
the section of a full cell's, nearly six times two levels up,
and those between opposite faces three quarters.
So a cell is measured against a full cell of its material,
beam by beam, by the angle between the faces it joins:
a full cell is its material at every level
(`statics full`, two levels up as one),
and a generator may give a full cell as its material alone.

## What it may get wrong, and what not

Statics will be off from level 0, more so at coarser levels;
what matters is which errors are let in.
At each level, at its own resolution, these hold:
mass is kept (it may move, it is never lost);
a cell full of a material is that material;
every level follows the same rules, and gives the same answer twice;
taking matter away never makes a thing stronger,
and loading it more never helps it hold;
what a level sees apart stays apart,
but what is smaller than its sites may be taken into what is next to it,
a voxel hanging in the air held up by its supported neighbour;
and what a finer level decides is an edit, which no coarser level undoes:
near the camera that voxel falls, far off it may stay, unseen.
So too a cut thinner than a cell:
a coarse level sees it only as far as it parts the matter of a cell,
or narrows what joins two faces;
a finer level sees it, and decides.
Taking a small thing into a large one is let in;
joining two large things that only lie side by side in a cell is not,
as it holds up what should fall:
a rigid cell does both, beams between a cell's faces only the first.

What should be right as it is, not to the number:
what is overloaded several times over falls,
what bears a fraction of its strength stands,
long thin cantilevers break,
a braced frame is much stiffer than one without braces,
and cutting the only support of something brings it down.
What may be off: the threshold itself, within two or three times,
so that a structure near its strength
may stand at one level and fall at another;
where and into how many pieces a thing breaks;
and small things far off.

A world as generated stands, at every level:
a coarse level's errors are in a structure before an edit as after it,
so what decides is how much an edit changes what it bears.
A leg cut from a lattice tower raised the most its members bear
by two thirds at levels 0 to 0.5 m alike, and twice at 1 m,
though what they bore differed between levels up to seven times,
the coarser bearing more
(`statics members`; at 2 m nothing holds the tower, below).
So a beam's strength is to be no less than its state as generated needs,
with a margin;
then something generated near its strength
holds more than it would, before an edit brings it down.

## Edits, at every level

What an edit brings down, against level 0,
each level's strength no less than its world as generated needs, twice
(`as_generated`, `statics edits`);
the most of their strength anything uses at level 0 after the edit,
and the levels that let it fall:

| Edit | Used at 0 | 0 | 0.25 m | 0.5 m | 1 m | 2 m |
|---|---|---|---|---|---|---|
| a stone beam made 4 m | 0.43 | stands | stands | stands | stands | stands |
| made 6 m | 0.97 | stands | stands | stands | stands | stands |
| a slab, one column cut | 1.03 | stands | stands | stands | stands | stands |
| two columns cut | 7.3 | falls | falls | falls | falls | falls |
| a lattice tower, a leg cut | 0.38 | stands | stands | stands | two fifths fall | falls |
| two legs cut | 0.68 | stands | two fifths fall | two fifths fall | two fifths fall | falls |
| a tree cut 30 % | 0.37 | stands | stands | stands | stands | stands |
| cut 70 % | 3.3 | falls | falls | falls | stands | stands |
| cut through | | falls | falls | falls | falls | falls |
| a block hanging let go | | falls | falls | falls | falls | falls |

Where what is used is far from 1 and the thing is a few cells across, levels agree;
a steel tower stands on two legs, its members 0.3 m across,
and at cells near their size two fifths of it may fall,
with one leg cut at 1 m.
Its coarse beams bear more than its members do (`statics members`),
most where a member clips a cell's corner:
a short beam between faces at right angles,
no stronger than the little matter there,
strained as the faces held rigid strain it.
At 2 m the tower falls whole, as generated too:
what holds it is its pads' steel deep in bulk, 1.5 m across,
and no cell of 2 m is all of it, so none is held.
A cut thinner than a cell is seen at every level
as far as it parts the matter of a cell or narrows what joins its faces:
a trunk 0.6 m across cut through falls at every level,
each piece of a face it parts its own node.
Its weakest cut is not how it bends:
cut 70 %, what is left of it bears thirteen times what it did at level 0,
and from 1 m, where the trunk is smaller than a cell,
its cells see only that a third of its section is left, and it stands.
The block falls at every level:
at each, the gap is in the cells the block is in,
between it and their faces,
and a cell's matter joins only the faces it reaches.
On the face-centred lattice it hung on from 0.25 m,
the trunk cut 70 % stood from 0.25 m, cut through from 0.5 m,
and the slab with a column cut fell at 1 m:
cells that nest, as the octree's do, part where a finer level's do.

## In the engine

Statics drove what a cut brought down,
each piece then falling as a rigid body sampled onto the lattice.
Mechanics on the voxels has taken its place ([mechanics.md](mechanics.md)):
one model for standing, breaking and falling, statics its rest.

## Where it is to go

What holds is still whatever is deep in bulk within a radius in metres;
by the same rule at every level, it would be in sites.
And the levels are to be tied as light's are:
the finer where it is made, the coarser beyond,
a finer level taking its boundary's forces from the coarser.

Level 0 as faces and beams costs three nodes to a cell:
a tree of twenty thousand cells settles in 2 s on four cores,
and is measured a level up in half of that (`statics speed`);
on the face-centred lattice, with 66 beams to a cell,
measuring took as long as settling.
A coarser level measured from a finer one is also how to carry
a finer level's error to it and back (its cells' responses),
a multigrid the levels already are.
Only cells whose faces or loads changed need solving,
from the forces they had.
