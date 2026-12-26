#include "all.h"

/* Rewrites every instruction into ones that Millet has, one for one. What
 * comes out works on whole 64-bit values, so the class of a temporary no
 * longer means anything.
 *
 * A `w` temporary holds its 32 bits in the low half of a 64-bit value, and
 * anything in the upper half. add, sub, mul, shl, and, or, xor do not care:
 * their low 32 bits come out right. The instructions that do care get their
 * operands extended first, unless `ext` says that they already are. Millet
 * has no instruction for that, it takes two shifts.
 */

enum {
	Sx = 1, /* the value is its low 32 bits, sign-extended */
	Zx = 2, /* the same, zero-extended */
};

typedef struct Def Def;

/* what an instruction needs to know about its operands; made before the
 * first one is rewritten */
struct Def {
	uchar ext;
	uint bid;
	uint nuse;
	Ref base; /* defined as base + off */
	int64_t off;
	Ref ext32; /* defined as this `w`, extended */
	Ref test; /* defined as test == 0, or != 0 */
	int neg;  /* == */
	int k;    /* class of test */
};

static Def *def;
static int ndef;

static int
fits(int64_t v, int bits)
{
	return -(1ll << (bits-1)) <= v && v < 1ll << (bits-1);
}

static int
extof(Ref r, int k, Fn *fn)
{
	int64_t v;

	if (rtype(r) == RTmp)
		return (int)r.val < ndef ? def[r.val].ext : 0;
	if (!isconbits(fn, r, &v))
		return 0;
	if (k == Kw)
		v = (int32_t)v;
	return (v == (int32_t)v ? Sx : 0) | (v == (uint32_t)v ? Zx : 0);
}

/* what is known about the result of an instruction */
static int
extins(Ins *i, Fn *fn)
{
	int a, b, ck, cc;
	int64_t n;

	if (iscmp(i->op, &ck, &cc))
		return Sx|Zx;
	a = extof(i->arg[0], i->cls, fn);
	b = extof(i->arg[1], i->cls, fn);
	if (!isconbits(fn, i->arg[1], &n))
		n = 0;
	n &= i->cls == Kw ? 31 : 63;
	switch (i->op) {
	case Oloadub:
	case Oloaduh:
	case Oextub:
	case Oextuh:
		return Sx|Zx;
	case Oload:
		return i->cls == Kw ? Sx : 0;
	case Oloadsb:
	case Oloadsh:
	case Oloadsw:
	case Oextsb:
	case Oextsh:
	case Oextsw:
		return Sx;
	case Oloaduw:
	case Oextuw:
		return Zx;
	case Ocopy:
		return a;
	case Osel1:
	case Oor:
	case Oxor:
		return a & b;
	case Oand:
		if (a == (Sx|Zx) || b == (Sx|Zx))
			return Sx|Zx;
		return (a & b) | ((a | b) & Zx);
	case Osar:
		return i->cls == Kl || a == (Sx|Zx) ? a : Sx;
	case Oshr:
		if (n > (i->cls == Kw ? 0 : 32))
			return Sx|Zx;
		if (i->cls == Kw || n == 32)
			return Zx;
		return a & Zx ? a : 0;
	case Odiv:
	case Orem:
		return i->cls == Kw ? Sx : 0;
	case Oudiv:
	case Ourem:
		return i->cls == Kw ? Zx : 0;
	}
	return 0;
}

