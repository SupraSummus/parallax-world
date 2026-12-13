# Reading

Work by others near ours: physics on a voxel lattice, at many levels, that breaks.
Gathered in December 2026, mostly from abstracts and project pages;
_(read)_ marks what was read whole.
No one was found who lets matter flow through a fixed lattice,
breaks it and coarsens it at once, let alone in a world without end:
this gives pieces, not an architecture.
What to try is in [todo.md](todo.md).

## A coarse cell is pieces, not whole

What [statics.md](statics.md) did in `gather.rs`, and `matter/` does not yet
([mechanics.md](mechanics.md), "What it gets wrong").

- Molino, Bao, Fedkiw, [A virtual node algorithm](https://doi.org/10.1145/1015706.1015734) (2004):
  an element a crack parts is copied, a copy to each piece of matter in it.
- Wang, Jiang, Schroeder, Teran, [adaptive virtual nodes](https://math.ucdavis.edu/~jteran/papers/WJST14.pdf) (2014):
  the same on an adaptive grid: flags per element, pieces found,
  copies stitched across faces.
- Nesme, Kry, Jeřábková, Faure, [composite elements](https://www.cs.mcgill.ca/~cg/projects/composite/composite.pdf) (2009) _(read)_:
  an octree of hexahedra, a coarse cell to each piece of the finer cells' matter,
  joined only where finer matter crosses the face;
  mass and stiffness condensed from the level below, so a cut cell is softer.
- Dick, Georgii, Westermann, [cuts on a hexahedral multigrid](https://www.cs.cit.tum.de/fileadmin/w00cfj/cg/Research/Publications/2011/Hexahedral_Multigrid_Approach/TVCG11Cutting.pdf) (2011):
  cut coarse cells copied, the hierarchy updated only along the cut;
  gluing parted matter into one coarse cell spoils convergence.
- Patterson, Mitchell, Sifakis, [lattice deformers](https://pages.cs.wisc.edu/~sifakis/papers/nonlinear_lattice_deformer.pdf) (2012):
  fingers move apart only where a layer of empty voxels parts them; the same flaw.

## Strength does not average as mass does

- Strang, maximal flow through a domain (1983):
  what a region bears is bounded by its weakest cut.
  Never stronger for less matter;
  blind to bending, which depends on the cut's arm.
  Statics' beams bear their weakest cut ([statics.md](statics.md), "The model").
- Bažant's crack band ([Cedolin & Bažant](https://store.astm.org/stp28308s.html));
  peridynamics ([Seleson and others](https://arxiv.org/html/2602.12061v1)):
  for a coarse element to spend the right energy breaking,
  its strength must fall as its size to the −1/2.
  Coarse cells of the same strength are too strong by √(2^l).
- Gitman, Askes, Sluys (2007):
  for a material that softens, a representative volume may not exist.

## Lattices that break, at many levels

- Kawai's rigid-body-spring model (1978);
  Bolander and others, rigid-body-spring networks
  ([as Itasca has them](https://docs.itascacg.com/pfc700/common/contactmodel/rbsn/doc/manual/cmspringnetwork.html)):
  rigid cells, springs on the faces they share.
  `flow/`'s beams were this, on the cubic lattice, and sway's are;
  as stiff across as along, it is alike however turned, with ν = 0,
  the network's own, which Itasca corrects to a ν wanted.
  Sway is its small motion ([sway.md](sway.md)).
- Potyondy, Cundall, a bonded-particle model for rock (2004):
  a bond that bears pull, push and moment, broken, is a contact
  that only pushes and holds by friction:
  one law for what holds on and what only touches.
- Schlangen, van Mier, [the Delft lattice model](https://link.springer.com/doi/10.1007/BF02472449) (1992):
  beams that bear tension, shear and moment,
  brittle in tension, removed one by one;
  near statics' model. Beams oriented at random matched experiments best.
- Quasicontinuum for lattices: full detail only near a crack's tip.
  Beex, Peerlings, Geers ([2011](https://orbilu.uni.lu/bitstream/10993/17430/1/BeexPeerlingsGeers2011.pdf), [2014](https://orbilu.uni.lu/handle/10993/17426));
  Rokoš and others, [with damage](https://arxiv.org/abs/1604.04754) and [extended](https://arxiv.org/abs/1612.03876) (2017),
  who coarsen again behind the crack, and warn that refining frees elastic energy.
- Every adaptive scheme found keeps coarse levels elastic, never breaking:
  they only say where to go finer, as load against strength passes a threshold.
  Rokoš 2017, a bond's energy, 0.5;
  Eliáš 2016 ([Mašek, Květoň, Eliáš 2023](https://arxiv.org/abs/2306.15547)), a cell's stress, 0.7,
  the step thrown away and taken again finer;
  [Ongaro and others](https://link.springer.com/article/10.1007/s10704-023-00709-8) (2023), peridynamics in dynamics, 0.9;
  [Rezakhani, Zhou, Cusatis](https://arxiv.org/abs/1702.00695) (2017), 1.0.

## Groups of the octree moved rigidly

How `flow/`'s rounds balanced a step (`balance`), and how `matter/`'s cycles precondition one.

- Gräser, Kornhuber, [multigrid for obstacle problems](https://opus4.kobv.de/opus4-matheon/files/511/5266_matheon_graeser_kornhuber_obstacle.pdf) (2009) _(read)_:
  `balance`'s rounds were projected multilevel relaxation.
  A coarse group touching a closed contact cannot move,
  so settling spreads a site a round;
  truncated coarse moves (all but into the contact) and a warm start help.
- Gräser, Sander, [TNNMG](https://arxiv.org/abs/1709.04992) (2019):
  rounds decide which contacts close,
  one linear V-cycle with them held, then a line search;
  converges from any start.
- [Tai, Xu](https://www.ams.org/mcom/2002-71-237/S0025-5718-01-01311-4/) (2002):
  convergence wants each move to lower the step's energy,
  not how unbalanced it is.
- [Smoothed aggregation](https://arxiv.org/pdf/2202.09056):
  a coarse space of aggregates, each with its six rigid motions;
  a piece broken off needs its own, or the cycles multiply.
  `matter/`'s groups are these, by the octree, a piece's apart from another's.
- Mercier-Aubin, Kry, Winter, Levin, [adaptive rigidification](https://history.siggraph.org/?p=117845) (2022);
  [Servin, Wang](https://arxiv.org/abs/1510.01507), adaptive model reduction:
  what does not deform is made rigid, or joined to what it rests on,
  with hysteresis,
  so one piece rocking wakes only itself.
  Mercier-Aubin, Kry (2024), a solver in layers of such groups, coarse to fine:
  the nearest to `balance` found, its groups from strain rate, not the octree.
- [Guendelman, Bridson, Fedkiw](https://www.cs.ubc.ca/~rbridson/docs/rigid_bodies.pdf) (2003), shock propagation:
  a stack settled in one pass up from the ground.
- [Augmented VBD](https://graphics.cs.utah.edu/research/projects/avbd/Augmented_VBD-SIGGRAPH25_RTL.pdf) (2025):
  warm-started, a stack of 40 settles in 4 iterations.

## The lattice still, matter flowing through it

What [mechanics.md](mechanics.md) does: `matter/` is the material point method;
`flow/` was a reference map.

- Hu and others, [MLS-MPM](https://yzhu.io/publication/mpmmls2018siggraph/paper.pdf) (2018);
  Jiang and others, [APIC](https://www.math.ucla.edu/~jteran/papers/JSSTS15.pdf) (2015):
  points carried through a fixed grid, each keeping how its speed changes across it,
  so nothing turning is lost between the grid and the points. `matter/`'s step.
- Jiang and others, [the MPM course](https://www.seas.upenn.edu/~cffjiang/research/mpmcourse/mpmcourse.pdf) (2016) _(read)_:
  corotated elasticity, implicit steps by Newton and conjugate gradients, plasticity by return mapping.
- Klár and others, [Drucker–Prager elastoplasticity for sand](https://www.math.ucla.edu/~jteran/papers/KGPSJT16.pdf) (2016):
  broken matter as sand, its shear bounded by friction times its pressure, no pull.
- Bardenhagen, Brackbill, Sulsky, [contact in MPM](https://doi.org/10.1016/S0045-7825(99)00334-6) (2000):
  a velocity field for each body at the nodes, pushing and rubbing, never pulling.
  `matter/`'s pieces, met where their points are rather than at shared nodes.
- Li and others, [IPC](https://ipc-sim.github.io/) (2020):
  friction smoothed to a drag that sticks only as it creeps, lagged across Newton's steps.
- Belytschko and others, hourglass control (1984):
  modes an element's few points do not strain, held by a little stiffness.
- Fei, Guo, Jiang, [easing dissipation and ringing in MPM](https://arxiv.org/abs/2104.02908) (2021):
  FLIP blended into APIC keeps energy the grid loses; tried, it kept energy that moved nothing.
- Li, Li, Jiang, [inelasticity for optimization time integration](https://doi.org/10.1145/3528223.3530072) (2022):
  plasticity by return mapping gives a step no function to be the least of;
  theirs is made to have one, for sand, snow and metal.
  `matter/` holds what friction may bear over a solve, to the same end.
- Castro, Permenter, Han, [a convex formulation of compliant contact](https://arxiv.org/abs/2110.10107) (2021);
  Zong and others, [the same for MPM against rigid bodies](https://arxiv.org/abs/2403.13783) (2024):
  contact and friction as the least of one convex function, sought by Newton's steps along which it is searched exactly.
  The step `matter/` takes, friction lagged where theirs is made convex.
- Larionov and others, [implicit frictional dynamics with soft constraints](https://arxiv.org/abs/2211.10618) (2022):
  it is friction lagged, not friction smoothed, that slips where it should stick.
- Cao and others, [compressible flow, shock waves and fracturing solids](https://doi.org/10.1145/3519595) (2022):
  air as a field on the grid the points are gathered to, pressing them and pressed by them;
  what a blast's gas would be, and wind.

- Kamrin, Rycroft, Nave, [the reference map technique](https://www.math.mcgill.ca/jcnave/papers/elasticity.pdf) (2012):
  each node of a fixed grid keeps where its matter came from, as `Site` does,
  strain read from that by differences.
- Rycroft and others, [many bodies](https://arxiv.org/abs/1810.03015) (2020) _(read)_:
  a site keeps a few (body, map, share), so two things may share it;
  one shared velocity kept bodies from parting.
  Fracture is their open goal;
  no reference map with fracture or adaptivity was found.
- [Valkov and others](https://arxiv.org/abs/1409.6183) (2015):
  a body's shape read through the map from its shape at rest, as ours is.
- Levin and others, [Eulerian solids with contact](https://www.cs.ubc.ca/paper/eulerian-solid-simulation-contact) (2011);
  Fan and others, [Eulerian-on-Lagrangian](https://www.cs.ubc.ca/~yefan/EoL_preprint.pdf) (2013):
  rigid motion carried exactly, only what is off it read from the grid.
- Yin, Mercier, Nave, [characteristic maps](https://arxiv.org/abs/1309.2731):
  |det ∇ξ − 1| shows where a map shows matter twice or not at all.
- Hu and others, [CPIC](https://par.nsf.gov/servlets/purl/10088895) (2018):
  a node and a particle trade only on the same side of a cut.
- Wolper and others, [AnisoMPM](https://par.nsf.gov/servlets/purl/10180979) (2020):
  strength by the direction of a grain, for wood.
- Gao and others, [adaptive GIMP](https://www.math.ucla.edu/~cffjiang/research/agimp/AGIMP.pdf) (2017);
  Bird and others, [an implicit octree MPM](https://arxiv.org/abs/2606.09275) (2026).

## A coarse element's stiffness

For [todo.md](todo.md)'s cell from the continuum.

- Kharevych and others, [numerical coarsening](https://history.siggraph.org/?p=108809) (2009);
  Chen, Levin, Matusik, Kaufman, [dynamics-aware](https://people.csail.mit.edu/desaic/projects/desdyn.html) (2017):
  a coarse element fitted so its lowest modes are the fine structure's.
- Grinspun, Krysl, Schröder, [CHARMS](https://history.siggraph.org/?p=118412) (2002):
  levels of detail by refining the basis, not splitting elements.

## Rigid between events

- Müller, Dorsey, McMillan, [deformation and fracture of stiff materials](https://graphics.cs.yale.edu/node/176) (2001);
  Bao, Hong, Teran, Fedkiw, [fracturing rigid materials](https://math.ucdavis.edu/~jteran/papers/BHTF07.pdf) (2007):
  what is stiff moves as rigid bodies;
  where they meet, a quasi-static analysis finds the stress, and what breaks.
  Wood strains a few thousandths before it breaks:
  what moves is rigid, and stress matters only where it is loaded.

## Trees that sway

- Moore, Maguire, [natural sway frequencies](https://link.springer.com/doi/10.1007/s00468-003-0295-6) (2004), [and crowns](https://napier-repository.worktribe.com/output/252179/natural-sway-frequencies-and-damping-ratios-of-trees-influence-of-crown-structure) (2005):
  a conifer sways at a rate as its diameter over its height squared,
  a beam out of the ground; damped less than 0.05 of critical.
- Jackson and others, [an architectural understanding](https://pubmed.ncbi.nlm.nih.gov/31164076/) (2019):
  the beam holds for conifers, not for broadleaves, whose branches sway too.

## In games

- Teardown: voxels as rigid bodies, a prototype of structural integrity.
- NVIDIA Blast, [its stress solver](https://nvidia-omniverse.github.io/PhysX/blast/docs/api/extensions/ext_stress.html):
  bonds of prefractured chunks, broken by the stress they bear.
