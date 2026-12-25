#include "all.h"

/* A loop that tests at the top goes through two branches each time around:
 * the test, and the jump back to it. With a copy of the test at the bottom it
 * is one, and the test can overlap with the end of the loop's body. This runs
 * before qbe makes the code SSA, so an instruction can simply be there twice.
 */
static void
rotate(Fn *fn)
{
	enum { Max = 16 }; /* instructions to copy */
	Blk *b, *h, *s;
	Phi *p;
	int n;

	fillcfg(fn);
	for (b=fn->start; b; b=b->link) {
		h = b->s1;
		if (b->jmp.type != Jjmp || h->id >= b->id)
			continue;
		if (h->jmp.type != Jjnz || h->phi || h->nins > Max)
			continue;
		addbins(&b->ins, &b->nins, h);
		b->jmp = h->jmp;
		b->s1 = h->s1;
		b->s2 = h->s2;
		for (n=0; n<2; n++) {
			s = n ? b->s2 : b->s1;
			if (n && s == b->s1)
				break;
			for (p=s->phi; p; p=p->link) {
				vgrow(&p->arg, ++p->narg);
				vgrow(&p->blk, p->narg);
				p->arg[p->narg-1] = phiarg(p, h);
				p->blk[p->narg-1] = b;
			}
		}
	}
}

static void
millet_abi0(Fn *fn)
{
	rotate(fn);
	elimsb(fn);
}

Target T_millet = {
	.name = "millet",
	/* no registers: spill() and rega() do not run */
	.abi0 = millet_abi0,
	.abi1 = millet_abi,
	.isel = millet_isel,
	.emitfn = millet_emitfn,
	.emitdat = millet_emitdat,
	.emitfin = millet_emitfin,
	.cansel = 1, /* pick */
};
