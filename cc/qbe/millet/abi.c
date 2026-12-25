#include "all.h"

/* The calling convention.
 *
 * - The first three arguments go on the belt. The rest, and everything after
 *   the `...` of a variadic call, go in memory: eight bytes each, the first
 *   one where the caller's stack pointer points.
 * - A function always returns one value, 0 if it has none to return. The
 *   belt moves by as much as a call returns, so an indirect call has to know
 *   that number without knowing the function.
 * - A struct is passed as a pointer to a copy. A function that returns one
 *   gets a pointer to the room for it as an extra first argument.
 * - A call to __sysN is not a call: it is the instruction `sys N`.
 * - The belt and the scratchpad are private to a call, so there is nothing
 *   to save, and no register to keep the stack pointer in. It lives in memory
 *   at SPcell. A function that needs a frame moves it down on entry and puts
 *   it back on return; one that does not never touches it.
 *
 * A frame, from its lowest address: `out` bytes for the arguments of the
 * calls it makes, then its local variables.
 */

Ref millet_sp;

static Ref sp0;       /* the stack pointer on entry */
static int64_t out;   /* bytes of arguments */
static int64_t frame; /* bytes of variables */
static int framed;    /* moves the stack pointer */
static int dyn;       /* alloca: moves it again, later */

int
millet_sys(Ref r, Fn *fn)
{
	Con *c;
	int n;

	if (rtype(r) == RCon) {
		c = &fn->con[r.val];
		if (c->type == CAddr && sscanf(str(c->sym.id), "__sys%d", &n) == 1)
			return n;
	}
	return -1;
}

static int64_t
room(int64_t sz, int al)
{
	int64_t off;

	off = (frame + al-1) & -al;
	frame = off + sz;
	return out + off;
}

/* a load or a store at base + off */
static void
mem(int op, int k, Ref r, Ref base, int64_t off, Fn *fn)
{
	Ref a;

	a = newtmp("abi", Kl, fn);
	if (isstore(op))
		emit(op, 0, R, r, a);
	else
		emit(op, k, r, a, R);
	emit(Oadd, Kl, a, base, getcon(off, fn));
}

static void
setsp(Ref r, Fn *fn)
{
	emit(Ostorel, 0, R, r, getcon(SPcell, fn));
}

static void
getsp(Ref r, Fn *fn)
{
	emit(Oload, Kl, r, getcon(SPcell, fn), R);
}

/* bytes of arguments in memory */
static int64_t
argmem(Ins *i0, Ins *call)
{
	Ins *i;
	int n, va;
	int64_t m;

	n = !req(call->arg[1], R);
	va = 0;
	m = 0;
	for (i=i0; i<call; i++)
		if (i->op == Oargv)
			va = 1;
		else if (va || n++ >= Nbelt)
			m += 8;
	return m;
}

static void
selcall(Fn *fn, Ins *i0, Ins *call)
{
	Ins *i;
	Ref belt[Nbelt], r, base;
	int cls[Nbelt], n, va;
	int64_t off;
	Typ *t;

	base = dyn ? newtmp("abi", Kl, fn) : millet_sp;
	n = 0;
	if (!req(call->arg[1], R)) {
		cls[n] = Kl;
		belt[n++] = call->to;
	}

	/* what goes on the belt */
	va = 0;
	for (i=i0; i<call; i++) {
		if (i->op == Oarge)
			err("env arguments are not supported on millet");
		if (i->op == Oargv) {
			va = 1;
			continue;
		}
		if (KBASE(i->cls) == 1)
			err(Nofp);
		if (i->op == Oargc)
			i->to = newtmp("abi", Kl, fn); /* the copy */
		if (!va && n < Nbelt) {
			cls[n] = i->cls;
			belt[n++] = i->op == Oargc ? i->to : i->arg[0];
		}
	}
	if (req(call->arg[1], R))
		emit(Ocall, call->cls, call->to, call->arg[0], R);
	else
		emit(Ocall, Kl, R, call->arg[0], R);
	while (n-- > 0)
		emit(Oarg, cls[n], R, belt[n], R);

	/* what goes in memory */
	n = !req(call->arg[1], R);
	va = 0;
	off = 0;
	for (i=i0; i<call; i++)
		if (i->op == Oargv)
			va = 1;
		else if (va || n++ >= Nbelt) {
			r = i->op == Oargc ? i->to : i->arg[0];
			mem(i->cls == Kw ? Ostorew : Ostorel, 0, r, base, off, fn);
			off += 8;
		}
	if (dyn && off)
		getsp(base, fn);

	for (i=i0; i<call; i++)
		if (i->op == Oargc) {
			t = &typ[i->arg[0].val];
			emit(Oblit1, 0, R, INT(t->size), R);
			emit(Oblit0, 0, R, i->arg[1], i->to);
			emit(Oadd, Kl, i->to, millet_sp,
				getcon(room(t->size, 1<<t->align), fn));
		}
	if (!req(call->arg[1], R)) {
		t = &typ[call->arg[1].val];
		emit(Oadd, Kl, call->to, millet_sp,
			getcon(room(t->size, 1<<t->align), fn));
	}
}

