# Mechanics

Matter that moves, bends and breaks, on the voxels:
the crate `flow/`, which `native/src/mechanics.rs` drives.
The lattice never moves; matter flows through its sites,
and none of it has a place of its own.
A tree standing, cut and toppling, and lying where it lands are one model.
It is generic: it knows voxels, which of them stand still,
across which faces each holds on, and nothing of trees, nor of bodies.
Only what a cut loosens is computed, and what that meets, and only while it moves.
Where a world does not suit it, the world changes ("What it asks of worlds").

## The model

The world at rest (`Rest`) says which voxels hold matter,
which of it stands still, and across which faces it holds on.
A site that holds matter that moves keeps five things (`Site`):
which voxel at rest it is matter of;
where the matter at its middle came from, its place at rest;
how that matter is turned; how fast it moves; and how fast it turns.
Its matter is rigid about its middle,
and is what at rest holds on to its voxel directly, near it (`Field::mine`).
All else is read from those and the world at rest, each step.
How much matter a site has (`shares`) is how full it is of its own (`fill`),
not all or none: or what is one voxel thick falls apart at any turn.
Its shape is the world's at rest, so it never blurs;
and what has turned as a whole is a turned map,
which each site carries with no error.

There is one law between two voxels at rest.
Either they hold on to each other, and a beam bears it:
across each face of the lattice, between its two sites,
as much of the face as their matter holds on across (`faces`),
strained as the two disagree where its middle came from.
It is as stiff against sliding as along,
so it is alike however it is turned against the lattice;
a line of sites bends as beam theory has it,
and what turns as a whole strains nothing.
It is damped, what bends and not what moves as a whole.
Or they do not, and their matter may not overlap where it is now (`meets`):
no corner of one in the other, no edge of one across an edge of the other,
the two ways cubes come to overlap.
There they push apart, never pull,
and hold against sliding as far as friction lets them.
So a face stands on a face, and a voxel on another however it is dropped.
What is found already deep in other matter is pushed out of it slowly (`UNDO`):
pushed out in a step, it would keep the speed that took, and fly off.

A voxel is told how full of matter it is (`Voxel`), not where in it that is.
It weighs that much of a full one.
Two that meet may sink into each other by as much of a site
as would not be full of both, were their matter strewn evenly (`give`):
full voxels are cubes, and a full one sinks as far into another as that is empty.
Never half a site, though: deeper, a site could not tell the two apart.

What breaks is a face at rest: a beam past its strength,
and the faces it lies across hold on no more (`crack`).
That is all that makes other matter of the two sides.
A voxel's own matter never breaks, though several sites have it.

## A step

A step is implicit,
so wood takes steps as long as the law gives ("The most speed"),
not the 10⁻⁵ s an explicit step would want:
its end is where the beams and contacts, as they would be then,
leave nothing unbalanced.
That is found in rounds (`balance`), nothing solved over all sites at once.
The sites are grouped as the octree has them:
at each level, those of one cube that beams join, till a group is all that is joined.
A round goes over the levels, coarse to fine,
and each group moves as one rigid body by what is unbalanced on it:
so what spans many sites is moved by a group as large, not a site a round.
Before them, all that touches moves as one,
or things that meet in the air would each be moved as if the other stood.
A contact pushes and never pulls, so a group's move is found in tries,
each taken only as far as leaves the group less unbalanced.
So a move is never past where its group balances,
and rounds that end early leave matter as if heavier, never faster.
They end when no move would strain a beam much of what it bears.

Then matter moves.
What beams join is carried as one body, turned exactly:
carried along a line each, what turns would be strained by its turn squared.
And each site reads what is now at its middle from the sites it came from (`flow`),
each as rigid about itself.
A site holds whichever matter fills most of it,
but matter no site near would hold comes first, so none is left without a site.

## The most speed

There is a most speed, the world's (`MOST_SPEED` in `lattice/`):
nothing moves as fast, and nothing is cut off at it.
Matter keeps its momentum, and forces change it as ever:
the step long, by as much on what pushes as on what is pushed, without end.
The law is only how long, of a step, momentum carries matter for:
the faster, the shorter.
So what is slow moves as it would,
and what is fast ever nearer the most speed, never as fast.
All that is joined is carried for as long, as its fastest site has it,
since what is rigid moves as one.

A step is as long as the most speed takes across a site (`Field::dt`),
so nothing is carried as far as a site in one,
and what may meet in a step is known by where it is.
Sites are as far across as a host has them, and the law is the same at any size:
sites twice as far across are stepped half as often, and a post of them topples alike.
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

What a site shows holds on across a face
where its voxel and the next site's hold on to each other at rest, or are one
(`Field::joined` in `native/src/mechanics.rs`):
so what turned holds on to whichever neighbours it now faces.
What broke lets go; what only touches never holds on.

Generated matter holds on across every face:
the worlds give no bodies yet.
Edits keep the bits of the sites they change (`worldgen/src/edits.rs`).

## In the engine

A cut (C) wakes what it loosens (`View::loosened`):
what bears within `WIDE` of it,
and what would be free without that:
joined, across faces that hold, to fewer than `BUDGET` sites.
It wakes held by what it still holds on to, which stands still,
and flow's beams there bear it or break:
a tree cut all but a hinge stands on it, or breaks it and falls.
What moves wakes what is free near it (`View::free`), to be moved by what meets it;
its strength is not asked.
Each site woken is at rest where it is.
Of the world that stands still the field is told block by block,
as what moves comes near, and only of what has a face to meet.
What bears is all wood; the worlds give no materials.

