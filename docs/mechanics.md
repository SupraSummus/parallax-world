# Mechanics

Matter that stands, bends, breaks, falls and flows, by one law:
the crate `matter/`, which `native/src/mechanics.rs` drives.
A tree standing, cut and toppling, lying where it lands,
and ground torn up by a blast and thrown into the trees
are the same law at work, and nothing in it knows of trees, craters or bodies.
What is rigid is matter as stiff as wood;
a piece is matter that has not broken apart;
a heap is matter that has.
The lattice never moves, so the law is the same at any level of it.

## The law

Matter is points, a voxel each (`Point`), carried where they move.
The law acts at the lattice's sites, two voxels apart, which never move:
a step gathers the points' mass and momentum to the sites about them,
finds how fast the sites move as the step ends,
and hands each point back the speed about it, which carries it and strains it.
That is the material point method,
as MLS-MPM with APIC has it ([reading.md](reading.md), "The lattice still, matter flowing through it"):
the speed across a point is kept as well as its speed (`c`),
so what turns as a whole turns, and nothing of it is lost between sites.

A point is elastic within its material's strength, turned as it likes
(corotated linear elasticity).
What it bears is one function of the stress it would bear were it elastic (`bears`):
no more pull than it holds,
and no more shear than friction lets it for how hard it is pressed
(Drucker–Prager, as sand is);
of what it may bear, what is nearest.
Whole, it holds to its strength.
Taken past it, it is broken, for good, and holds only as it is pressed.
So a crack is wood broken, and ground torn up is soil broken,
a heap that slides and settles as sand does.
Matter knows no materials:
each point is of what its host says,
only density, stiffness, strength and friction (`Material`),
as a renderer is handed colours.
What should come of that, though nothing in it says so,
is measured against theory in `matter/src/tests.rs`.