static void
filldef(Fn *fn)
{
	Blk *b;
	Phi *p;
	Ins *i;
	Def *d;
	uint n;
	int t, e, k, c, chg;
	int64_t v;

	ndef = fn->ntmp;
	def = alloc(ndef * sizeof def[0]);
	for (t=0; t<ndef; t++) {
		def[t].ext = Sx|Zx; /* until shown otherwise */
		def[t].nuse = fn->tmp[t].nuse;
	}
	for (b=fn->start; b; b=b->link)
		for (i=b->ins; i<&b->ins[b->nins]; i++) {
			if (rtype(i->to) != RTmp)
				continue;
			d = &def[i->to.val];
			d->bid = b->id;
			if (i->op == Oextsw || i->op == Oextuw)
				d->ext32 = i->arg[0];
			if (rtype(i->arg[0]) != RTmp
			|| !isconbits(fn, i->arg[1], &v))
				continue;
			if (i->op == Oadd && i->cls == Kl) {
				d->base = i->arg[0];
				d->off = v;
			}
			if (iscmp(i->op, &k, &c))
			if ((c == Cieq || c == Cine) && v == 0) {
				d->test = i->arg[0];
				d->neg = c == Cieq;
				d->k = k;
			}
		}
	do {
		chg = 0;
		for (b=fn->start; b; b=b->link) {
			for (p=b->phi; p; p=p->link) {
				e = Sx|Zx;
				for (n=0; n<p->narg; n++)
					e &= extof(p->arg[n], p->cls, fn);
				chg |= def[p->to.val].ext != e;
				def[p->to.val].ext = e;
			}
			for (i=b->ins; i<&b->ins[b->nins]; i++)
				if (rtype(i->to) == RTmp) {
					e = extins(i, fn);
					chg |= def[i->to.val].ext != e;
					def[i->to.val].ext = e;
				}
		}
	} while (chg);
}

/* Instructions are emitted last one first: the functions below are called
 * after the instruction that uses their result was emitted. */

/* a constant as the 64-bit value to use for it; others as they are */
static Ref
arg(Ref r, int k, Fn *fn)
{
	int64_t v;

	if (req(r, UNDEF))
		return CON_Z;
	if (k == Kw && isconbits(fn, r, &v))
		return getcon((int32_t)v, fn);
	return r;
}

/* r << 32 */
static Ref
upper(Ref r, Fn *fn)
{
	Ref t;
	int64_t v;

	if (isconbits(fn, r, &v))
		return getcon((uint64_t)v << 32, fn);
	t = newtmp("isel", Kl, fn);
	emit(Oshl, Kl, t, r, getcon(32, fn));
	return t;
}

/* `op` is Osar or Oshr: to = the low `bits` bits of r, extended, then shifted
 * right by n */
static void
extend(int op, Ref to, Ref r, int bits, int n, Fn *fn)
{
	Ref t;

	t = newtmp("isel", Kl, fn);
	emit(op, Kl, to, t, getcon(64-bits+n, fn));
	emit(Oshl, Kl, t, r, getcon(64-bits, fn));
}

/* a `w` operand, extended */
static Ref
word(Ref r, int want, Fn *fn)
{
	Ref t;
	int64_t v;

	r = arg(r, Kw, fn);
	if (isconbits(fn, r, &v))
		return getcon(want == Sx ? v : (int64_t)(uint32_t)v, fn);
	if (extof(r, Kw, fn) & want)
		return r;
	t = newtmp("isel", Kl, fn);
	extend(want == Sx ? Osar : Oshr, t, r, 32, 0, fn);
	return t;
}

/* a `w` or `l` operand that only has to be zero when its value is */
static Ref
truth(Ref r, int k, Fn *fn)
{
	r = arg(r, k, fn);
	if (k == Kw && !extof(r, k, fn))
		r = upper(r, fn);
	return r;
}

/* base + offset, for the offset field of a load (11 bits) or a store (13) */
static Ref
addr(Ref r, int bits, Blk *b, Fn *fn)
{
	Def *d;
	Mem *m;
	int64_t off;

	r = arg(r, Kl, fn);
	off = 0;
	while (rtype(r) == RTmp && (int)r.val < ndef) {
		d = &def[r.val];
		if (req(d->base, R) || !fits(off + d->off, bits))
			break;
		/* do not keep one more value alive for it */
		if (d->bid != b->id && d->nuse > 1 && !req(d->base, millet_sp))
			break;
		r = d->base;
		off += d->off;
	}
	if (off == 0)
		return r;
	vgrow(&fn->mem, ++fn->nmem);
	m = &fn->mem[fn->nmem-1];
	*m = (Mem){.base = r, .offset = {.type = CBits, .bits.i = off}};
	return MEM(fn->nmem-1);
}

static int
log2of(Ref r, Fn *fn)
{
	int64_t v;
	int n;

	if (isconbits(fn, r, &v))
		for (n=0; n<63; n++)
			if (v == 1ll << n)
				return n;
	return -1;
}

/* Signed division by 2^n takes 17 cycles or more with a `div`, 4 without: a
 * negative number needs 2^n - 1 added to round towards zero. */
