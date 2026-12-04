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

Every site holding matter carries how far its matter is from where it
was generated, and how fast it moves: three numbers.
Two sites across a face pull each other towards being as far out;
wind and pushes move what they act on; what bends dies away.
That is the wave equation, each direction alone,
and one number is all its stiffness: how fast waves cross matter.
Matter is as stiff as it is heavy, leaves as wood,
so the stiffness is chosen for how long a sway takes, not for what matter bears.
A post held at its foot sways as a wave goes up and down it twice,
whatever its section: it shears, and is no beam.
Matter as heavy as the world stays at its rest,
and pulls what is joined to it back there.

**There is no weight.**
As generated, matter is at rest, by definition.
What mechanics struggles with, a bridge that sags, a post that topples,
is bearing weight; here it is borne already.

**Every level is alike.**
A cell of any level is the cube of level-0 sites it is:
as heavy as what it holds,
joined across a face by what is joined of the face,
pulled to its rest by what in it is.
A field is the cells of one level.

**A step is implicit, found in rounds over the octree** (`Field::step`),
as `mechanics/`'s, whose bodies that turn and beams it does without:
the coarser levels over the field's, coarse to fine,
each starting from what the coarser found,
a cell reading only its neighbours.
So a tree sways at the level it is large at, however fine its cells,
and a step may be as long as a frame.

## What was measured

`cargo run --release -p sway --example sway`:
a tree of the forest, 20 m high, with its leaves and what touches it,
blown on and let go, then in gusts, its field at levels 0 to 3.
Sway lives at coarse levels:
at level 2, cells of half a metre,
its sway takes 3 % less than at level 0 and dies away as fast,
its top's path in gusts is level 0's to 6 %,
and a step costs an eightieth or so, a fifth of a millisecond.
At level 0 a step takes a frame; at level 3 the path is a quarter off.

## Drawn

Native sways the world about the camera
(`--wind`, or the panel; `native/src/sway.rs`):
one field of the sites of level 2, a cube of them 32 m a side,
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
