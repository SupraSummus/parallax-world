# Mechanics

Matter that moves, bends and breaks, on the voxels:
the crate `mechanics/`, which `native/src/mechanics.rs` drives.
The lattice never moves; matter moves between its sites.
A tree standing, cut and toppling, and lying where it lands are one model,
and statics is its rest.
It is generic: it knows sites, their materials,
how much of each face holds on, and nothing of trees, nor of bodies.
The world is one lattice, and only the part of it awake is computed.
Nothing is solved over all cells at once:
matter moves by rules that read a cell, its neighbours and its groups.
Where a world does not suit it, the world changes ("What it asks of worlds").

## The model

Every site holding matter is a cell: a rigid cube,
where its matter lies and how it is turned its own.
A cell asleep is as heavy as the world and holds still where its matter lies,
so where matter is at rest,
falling asleep and waking change nothing its neighbours feel.
Between two cells is a spring, acting half way between them.
Two that hold on across a face (`Lattice::joined`)
are bonded by a beam through it, a cell long, its section the face,
anchored in each cell's own frame:
so a line of cells bends as beam theory has it, a block as its material,
and what turns as a whole strains nothing.
It is damped, what bends and not what moves as a whole,
and breaks past its strength.
Two that do not hold on push apart as balls a cell across,
and hold against sliding as far as friction lets them.

A cell whose middle is more than `HOP` of a cell off its site
moves to the next site, if that is free;
only which site shows it changes, not where it is.

## Awake and asleep

A cell slow for a while (`REST`), as are all about it, falls asleep:
it is written back to the world, which holds it still.
It is as slow as the fastest group it is in, at any level,
each moving as one rigid body (`moving`):
by the stump of a tree on a hinge its matter is slow,
but it turns with the tree, which is not.
A site asleep wakes where what bears on it,
bonded or touching, nears what it bears (`WAKE`).
A cut wakes what bears touching it across faces, held on or not,
over it and near it (`native/src/mechanics.rs`, `Around`):
a cut bears what is over it, so what lies lower stays asleep.
It wakes the nearest `BUDGET` cells.

## Every level alike

Level 0 is what is so, and all that wakes: each site awake is a cell.
The cells are grouped as the octree has them, in one tree:
at each level, those of one cube that bonds join,
till a group is all that is joined.
A group moves as one rigid body.
What moves is a piece: the group at the level its cells are gathered at
(`Matter::gather`), not looked into,
rigid from step to step as a group above it is for a round;
a cell is the least piece.
`native/` has them gathered a level up (`LEVEL`).

A piece is its cells' moments, summed:
its mass, its middle, how hard it is to turn,
and its momentum and angular momentum when it is gathered.
A beam is its bonds' moments, summed (`Section`):
the area of the patch of faces two pieces hold on across,
where its middle lies, its second moments.
A patch is flat, its faces one way:
two pieces that hold on across faces two ways,
as matter that has moved may, have two beams.
It runs from middle to middle, as long as they are apart,
anchored at the mean of its bonds' anchors;
how stiff it is, and where it is strained most, are of those moments alone.
A cell's own bond is the least such beam, not another rule,
so pieces of any two levels bond alike,
and gathering finer is gathering, as coarser is.
A beam out of a wall sags as far gathered as fine,
all of it or part, to a few parts in a hundred,
and breaks at the wall as soon.

Cells and bonds are what is so;
the tree, its pieces and their beams are made of them, in one place,
anew whenever a cell wakes or sleeps or a bond breaks,
so a piece broken through is two, and a cell sleeps by itself.
Between those times a group is the cells it was made of, wherever they move.
Contacts are not summed: a contact only pushes,
so each stays its two cells', a ball each.
Each cell is still told of by itself:
it hops from site to site as its piece carries it,
lets go where its bonds broke, and never holds on anew.

## A step

A step is implicit, so wood takes steps as long as the law gives ("The most speed"),
not the 10⁻⁵ s an explicit step would want:
its end is where the springs, as the pieces are then, leave nothing unbalanced.
First each group, coarse to fine, carries its pieces as one rigid body, exactly:
each carried along a line of its own,
what turns would be strained by its turn squared, each step,
and a post toppling off an edge would be strained to breaking before it landed.
Then the end is found in rounds of two phases, on threads:
each spring works out what it does from its pieces as they would be,
then each group of one level moves, as a rigid body, by what is unbalanced on it.
A round for each level, coarse to fine,
so what spans many cells is moved by a group as large, not a cell a round;
and again while much is unbalanced, lest a bond break by what is unsettled.
Most steps go over the levels once.

