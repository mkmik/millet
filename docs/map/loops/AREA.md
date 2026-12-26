+++
title = "Loops"
band = "isa"
summary = "Overlapping the iterations of a loop, as DSPs do, without extra code around it"
+++

In a loop's steady state, one bundle can hold the store of iteration 1, the
add of iteration 2 and the load of iteration 3. DSPs have done this for a long
time. On a machine with registers it takes extra code before and after the
loop, and copies or unrolling for values that later iterations need. The Mill
needs none of that: the belt renames values by itself, and Nones stand in for
results that do not exist yet.

Millet can do this in loops written by hand: a result may land after a branch,
and `retire` stands in for the ones that do not exist yet
(t8y:/loops/pipelined). Still missing: loops with a belt of their own, values
from many iterations ago, and loops of one bundle.