static void
seldiv(Ins i, int n, Fn *fn)
{
	Ins *i0, *i1;
	Ref r, sum, sign, low, t;

	sum = newtmp("isel", Kl, fn);
	sign = newtmp("isel", Kl, fn);
	low = newtmp("isel", Kl, fn);
	if (i.op == Odiv)
		emit(Osar, Kl, i.to, sum, getcon(n, fn));
	else {
		t = newtmp("isel", Kl, fn);
		emit(Osub, Kl, i.to, t, low);
		emit(Oand, Kl, t, sum, getcon((1ll << n) - 1, fn));
	}
	emit(Oadd, Kl, sum, R, low);
	i0 = curi;
	emit(Oshr, Kl, low, sign, getcon(64-n, fn));
	emit(Osar, Kl, sign, R, getcon(63, fn));
	i1 = curi;
	r = i.cls == Kw ? word(i.arg[0], Sx, fn) : arg(i.arg[0], Kl, fn);
	i0->arg[0] = r;
	i1->arg[0] = r;
}

static void
selcmp(Ins i, int k, int c, Fn *fn)
{
	static struct {
		int op;
		char swap, sign;
	} tbl[NCmpI] = {
		[Cieq]  = {Oceql, 0, 0},  [Cine]  = {Ocnel, 0, 0},
		[Cisge] = {Ocslel, 1, 1}, [Cisgt] = {Ocsltl, 1, 1},
		[Cisle] = {Ocslel, 0, 1}, [Cislt] = {Ocsltl, 0, 1},
		[Ciuge] = {Oculel, 1, 0}, [Ciugt] = {Ocultl, 1, 0},
		[Ciule] = {Oculel, 0, 0}, [Ciult] = {Ocultl, 0, 0},
	};
	Ins *i0;
	int n, e;

	n = tbl[c].swap;
	emit(tbl[c].op, Kl, i.to,
		arg(i.arg[n], k, fn), arg(i.arg[!n], k, fn));
	if (k == Kl)
		return;
	/* Sign extension keeps the order of unsigned numbers, too. If that is
	 * not what both operands have, compare them in the upper half: one
	 * shift each instead of two. */
	i0 = curi;
	e = extof(i0->arg[0], k, fn) & extof(i0->arg[1], k, fn);
	if (e & Sx || (e & Zx && !tbl[c].sign))
		return;
	i0->arg[0] = upper(i0->arg[0], fn);
	i0->arg[1] = upper(i0->arg[1], fn);
}

static void
selshift(Ins i, Fn *fn)
{
	Ins *i0;
	Ref r, t;
	int want, bits;
	int64_t n;

	want = i.op == Oshr ? Zx : Sx;
	bits = i.cls == Kw ? 32 : 64;
	if (isconbits(fn, i.arg[1], &n)) {
		n &= bits - 1;
		if (bits == 64 && i.op == Oshl && n < 32)
		if (rtype(i.arg[0]) == RTmp && (int)i.arg[0].val < ndef) {
			/* an array index: the shift is part of the extension */
			r = def[i.arg[0].val].ext32;
			want = def[i.arg[0].val].ext & Sx ? Sx : Zx;
			if (rtype(r) == RTmp && !req(r, R) && !(extof(r, Kw, fn) & want)) {
				t = newtmp("isel", Kl, fn);
				emit(want == Sx ? Osar : Oshr, Kl, i.to, t, getcon(32-n, fn));
				emit(Oshl, Kl, t, r, getcon(32, fn));
				return;
			}
			want = Sx;
		}
		if (bits == 32 && i.op != Oshl)
		if (rtype(i.arg[0]) == RTmp)
		if (!(extof(i.arg[0], Kw, fn) & want)) {
			extend(i.op, i.to, i.arg[0], 32, n, fn);
			return;
		}
		i.arg[1] = getcon(n, fn);
	}
	emit(i.op, Kl, i.to, i.arg[0], i.arg[1]);
	i0 = curi;
	if (bits == 32 && rtype(i.arg[1]) == RTmp) {
		/* Millet shifts by the amount mod 64 */
		i0->arg[1] = newtmp("isel", Kl, fn);
		emit(Oand, Kl, i0->arg[1], i.arg[1], getcon(31, fn));
	}
	if (bits == 32 && i.op != Oshl)
		i0->arg[0] = word(i.arg[0], want, fn);
	else
		i0->arg[0] = arg(i.arg[0], i.cls, fn);
}

