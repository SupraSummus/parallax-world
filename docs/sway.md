# Sway

The crate `sway/`, an experiment:
small motion about rest, as a field on the lattice.
Could wind in branches follow from a rule, as light does,
and not be a trick of a shader?
Mechanics ([mechanics.md](mechanics.md)) moves matter that changes place:
what falls, topples and breaks, which is dear.
Sway is matter trembling about where it rests:
no contacts, no breaking, and no site ever holds other matter.
It is to be cheap and one rule first, to look right second,
and true to physics only last.

## The model

Every site holding matter is a cell, rigid,
and carries how far its matter is from where it was generated,
how far it is turned, and how fast it moves and turns.
Two cells are joined across a face as mechanics joins them,
by a beam ([mechanics.md](mechanics.md), "The model"):
as much of the face as holds matter on both sides,
as stiff against sliding as along,
strained as the two disagree where it is.
Small, that is sway's law:
one law of beams for what moves far and what trembles,
as rigid cells joined by springs on their faces are
([reading.md](reading.md), "Lattices that break").
So a post bends as beam theory has it:
twice as thick, it sways twice as fast;
twice as long, four times as slow.
Wind and pushes move what they act on, where they act; what bends dies away.
Matter is as stiff as it is heavy, one speed for all of it,
how fast a push runs along a beam.
Matter as heavy as the world stays at its rest,
and holds what is joined to it there.

**There is no weight.**
As generated, matter is at rest, by definition.
What mechanics struggles with, a bridge that sags, a post that topples,
is bearing weight; here it is borne already.
That is no shortcut: small motion about rest is linear,
and what weight bends stays bent, the motion about it as without.

**Every level is alike.**
A cell of any level is the cube of level-0 sites it is:
as heavy as what it holds,
joined across a face by a beam for each two level-0 sites joined across it,
each where they meet, as long as the cells,
held at its rest by what in it is.
A field is the cells of one level.

**A step is implicit** (`Field::step`):
conjugate gradients, each round going by a cycle over the octree,
down and back up.
A level coarser than the field's is measured from the one below:
its cells the finer ones moving as one,
the finer beams between them as they are,
so no move it finds strains them more than it would.
Coarse levels made anew from the matter, beams as long as their cells,
are softer than the finer level says,
and a tree of the forest flew apart on them.
So a tree sways at the level it is large at, however fine its cells,
and a step may be as long as a frame.

## What was measured

`cargo run --release -p sway --example sway`:
a tree of the forest, 20 m high, with its leaves and what touches it,
blown on and let go, then in gusts, its field at levels 0 to 3.
Matter as stiff as 400 m/s sways it in 2.2 s;
the stiffness of wood itself, 4000 m/s, in under half a second.
Its sway takes as long at levels 0 to 2 to 2 %, and 11 % less at level 3,
and dies away a little faster at level 2.
Its top's path in gusts is level 0's to a fifth at level 2, a third at level 3.
Each level coarser steps in about a tenth of the time.

## Drawn

Native sways the world about the camera
(`--wind`, or the panel; `native/src/sway.rs`):
one field of the sites of level 3, a cube of them 32 m a side,
on a thread of its own, stepped by the time each frame says has passed.
It is made again as the camera leaves its middle, what sways carried over;
what is new to it starts as the wind leaves it leaning.
The cube's faces stay at their rest, and the ground under its surface,
most of what it holds.

The world's tiles stay as they are.
The voxels engine is handed how far out each cell's matter is,
and its rays go through matter as it rests:
where matter is out of its rest, the ray is as far out the other way
(`out_at` in `voxels.wgsl`), anew as it enters each brick.
Matter strains little in a brick's length, so no gap opens between bricks.
Matter all as far out is drawn, pixel for pixel,
as the same world seen from as far the other way
(`voxels_all_as_far_out_of_their_rest_look_as_seen_from_as_far_the_other_way`).
Light, and the pointer's voxel, are of matter at rest.

What it lacks is in [todo.md](todo.md), "Sway".