static void
selalloc(Fn *fn, Blk *b, Ins *i)
{
	Ref r0, r1, r2;
	int64_t sz;

	if (b == fn->start && isconbits(fn, i->arg[0], &sz)) {
		if (sz < 0 || sz >= INT_MAX-15)
			err("invalid alloc size %"PRId64, sz);
		emit(Oadd, Kl, i->to, millet_sp,
			getcon(room(sz, 4<<(i->op - Oalloc)), fn));
		return;
	}
	r0 = newtmp("abi", Kl, fn);
	r1 = newtmp("abi", Kl, fn);
	r2 = newtmp("abi", Kl, fn);
	emit(Oadd, Kl, i->to, r0, getcon(out, fn));
	setsp(r0, fn);
	emit(Oand, Kl, r0, r1, getcon(-16, fn));
	emit(Osub, Kl, r1, r2, i->arg[0]);
	getsp(r2, fn);
}

static void
selret(Fn *fn, Blk *b)
{
	if (!isret(b->jmp.type))
		return;
	if (framed)
		setsp(sp0, fn);
	if (b->jmp.type == Jretc) {
		emit(Oblit1, 0, R, INT(typ[fn->retty].size), R);
		emit(Oblit0, 0, R, b->jmp.arg, fn->retr);
		b->jmp.type = Jret0;
		b->jmp.arg = R;
	}
}

void
millet_abi(Fn *fn)
{
	Blk *b;
	Ins *i, *i0, *par;
	Ref p, q;
	int n, npar;
	int64_t sz, nstk;

	/* what kind of frame it needs */
	out = frame = framed = dyn = 0;
	for (b=fn->start; b; b=b->link)
		for (i=i0=b->ins; i<&b->ins[b->nins]; i++) {
			if (i->op == Ocall) {
				sz = argmem(i0, i);
				if (sz > out)
					out = sz;
				framed |= sz || !req(i->arg[1], R);
				if (millet_sys(i->arg[0], fn) == 0) {
					/* it does not come back */
					b->nins = i+1 - b->ins;
					b->jmp.type = Jhlt;
					b->jmp.arg = R;
					b->s1 = b->s2 = 0;
				}
			}
			framed |= isalloc(i->op) || i->op == Oargc;
			if (isalloc(i->op))
			if (b != fn->start || !isconbits(fn, i->arg[0], &sz))
				dyn = 1;
			if (!isarg(i->op))
				i0 = i + 1;
		}
	out = (out + 15) & -16;
	millet_sp = framed ? newtmp("sp", Kl, fn) : R;
	sp0 = newtmp("sp", Kl, fn);

	for (par=fn->start->ins; par<&fn->start->ins[fn->start->nins]; par++)
		if (!ispar(par->op))
			break;
	npar = par - fn->start->ins;
	if (fn->retty >= 0) {
		fn->retr = newtmp("abi", Kl, fn);
		npar++;
	}
	nstk = npar > Nbelt ? npar - Nbelt : 0;

	/* the start block last: only then is the size of the frame known */
	b = fn->start;
	do {
		if (!(b = b->link))
			b = fn->start;
		curi = &insb[NIns];
		selret(fn, b);
		for (i=&b->ins[b->nins]; i!=b->ins && i!=par;)
			switch ((--i)->op) {
			default:
				emiti(*i);
				break;
			case Oalloc4:
			case Oalloc8:
			case Oalloc16:
				selalloc(fn, b, i);
				break;
			case Ocall:
				for (i0=i; i0>b->ins && isarg((i0-1)->op); i0--)
					;
				selcall(fn, i0, i);
				i = i0;
				break;
			case Ovastart:
				p = newtmp("abi", Kl, fn);
				emit(Ostorel, 0, R, p, i->arg[0]);
				emit(Oadd, Kl, p, sp0, getcon(8*nstk, fn));
				break;
			case Ovaarg:
				p = newtmp("abi", Kl, fn);
				q = newtmp("abi", Kl, fn);
				emit(Ostorel, 0, R, q, i->arg[0]);
				emit(Oadd, Kl, q, p, getcon(8, fn));
				emit(Oload, i->cls, i->to, p, R);
				emit(Oload, Kl, p, i->arg[0], R);
				break;
			}
		if (b != fn->start)
			idup(b, curi, &insb[NIns]-curi);
	} while (b != fn->start);

	/* parameters and the frame */
	n = npar;
	for (i=par; i!=b->ins;) {
		--i;
		if (i->op == Opare)
			err("env parameters are not supported on millet");
		if (--n >= Nbelt)
			mem(Oload, i->cls, i->to, sp0, 8*(n-Nbelt), fn);
	}
	if (framed) {
		sz = (out + frame + 15) & -16;
		setsp(millet_sp, fn);
		emit(Oadd, Kl, millet_sp, sp0, getcon(-sz, fn));
	}
	if (framed || nstk || fn->vararg)
		getsp(sp0, fn);
	n = npar;
	for (i=par; i!=b->ins;) {
		--i;
		if (--n < Nbelt)
			emit(Opar, i->cls, i->to, R, R);
	}
	if (fn->retty >= 0)
		emit(Opar, Kl, fn->retr, R, R);
	idup(b, curi, &insb[NIns]-curi);

	if (debug['A']) {
		fprintf(stderr, "\n> After ABI lowering:\n");
		printfn(fn, stderr);
	}
}