static void
sel(Ins i, Blk *b, Fn *fn)
{
	Ins *i0;
	int k, c, n;

	if (i.op == Onop || i.op == Odbgloc)
		return;
	if (KBASE(i.cls) == 1)
		err(Nofp);
	for (n=0; n<2; n++) {
		k = argcls(&i, n);
		if (!req(i.arg[n], R) && (k == Ks || k == Kd))
			err(Nofp);
	}
	if (iscmp(i.op, &k, &c)) {
		selcmp(i, k, c, fn);
		return;
	}
	k = i.cls;
	i.cls = Kl;
	switch (i.op) {
	case Omul:
		for (n=0; n<2; n++)
			if ((c = log2of(i.arg[n], fn)) >= 0) {
				i.cls = k;
				i.op = Oshl;
				i.arg[0] = i.arg[!n];
				i.arg[1] = getcon(c, fn);
				selshift(i, fn);
				return;
			}
		/* fall through */
	case Oadd:
		if (i.op == Oadd && req(i.arg[1], CON_Z)) {
			emit(Ocopy, Kl, i.to, i.arg[0], R);
			break;
		}
		/* fall through */
	case Osub:
	case Oand:
	case Oor:
	case Oxor:
	case Osel1:
		emit(i.op, Kl, i.to, arg(i.arg[0], k, fn), arg(i.arg[1], k, fn));
		break;
	case Oneg:
		emit(Osub, Kl, i.to, CON_Z, arg(i.arg[0], k, fn));
		break;
	case Oshl:
	case Oshr:
	case Osar:
		i.cls = k;
		selshift(i, fn);
		break;
	case Odiv:
	case Orem:
		n = log2of(arg(i.arg[1], k, fn), fn);
		if (n >= 0) {
			i.cls = k;
			if (n > 0)
				seldiv(i, n, fn);
			else {
				emit(Ocopy, Kl, i.to, CON_Z, R);
				i0 = curi;
				if (i.op == Odiv)
					i0->arg[0] = k == Kw ? word(i.arg[0], Sx, fn)
						: arg(i.arg[0], k, fn);
			}
			break;
		}
		/* fall through */
	case Oudiv:
	case Ourem:
		emiti(i);
		i0 = curi;
		c = i.op == Odiv || i.op == Orem ? Sx : Zx;
		for (n=0; n<2; n++)
			i0->arg[n] = k == Kw ? word(i.arg[n], c, fn)
				: arg(i.arg[n], k, fn);
		break;
	case Oextsw:
	case Oextuw:
		c = i.op == Oextsw ? Sx : Zx;
		if (rtype(i.arg[0]) == RCon || extof(i.arg[0], Kw, fn) & c)
			emit(Ocopy, Kl, i.to, word(i.arg[0], c, fn), R);
		else
			extend(c == Sx ? Osar : Oshr, i.to, i.arg[0], 32, 0, fn);
		break;
	case Oextsb:
	case Oextsh:
		extend(Osar, i.to, arg(i.arg[0], Kw, fn),
			i.op == Oextsb ? 8 : 16, 0, fn);
		break;
	case Oextub:
	case Oextuh:
		emit(Oand, Kl, i.to, arg(i.arg[0], Kw, fn),
			getcon(i.op == Oextub ? 0xff : 0xffff, fn));
		break;
	case Ocopy:
	case Oarg:
		emit(i.op, Kl, i.to, arg(i.arg[0], k, fn), R);
		break;
	case Ocall:
	case Opar:
		emiti(i);
		break;
	case Osel0:
		emiti(i);
		i0 = curi;
		i0->arg[0] = truth(i.arg[0], Kw, fn);
		break;
	default:
		if (isload(i.op)) {
			if (i.op == Oload && k == Kw)
				i.op = Oloadsw;
			i.arg[0] = addr(i.arg[0], 11, b, fn);
			emiti(i);
		} else if (isstore(i.op)) {
			i.arg[0] = arg(i.arg[0], i.op == Ostorel ? Kl : Kw, fn);
			i.arg[1] = addr(i.arg[1], 13, b, fn);
			emiti(i);
		} else
			err("instruction %s is not supported on millet",
				optab[i.op].name);
	}
}

