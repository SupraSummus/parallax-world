# Physics, a plan

What the worlds are to do, a model for it,
and what was measured on the way to it.
A plan: what the engine does is in [mechanics.md](mechanics.md).

## What is to happen

- **Wreckage.**
  A blast throws matter; what flies harms what it hits;
  a tree falling dents the ground.
- **Strength at large.**
  A great bridge or a building comes down, or a part of it,
  when what bears it is cut;
  a mine's roof falls in over a gallery dug too wide.
- **Small motion.**
  Branches in the wind, waves on water and across grass;
  a river running, mist driven over a ridge.

Three kinds of motion, unlike in what they ask:

| | lasts | reaches | is to be right | need not be |
|---|---|---|---|---|
| wreckage | a moment | about where it happens | momentum, the energy spent, where things land, about | the load a thing breaks at: it bears many times that |
| strength | hours standing, then a moment | a whole structure, down to the ground | which way weight goes, how near its strength each part is | how it moves, till something gives |
| small motion | always | all that is seen | how fast it sways, and how far | what parts or meets: nothing does |

## Where one law stands in the way

Mechanics is one law for the first kind, and finds the second by it:
what stands is what a motion comes to rest as.

- **What is rigid is matter as stiff as wood**, every voxel of it a point,
  and for its sake every step is solved for.
  It costs the most where the least is seen:
  wood strains a few thousandths before it breaks.
  In a blast in the forest the stiff points are a twentieth of all,
  and with them standing a third as many steps are taken
  ("What was measured").
- **The world at rest bears nothing**
  ([todo.md](todo.md), "What wakes is three rules of thumb").
  Whether a bridge stands with a pier cut, only waking all of it could say;
  so what wakes is guessed, and a tower cut through stands in the air.
- **What is hit is only pushed**:
  nothing says how hard a blow is on what stands.

## The model

One law still, of matter as it is in [mechanics.md](mechanics.md);
what changes is what is a point of it, and what is asked of it when.

1. **The world as generated is at rest**, and only what is off that is kept:
   edits, and what moved, as now.
   At rest is what does not change, not what does not move:
   a river running as generated is at rest.
2. **Matter is points only where it is soft.**
   Soil, leaves, what is broken: sound in them is slow,
   and a step with nothing to solve follows them (a tick, below).
   What is stiff is never a point for long.
   It stands, or it moves as a body:
   a rest space and how it lies, as what sleeps is kept now (`Body`),
   its mass, its middle and its inertia summed from its sites,
   so the same at every level.
   Where it is cut nearly through, or hit, that part of it is points
   for as long as it strains
   (adaptive rigidification, [reading.md](reading.md)),
   so a hinge still bends and breaks by the law.
3. **What stands knows what it bears.**
   The equilibrium of what stands still, about an edit,
   found on a thread of its own as light is settled:
   a step with no end, the same law with nothing moving.
   Coarse first, finer where a cell bears a share of its strength;
   coarse cells measured from finer, finding forces and never breaking
   ([statics.md](statics.md), "A world without structures").
   What bears more than it may wakes:
   that is what wakes, where `BUDGET`, `WIDE` and `SITES` guess.
   As generated, the world stands.
   Rock bears the column over it, which its ground's plan knows,
   and a gallery dug takes that off its walls:
   the deeper, the narrower it may be, and the thicker its pillars.
4. **A blow and a blast are one**: energy and momentum let go at a place.
   It wakes matter as far as that energy could break it,
   as a blast's gas does,
   and there the law does the rest, fine and for a moment.
   Far from the eye, by what adds up alone:
   so much broken, a hole of so much room, a heap.
5. **Small motion is a rule of place and time**, linear about rest,
   and only what is off it is kept, and dies away
   ([sway.md](sway.md)). Last.

They hand on to each other, and that is where what happens comes from:
an edit or a blow changes matter;
equilibrium is found again; what is overloaded wakes, and falls as bodies;
where it lands is a blow;
what comes to rest weighs on what it lies on.
A collapse that goes on is that loop, with no rule of its own.

What every part keeps is what adds up:
mass, momentum, the energy a blow has to spend.
That is also what is the same coarse as fine,
as strength is not ([statics.md](statics.md), "What was tried, and not kept").

## What was measured

A blast in the forest, voxels half a metre, half a second of it, on four threads
(`matter/examples/blast.rs`), three ways:

| | points | steps | a step | in all |
|---|---|---|---|---|
| as it is | 14 681 | 179 | 493 ms | 88 s |
| what is stiff standing (`soft`) | 13 975 | 63 | 493 ms | 31 s |
| and the rest by ticks (`ticks`) | 13 975 | 50, of 7 ticks | 142 ms | 7.1 s |

- **A few stiff points set the pace.**
  Wood, stone and sites that hold some of either:
  with them standing, steps are three times as long,
  each found in as many rounds.
  They would not stand, in the model, but move as bodies.
- **A step by ticks** (`Field::ticks`, in `matter/src/tick.rs`), an experiment,
  begins and ends as a step does, with the same law;
  only how the sites' speeds are found differs.
  A tick takes them from what the points bear as it begins,
  then pushes what meets apart.
  It is no longer than sound takes across a third of the way between sites,
  so only for matter soft enough:
  with wood in it, it is microseconds long.
  So nothing in the engine steps by ticks, till what is stiff is bodies.
- **Soil does by ticks what it does by steps**
  (`matter/src/tests.rs`, soil's tests both ways), nothing tuned for it:
  it flows down a slope past its friction's angle, and not short of it;
  gas under it throws it out and leaves a hole.
  A column of it slumps to a heap less steep than its friction,
  and lies, nearly,
  where steps leave one steeper than it, creeping still.
- **Most of a tick is not the law**:
  numbering the sites its points reach, and finding its pieces.

## What is not known

- **Bending in a coarse cell.**
  Its weakest cut is not how it bends
  ([statics.md](statics.md), "Edits, at every level"):
  a trunk thinner than a cell, cut most of the way through, stood.
- **How fast equilibrium about an edit is found**
  in something as large as a bridge.
- **Rubble where pieces meet**, which does not come to rest now
  ([todo.md](todo.md), "Mechanics"):
  if it never sleeps, nothing is handed back to what stands.

What comes next, and what ticks lack,
is in [todo.md](todo.md), "Mechanics".