One rule keeps the rounds from fighting:
a group takes no spring softer than it is over its move.
Were springs straight lines, it would stop short of where it balances, never past it,
and what the rounds leave unsettled would move as if heavier, never faster.
So a spring between two groups is twice as stiff to each,
as the other moves in the same round;
and a contact apart that the move would close holds, as stiff as it is once closed.
The motion is the same on any number of threads.

## The most speed

There is a most speed, the world's (`MOST_SPEED` in `lattice/`):
nothing moves as fast, and nothing is cut off at it.
Matter keeps its momentum, and forces change it as ever:
the step long, by as much on what pushes as on what is pushed, without end.
The law is only how long, of a step, momentum carries matter for
(`Matter::carries`): the faster, the shorter.
So what is slow moves as it would,
and what is fast ever nearer the most speed, never as fast.
All that is joined is carried for as long, as its fastest piece has it,
since what is rigid moves as one.

A step is as long as the most speed takes across a cell (`Matter::dt`),
so nothing is carried as far as a cell in one,
and cells twice the size are stepped half as often, falling alike.
So what a cell may meet in a step is known by where it is:
the list of it (`Meets`) is kept from step to step,
and made anew when a cell has moved farther than it was made for.
A body walking is carried by the same law (`lattice/src/walk.rs`).

## Holding on

What holds on to what is part of the matter,
so that a stack of blocks is not a trunk,
nor sand a rock, nor two stones that land on each other one.
Each level-0 site holds six bits, one per face (`Holds` in `lattice/`):
whether its matter holds on across that face.
Two sites are joined across a face where both hold on across it.
So each face's state is held twice, once by either side,
and a site's state is all its own:
it moves with its matter, as its colours do,
and no site ever writes another's.
A bit left over, pointing at something that came later, joins nothing,
unless what came holds on back.
The lattice never turns matter, so a face stays the face it was.

A cell holds on across the faces its bonds lie across,
as its cells lie (`hold_on`),
so what turned holds on to whichever neighbours its bonds now face.
What breaks lets go; what only touches never holds on.

Generated matter holds on across every face:
the worlds give no bodies yet.
Edits keep the bits of the sites they change (`worldgen/src/edits.rs`).

## In the engine

A cut (C) wakes what it sets moving, each site a cell.
What bears is all wood; the worlds give no materials.
Loose matter (leaves) is not simulated:
it goes with the matter that bears nearest it,
and is crushed where it is carried onto matter that bears.
It runs on a thread of its own, with the world as that thread has it,
and the changes show when due.
What moves is written to that world as often as it is told,
not each step: mechanics asks the world only of sites not awake.
Asked to (`--flow`), `flow/` simulates in its place, told of cuts and telling what changes alike
(`native/src/mechanics/flow.rs`).

## What it asks of worlds

- **Matter joined across faces.** What touches only at edges or corners falls apart.
- **What is built stands at its material's strength.**
  Nothing is made stronger for having been generated.

## What it gets wrong

A flat face stands on the tops of the balls its contacts are,
and a nudge slides it into the hollows between them;
a group is rigid, so what is long and thin bends only where groups meet,
settles in more rounds than what is stout, and sways as if heavier;
what spins is carried round whole, so it does not pull on itself;
and a piece is rigid too:
a beam past its strength breaks whole, and nothing breaks within a piece.
Matter is carried for as long as its speed when the step began has it,
so what is struck hard may pass a cell in that step;
it is looked for `SLACK` of a cell farther, no more.
What breaks off something fast is at once carried as if it had moved alone.
A push crosses a rigid group in a step, however large:
only matter is held to the most speed.

Tried before, and not kept.
Cells as finite elements, a step solved over all their nodes at once,
by conjugate gradients with V-cycles over the octree:
about as fast, and nothing in it local.
Explicit steps, each spring pushing its cells for a round:
a round carries a push only a cell, at the speed of sound,
so it is microseconds long in wood,
and a post cut through took tens of times as long.
Positional steps (XPBD), each spring put right in turn:
a beam out of a wall sagged a hundred times too far.
Waking what moving matter is about to meet, a step ahead:
what woke was held by its neighbours asleep all the same, in more rounds.