static void
seljmp(Blk *b, Fn *fn)
{
	Def *d;
	Blk *s;
	Ref r;
	int k;

	switch (b->jmp.type) {
	case Jretw:
		b->jmp.arg = arg(b->jmp.arg, Kw, fn);
		break;
	case Jretl:
		b->jmp.arg = arg(b->jmp.arg, Kl, fn);
		break;
	case Jrets:
	case Jretd:
		err(Nofp);
	case Jjnz:
		/* a branch can test for zero and for non-zero */
		k = Kw;
		r = b->jmp.arg;
		while (rtype(r) == RTmp && (int)r.val < ndef) {
			d = &def[r.val];
			if (req(d->test, R))
				break;
			if (d->neg) {
				s = b->s1;
				b->s1 = b->s2;
				b->s2 = s;
			}
			r = d->test;
			k = d->k;
		}
		b->jmp.arg = truth(r, k, fn);
	}
}

/* An edge from a block with two exits to one with phis gets a block of its
 * own, where the phis' values can be put in place. emit.c leaves out those
 * that have nothing to do. */
static void
splitedges(Fn *fn)
{
	Blk *b, *e, *s, **ps;
	Phi *p;
	uint n;

	for (b=fn->start; b; b=b->link) {
		if (b->jmp.type != Jjnz)
			continue;
		if (b->s1 == b->s2) {
			b->jmp.type = Jjmp;
			b->jmp.arg = R;
			b->s2 = 0;
			continue;
		}
		for (n=0; n<2; n++) {
			ps = n ? &b->s2 : &b->s1;
			s = *ps;
			if (!s->phi)
				continue;
			e = newblk();
			e->name = strf(PFn, "%s_%s", b->name, s->name);
			e->jmp.type = Jjmp;
			e->loop = b->loop < s->loop ? b->loop : s->loop;
			e->s1 = s;
			e->link = b->link;
			b->link = e;
			fn->nblk++;
			*ps = e;
			for (p=s->phi; p; p=p->link)
				p->blk[phiargn(p, b)] = e;
		}
	}
}

static void
count(Ref r, int d, uint *n, Fn *fn)
{
	if (rtype(r) == RMem)
		r = fn->mem[r.val].base;
	if (rtype(r) == RTmp)
		n[r.val] += d;
}

/* what folding addresses and tests has left without a use */
static void
dropdead(Fn *fn)
{
	Blk *b;
	Phi *p;
	Ins *i;
	uint a, *n;
	int chg;

	n = alloc(fn->ntmp * sizeof n[0]);
	for (b=fn->start; b; b=b->link) {
		for (p=b->phi; p; p=p->link)
			for (a=0; a<p->narg; a++)
				count(p->arg[a], 1, n, fn);
		for (i=b->ins; i<&b->ins[b->nins]; i++) {
			count(i->arg[0], 1, n, fn);
			count(i->arg[1], 1, n, fn);
		}
		count(b->jmp.arg, 1, n, fn);
	}
	do {
		chg = 0;
		for (b=fn->start; b; b=b->link)
			for (i=&b->ins[b->nins]; i!=b->ins;) {
				--i;
				if (rtype(i->to) != RTmp || n[i->to.val])
					continue;
				if (i->op == Ocall || i->op == Opar)
					continue;
				count(i->arg[0], -1, n, fn);
				count(i->arg[1], -1, n, fn);
				*i = (Ins){.op = Onop};
				chg = 1;
			}
	} while (chg);
}

void
millet_isel(Fn *fn)
{
	Blk *b;
	Ins *i;
	Phi *p;
	uint n;

	filldef(fn);
	for (b=fn->start; b; b=b->link) {
		for (p=b->phi; p; p=p->link) {
			if (KBASE(p->cls) == 1)
				err(Nofp);
			for (n=0; n<p->narg; n++)
				p->arg[n] = arg(p->arg[n], p->cls, fn);
		}
		curi = &insb[NIns];
		seljmp(b, fn);
		for (i=&b->ins[b->nins]; i!=b->ins;)
			sel(*--i, b, fn);
		idup(b, curi, &insb[NIns]-curi);
	}
	splitedges(fn);
	dropdead(fn);

	if (debug['I']) {
		fprintf(stderr, "\n> After instruction selection:\n");
		printfn(fn, stderr);
	}
}