Matter whole, and held on to across faces at rest, each side holding on to the other,
is a piece (`pieces`): a continuum, which may pull on itself.
What is broken is one piece of its own, a heap.
Each piece has speeds of its own at the sites it reaches
(as Bardenhagen's contact has it),
and two pieces meet where two of their voxels touch (`Meet`):
where the middle of either is within half a voxel of the other's cube (`apart`);
but not past an edge that the other's piece goes on beyond, or its own goes on back over:
the voxel next to it there meets flat on,
and what slides over a floor of voxels does not catch on their edges.
There they push each other and rub, but never pull.
So a cut parts what it cuts, however thin;
a post cut through drops down its kerf and stands on its stump;
and what lands on something does not stick to it.
A voxel stands still where a host says so (`Field::stand`):
that is the world about what moves,
and it is matter like any other, of a piece of its own that does not move:
what moves meets it as it meets what moves.
Matter holding on to it, whole, holds the sites about it still.

Friction is smooth, as IPC has it:
as much as it is pressed for any speed but the least, and sticking only as it creeps (`CREEP`).

## A step

A step is implicit (backward Euler),
so wood takes steps as long as matter moving lets it,
not the microseconds sound takes across a voxel of it.
Matter soft enough needs none of it:
a step by ticks (`Field::ticks`), an experiment, moves it by what it bears as each begins
([physics.md](physics.md), "What was measured").

What friction may bear is held, while the speeds are sought,
as it was pressed when the step began: each point's shear, each meet's rub.
Then the sites' speeds as the step ends are the least of one function of them,
which curves up everywhere:
what a point bears is the nearest of what it may, and a potential gives that;
so it does what holds two voxels apart, and what rubs them.
Without that hold it does not: friction has no potential
([reading.md](reading.md), "The lattice still, matter flowing through it").
So the least is sought downhill (`Field::step`):
the step solved as it is about the speeds so far (Newton's step),
and gone along as far as the function falls (`downhill`),
till little is left unbalanced.
Then friction bears what that presses it to,
and the least is sought again, till both hold.
From where nothing presses yet a solve finds the voxels that do a few at a time,
so the first takes all that have sunk to press.
What rubs is taken as stiff as it would be sliding as fast as it does so far:
never softer than it is, so the step falls all the way.
What the last solve did not slow by half slides on, as Newton's step has it:
dragged as hard however fast, and not stiff at all along its way.
A step whose solves run out (`SOLVES`) ends where least was left unbalanced.
Matter breaks as a step ends, not within it:
where it gives way the more it is strained, there is no least.

Each solve is by conjugate gradients (`System::solve`),
each round going by a cycle over the octree (`Levels`):
groups of eight sites of a piece, each moving as a rigid thing,
then groups of those, coarse to fine and back,
so that what is stiff and large moves at once however fine its sites.
A group's stiffness is the finer level's under its motions (Galerkin), never much softer:
a step keeps its levels till what they were made of strays by half.
Pieces stay apart up the octree while that makes fewer groups:
a piece broken off moves as one at once.

A point weighs the 27 sites about it, but a step strains it only as their affine part does.
Matter one cell thick could bend with nothing to stop it;
so a point holds the sites it reaches to its own motion, by a little of its stiffness
(`HOURGLASS`, hourglass control as finite elements have it):
whole, or broken and pressed, as grains pressed together hold each other.

A step is short enough that matter goes less than a site in it,
and turns or strains little (`CARRY`, `TURN`);
its speeds are found till what is left unbalanced at each site
is small beside what the step changes its momentum by, or what falling gives it
(`TOLERANCE`).

## A blast

A blast is energy let go at a point, and it is let go in two ways.
As gas (`Field::gas`, in `matter/src/gas.rs`),
it presses on the matter about it for as long as that holds it in,
loses the work it does, and leaks out where the matter opens.
All else is the law: let go under soil, it breaks what is over it,
throws that out and leaves a hole,
about as hard however long the steps are (`matter/src/tests.rs`).
As a kick (`Field::blast`), the matter about it is thrown out of it at once,
the faster the nearer, smoothly over a few sites at least:
what it hits is pushed, and breaks if it bears more than it may.
What a kick throws depends on how long the steps are;
yet it is the engine's blast still, which gas is too thin for at its levels
([todo.md](todo.md), "Mechanics").
`matter/examples/blast.rs` lets a kick go in the forest, and tells what it throws, fells and breaks.

## In the engine

A site that wakes is matter's from then on (`Site` in `native/src/mechanics.rs`),
by where it was at rest:
what it is, and, as it comes to rest, how it lies.
The world at rest is what was generated, less what was cut and what woke;
the lattice is told what to show of matter, and never read for it.
So what fell is cut, hit and felled again as it lies, site for site.

A rest space is sites as they were at rest, next to each other.
The world is one; a body that came off it keeps its own (`label`).
What bears holds on to what bears next to it in its rest space (`Field::joined`),
and nothing more is kept of what holds on to what:
a cut empties a site, and what falls leaves the world's rest space.
So a stack of blocks is not a trunk, nor two stones that land on each other one.

A cut (C) takes what the world shows where it cuts:
the world's own, or the site of matter's that shows there,
and the loose matter that goes with it.
It wakes what it loosens (`Field::loosened`):
what bears within `WIDE` of it,
and what would be free without that:
joined, across faces that hold, to fewer than `BUDGET` sites.
It wakes held by what it still holds on to, which stands still,
and matter's law there bears it or breaks:
a tree cut all but a hinge stands on it, or breaks it and falls.
A blast (E) is a stroke that takes nothing and lets energy go (`Field::strike`).
It wakes what bears about as far as its gas could press on anything,
the ball it would fill at the air's pressure (`matter::swells_to`),
and what that frees.
A post by it breaks and falls; the ground it throws none of ([todo.md](todo.md), "Mechanics").
What moves wakes what is free near it (`Field::free`), to be moved by what meets it;
its strength is not asked.
Each site of the world's woken is at rest where it is.
Of the world that stands still the field is told block by block,
as what moves comes near, and only of what has a face to meet.

Each site is of what the world made it of
([generators.md](generators.md), "Kinds and things"),
and a voxel of matter's of the mean of its sites',
as a coarser site is of its eight's (`Material::mixed`).

When all of it is balanced (`SETTLED`, in `matter/`),
or has been followed for long enough (`LONGEST`),
it sleeps (`Field::sleep`), and the field is kept no longer.
Each site keeps how its voxel lay: where, strained and turned how, broken or not.
Each piece of matter's is a body then (`Body`), and each broken voxel one alone:
of the world's rest space while it holds on to the world that stands,
as what a cut woke and left standing does; else of one of its own,
so that two things that stood in one cube and lie apart are two voxels of matter's.
A body sleeps till a cut or what moves comes near, and wakes whole, as it lay;
matter is only ever cut awake.

A motion is stepped at a level of its own:
the finest at which what first wakes into it is in `SITES` cubes.
A point is a cube of that level of a rest space, as full as its sites awake,
holding on across a face where any site of it does,
and lying as its sites do, carried as one.
What in a cube is joined to what wakes is woken with it.
A cube that stands is all of it still.
So a tree is no more work than a post:
cubes twice as large are an eighth as many.
The world shows it site by site all the same:
matter says which level-0 site at rest is at each level-0 site's middle (`Field::shown`),
each point's cube carried as it is turned,
and the site of matter's that stood there is shown where nothing stands.

Loose matter (leaves) is not simulated:
it goes with the site that bears nearest it, turned as that is,
shows where nothing that bears is, and is cut with it.

It runs on a thread of its own, with the world as that thread has it,
and shares each step with threads the host lends it (`Crew`):
what it finds is the same, to the last bit, however many there are.
The changes show when due:
each site the voxel at its middle, as often as it is told, not each step.
This thread alone tells the world of a cut, as of all that moves,
in the order it finds them:
so nothing found before a cut shows where it cut.
A cut while matter moves wakes into what is awake.

## What it asks of worlds

- **Matter joined across faces.** What touches only at edges or corners is pieces.
- **What is built stands at its material's strength.**
  Nothing is made stronger for having been generated.
- **What is built is hollow at level 0**, the level matter is of:
  walls round rooms, a floor to each storey, an attic under the roof,
  towers with floors up them (`building` in `worlds/src/valley/town.rs`).
  A solid house would weigh as much as a hill its size.

## What it gets wrong

A step is backward Euler's, and that damps what rings:
a wave in what is stiff, as long as a step or shorter, dies within a few.
A blast in soil that cannot break keeps almost none of its energy past a few hundredths of a second;
in soil that breaks, a sixth of it is left moving,
and what is thrown flies slower than it would.
What matters for a blast, momentum, it keeps exactly.

A blast's gas is no part of the law of matter: a rule beside it, tried on one crater,
with how it leaks set by hand (`matter/src/gas.rs`).

The sites carry no speed that differs across one:
a blast smaller than a few sites, or matter thinner than one, is felt as the sites have it.
Matter one cell thick, two points across, is about three quarters as stiff as it should be.
Two voxels meet where the middle of either is in the other's cube, not as two cubes:
a cube's corner on a face is met over the middle of the voxel under it,
but over the seam between two voxels it sinks a fifth of a voxel.
So a thing stands on its foot's middles, half a voxel in from its sides:
a post two voxels across and eight high, the world tilted under it, tips at 8°, not at 14°;
at a coarser level, a voxel a cube, the more so.

A level coarser, a point is a cube, and knows only how full it is,
and of what on average:
it weighs that much, but bears and meets as a whole cube,
as strong all through as the mean of wood and soil where it holds both,
and holds on across a face where any site of it does,
so a thin branch is as strong as a thick one.
What stands still in a cube that moves is not met,
and what sleeps there, when it wakes, is carried with the cube.
Stepped coarser than it last was, what broke apart within a cube is carried as one,
from the middle of where its parts lay.
How slow it is, and what it does not do yet,
is in [todo.md](todo.md), "Mechanics".

## Tried before, and not kept

In the engine:
matter that lay still given back to the lattice as its sites showed it,
each with a bit for each face it held on across,
and woken from them again.
What lay turned was a staircase of sites meeting at edges, which hold on to nothing:
a second fall took it apart, and each one cost it sites.

In `matter/`, what a solve is held to.
What it leaves unbalanced held small beside the sites' momentum:
a step shortens as matter speeds up, its pushes with it,
and past a speed they were all left out:
what fell faster than 8 m/s, at sites a quarter of a metre apart,
gained half of what it should,
and what met bounced less the finer it was stepped.
Beside each site's weight and the stress about it:
it fell as it should, and a tree felled took over forty times as long.
The error of the speeds held small by its energy, which a round of the solve finds:
a round a step for what falls,
but what meets pressed too hard or not at all,
and a block slid stopped at two fifths of its way.

How a step is found.
By guesses, at first:
how each point answered (bore, slid or parted) and which voxels pressed guessed,
the speeds solved for that, and guessed again till the guesses held.
Where much met or flowed they never did,
and nothing said how far off the last was.
Newton's steps with nothing to go down by,
what friction bears bounded by the pressure each finds,
each solved about the last till what it leaves unbalanced is small:
wood stood, fell and broke as it does,
but soil's steps swung, nearer balanced and further by turns, and a slope of it flowed uphill;
stepped half the way back wherever one left more unbalanced, they crept.
What is left unbalanced is nothing to go down by.
What meets taken from the speeds a step begins with:
a block that had bounced was stepped with no ground under it, and sank in.
Matter broken within the step, where a solve left it past its strength:
a blast threw a sixth more, not worth what a solve half done may break.
Every solve found closely: soil took five times the rounds, to end no nearer.
A solve as loose as the step before ended:
what came to rest took solves to be found closely again.
The stress of what slides kept whole from the step before, pushing unopposed:
where much broke, matter flew at hundreds of metres a second.

What rubs.
Friction as stiff as it is where it slides, with none along its way, as Newton's step has it,
for all that slides:
what slid and was to stop overshot,
the way back was cut short where the first voxel stuck,
and a beam lying still took a thousand rounds a step.
Friction never so, all of it as stiff as it would be sliding as fast as it does:
a tree of the forest landing slid on while its solves crept, a hundredth nearer each;
left far from balanced it broke where it lay, and never came to rest.
What friction may bear found anew once a step's first solve is done:
where voxels land, that solve has them pressed many times too hard,
and a block rocking back onto the ground stopped dead.
What friction may bear found anew at every solve, not once the least is found:
a block slid on a slope stopped short, and a heap stood too steep.

What meets.
Sites held where what touches what stands still reaches them:
matter hung a site's width over the ground and could not turn about an edge.
Pieces meeting at the sites they share, not at their points:
a post cut through hung over its stump, its kerf open.
What touches what stands still met as a ball meets a cube, what touches what moves as two balls:
two laws for one.
Voxels held apart before they touch, within a tenth of a voxel:
what slid caught on each edge of the voxels it slid onto.
Every edge of a voxel met, those within its piece too:
a block sliding over a floor was kicked up off it as it came onto each voxel, and hopped.
What has sunk let out a fifth of the way each step, however long the step:
the shorter the steps, the faster it was thrown out,
and soil going up went a third faster for one step a millionth of a second long.

What holds matter together.
What is broken held to its own motion as what is whole is (`HOURGLASS`), pressed or not:
a blast threw a quarter as much, its soil stuck together.
And never held so: a slope of soil flowing took three times the time to step.
One piece for all that moves, as plain MPM has it:
a post cut through, even with three layers of it broken, stood, held by the sites both reached.
A blast a sharp edge a couple of sites across: the first gather lost half of it.
Speeds kept by the points beyond what the sites carry (FLIP blended in):
energy kept that moved nothing, and wood that never quite came to rest.

What it costs.
A round led by the cycle and each site alone added,
applying the whole once, not three times:
a fifth faster for one tree felled and for a blast,
but three times the rounds for another.
A crew that handed a job over without a lock, in half the time:
a step was no faster.

The crate `flow/` before it (as it was last at commit `aa489f7`):
each site kept where the matter at its middle came from (a reference map),
beams on the faces between sites, explicit rules each local,
balanced in rounds over the octree's groups, a step as long as a most speed took across a site.
It cut, toppled and felled the forest's trees;
but every effect had a rule of its own: contacts as cubes overlapping, cracks as faces let go,
how full two cubes are as how far they sink into each other;
and nothing in it bore a blast, nor soil that flows.
Before it, sites that read how they were turned from their neighbours, with explicit steps
([#398](https://github.com/SupraSummus/parallax-world/pull/398)),
layers each mending the one before ([#413](https://github.com/SupraSummus/parallax-world/pull/413)),
and cells with a place of their own ([#409](https://github.com/SupraSummus/parallax-world/pull/409)),
as finite elements too: about as fast, and nothing in it local;
explicit steps, microseconds long in wood;
and positional steps (XPBD), with which a beam out of a wall sagged a hundred times too far.
The first model was tried in 2D, in Python (`scripts/flow/`).