A motion is stepped at a level of its own:
the finest at which what its first cut wakes is in `SITES` cubes.
A voxel of flow's is a cube of that level, as full as its sites woken,
moving as one and holding on across a face where any site of it does.
What in a cube is joined to what wakes is woken with it.
A cube that stands is as full as what stands in it.
So a tree is no more work than a post:
sites twice as far across are an eighth as many, stepped half as often.
The world shows it site by site all the same.
Flow says where the matter at each level-0 site's middle came from (`shown`),
of the level-0 sites that held matter,
and the site woken that stood there is shown where nothing stands:
what moves keeps its shape at any level.
What a level costs is that its cubes know only how full they are ("What it gets wrong").

Loose matter (leaves) is not simulated:
it goes with the voxel that bears nearest it, turned as that is,
and shows where nothing that bears is.

It runs on a thread of its own, with the world as that thread has it,
and the changes show when due:
each site the voxel at its middle, as often as it is told, not each step.
This thread alone tells the world of a cut, as of all that moves,
in the order it finds them:
so nothing found before a cut shows where it cut,
and a cut shows no sooner than this thread takes it.
When all of it has lain still for a while (`STILL`, `RESTS`),
or been followed for long enough (`LONGEST`),
it is the world's again as it shows, and the field is kept no longer,
nor its level.
So the world at rest is the world as it was when its matter began to move,
never older; a cut meanwhile wakes into what is awake.

## What it asks of worlds

- **Matter joined across faces.** What touches only at edges or corners falls apart.
- **What is built stands at its material's strength.**
  Nothing is made stronger for having been generated.

## What it gets wrong

A site's matter is counted by samples,
so a single voxel askew to the lattice weighs up to a tenth more or less as it turns.
A site is rigid, so matter bends only between sites,
and a beam sags as one a site or so longer would.
Matter is carried for as long as its speed when the step began has it,
and looked for `SLACK` of a site farther than that carries it, no more.
Where two things share a site, the site counts the one it holds:
pieces in a heap weigh less than they are.

A level coarser, a cube is one thing, and knows only how full it is.
Two that meet sink into each other as if their matter were strewn evenly.
Across a kerf, a full cube facing the empty part of another, that is right,
but short of half a site: a kerf of half a cube closes but for a tenth of one.
Where matter faces matter, as a branch lying on the ground,
the two sink into each other;
where empty faces empty, they sink too little.
And a cube holds on as its whole face does:
a thin branch is as strong as a thick one,
and a hinge thinner than a cube bears as all of the cube's face.
Two things woken in one cube move as one;
what stands still in a cube that moves is not met,
and what a later cut frees there stays where it is.
How slow it is, and what it does not do yet,
is in [todo.md](todo.md), "Mechanics".

## Tried before, and not kept

Sites that read how they are turned from their neighbours, with explicit steps
([#398](https://github.com/SupraSummus/parallax-world/pull/398)):
matter one thick has no neighbours to read it from, and was loose as soon as it moved.
A corner asked which voxel it is in at the lattice itself, not just inside its own matter:
it was found a voxel deep, and one crack burst a post.
A contact that pulled, at any time while a step was found: it made energy, and rubble flew.
Contacts that close taken to hold for the round:
rounds that ended early left speeds that broke what fell.
Each of two things that met moved as if the other stood:
a voxel that flew into a block stopped, and the block stayed.
The model was first tried in 2D, in Python (`scripts/flow/`).

Layers on this model, each added to mend the one before
([#413](https://github.com/SupraSummus/parallax-world/pull/413) has them):
the world drawn anew every so many steps,
each voxel that moved a site of its own along the lattice,
so that nothing reached farther back than a horizon;
matter asleep where a horizon moved none of it;
voxels drawn askew holding on across edges and corners;
and a level up, sites twice as far across for what was whole and alone,
the levels stepped as one.
Drawing anew wore what spun, and took apart what is one voxel thick;
what was asleep, hit, stayed asleep;
and what was stepped coarsely had to be stepped finer
wherever it met, bent past its strength, or was cut.

A coarser cube holding on across each face as much as its sites do,
all of that in one place:
a thin branch as strong as it is, not as its cube.
But what hangs on little is loaded slowly ([todo.md](todo.md), "Mechanics"):
softer branches kept a fallen tree moving till `LONGEST`,
and a post a metre square left on a site of it still stood.

Cells with a place of their own, rigid cubes that hop from site to site,
gathered into rigid pieces by the octree's groups, on threads
(`mechanics/`, [#409](https://github.com/SupraSummus/parallax-world/pull/409)):
ten times as fast on a tree of the forest.
A cell was a cube where it held on and a ball where it touched;
what turned moved its cells round in rings, each waiting for the next one's site;
and a piece broke whole, nothing within it.
Cells as finite elements, a step solved over all their nodes at once,
by conjugate gradients with V-cycles over the octree:
about as fast, and nothing in it local.
Explicit steps, each spring pushing its cells for a round:
a round carries a push only a cell, at the speed of sound,
so it is microseconds long in wood.
Positional steps (XPBD), each spring put right in turn:
a beam out of a wall sagged a hundred times too far.
