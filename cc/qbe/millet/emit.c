#include "all.h"
#include <stdarg.h>

/* Prints `.gm` code.
 *
 * qbe's blocks become EBBs. Inside an EBB the output just names values, and
 * `mspec` keeps them within reach on the belt. Between EBBs a value travels
 * in one of two ways:
 *
 * - on the belt, if it is one of the few that the next EBB takes as its entry
 *   values. A `conform` before the branch puts them in order. It has room for
 *   six, and a branch and the code after it share one `conform`.
 * - in the scratchpad, in a slot of its own (its home). It is written once,
 *   where the value is made (for a phi: at the end of every block that leads
 *   to it), and read in each EBB that needs it.
 *
 * carry() picks the values that are used soonest for the belt. droplate()
 * takes those off again that would have to be read from their home first on
 * every way in.
 *
 * A block that only the one printed right before it leads to does not start
 * an EBB: the code goes on, with everything that is on the belt.
 *
 * Each function is walked more than once: the first times find out which
 * values need a home, the last one prints.
 */

enum {
	Ncarry = 6,    /* what `conform` can list */
	Nhome  = 48,   /* scratchpad slots for homes; mspec uses the rest */
	Far    = 1000000, /* the distance of a use after the loop */
};

typedef struct Ebb Ebb;
typedef struct Edge Edge;
typedef struct Obj Obj;

struct Ebb {
	int carry[Ncarry]; /* temporaries that arrive on the belt, b0 first */
	int n;
	int nin;   /* edges that lead here */
	int freq;  /* how often they are taken, guessed */
	int late[Ncarry]; /* how often a value was not on the belt then */
	int *next; /* temporary -> how far away its next use is */
};

struct Edge {
	Blk *to;
	Ref arg[Ncarry]; /* the values for the entry of `to` */
	int n;
};

static Fn *fn;
static Obj *self;    /* fn */
static Ebb *ebb;     /* by block id */
static uchar *onb;   /* temporary -> it is on the belt */
static uchar *conb;  /* the same for constants */
static Ref con32;
static int *known;   /* temporary -> the one whose name it is known by */
static int *home;    /* temporary -> scratchpad slot; -1: none, needs one if
                      * `printing` is not set */
static int printing;

/* ---- output ------------------------------------------------------------ */

static char *buf;
static size_t len, cap;

static void
out(char *s, ...)
{
	va_list ap;
	size_t n;

	va_start(ap, s);
	n = vsnprintf(0, 0, s, ap);
	va_end(ap);
	if (len + n + 1 > cap) {
		cap = 2 * (len + n + 1);
		buf = realloc(buf, cap);
		if (!buf)
			die("out of memory");
	}
	va_start(ap, s);
	vsnprintf(buf + len, n + 1, s, ap);
	va_end(ap);
	len += n;
}

/* Functions and data are kept as text until all of them are known: only then
 * do data have addresses. A reference to a symbol is written as RefMark, its
 * name, RefMark, the offset, RefMark. */

enum { RefMark = 1 };

struct Obj {
	char *name;
	char *label;   /* the name to print, no other function has it */
	char *text;
	int file;      /* of the input files, where it is defined */
	int export;    /* the other files see it */
	int isfn;
	int npar;      /* of a function */
	int64_t align, size, addr; /* of data */
	int live;
	Obj *link;
};

static Obj *objs, **lastobj = &objs;

static char *
bare(char *s)
{
	char *r;
	size_t n;

	n = strlen(s);
	r = emalloc(n + 1);
	if (s[0] == '"' && n >= 2)
		memcpy(r, s + 1, n - 2);
	else
		memcpy(r, s, n);
	return r;
}

/* what a name stands for in one of the input files */
static Obj *
findobj(char *name, int file)
{
	Obj *o, *other;

	other = 0;
	for (o=objs; o; o=o->link)
		if (strcmp(o->name, name) == 0) {
			if (o->file == file)
				return o;
			if (o->export && !other)
				other = o;
		}
	return other;
}

static Obj *
newobj(char *name, int export)
{
	Obj *o;
	int n;

	name = bare(name);
	n = 0;
	for (o=objs; o; o=o->link)
		if (strcmp(o->name, name) == 0) {
			if (o->file == inputno)
				err("$%s is defined twice", name);
			n++;
		}
	o = emalloc(sizeof *o);
	o->name = name;
	o->label = name;
	if (n) {
		o->label = emalloc(strlen(name) + 16);
		sprintf(o->label, "%s.f%d", name, n);
	}
	o->file = inputno;
	o->export = export;
	*lastobj = o;
	lastobj = &o->link;
	return o;
}

static void
settext(Obj *o)
{
	o->text = emalloc(len + 1);
	if (len)
		memcpy(o->text, buf, len);
}

static void
outsym(char *name, int64_t off)
{
	name = bare(name);
	out("%c%s%c%"PRId64"%c", RefMark, name, RefMark, off, RefMark);
	free(name);
}

/* ---- values ------------------------------------------------------------ */

static void
outref(Ref r)
{
	if (rtype(r) == RCon)
		out("%%c%d", r.val);
	else
		out("%%t%d", known[r.val]);
}

static void need(Ref);

/* what `con` can hold */
static int
fits(int64_t v)
{
	return -(1<<23) <= v && v < 1<<23;
}

static void
constant(Ref r)
{
	char name[32];
	Con *c;
	int64_t v;
	int n;

	c = &fn->con[r.val];
	if (c->type == CAddr) {
		out("    con ");
		outsym(str(c->sym.id), c->bits.i);
		out(" -> c%d\n", r.val);
		return;
	}
	v = c->bits.i;
	for (n=0; n<63 && v && !((v >> n) & 1); n++)
		;
	if (fits(v))
		out("    con %"PRId64" -> c%d\n", v, r.val);
	else if (n >= 32 && fits(v >> 32)) {
		/* most times there is a 32 on the belt */
		need(con32);
		out("    con %"PRId64" -> c%dv\n    shl %%c%dv, ",
			v>>32, r.val, r.val);
		outref(con32);
		out(" -> c%d\n", r.val);
	} else if (fits(v >> n))
		out("    con %"PRId64" -> c%dv\n"
			"    con %d -> c%dn\n"
			"    shl %%c%dv, %%c%dn -> c%d\n",
			v>>n, r.val, n, r.val, r.val, r.val, r.val);
	else {
		/* `con` has 24 bits: a longer one comes from memory */
		sprintf(name, ".Lcon.%"PRIx64, (uint64_t)v);
		out("    con ");
		outsym(name, 0);
		out(" -> c%da\n"
			"    load %%c%da, 0, 8, zero, 3 -> c%d ; %"PRId64"\n",
			r.val, r.val, r.val, v);
	}
}

static int
onbelt(Ref r)
{
	return rtype(r) == RCon ? conb[r.val] : onb[r.val];
}

/* put a value on the belt if it is not there */
static void
need(Ref r)
{
	int t;

	switch (rtype(r)) {
	case RCon:
		if (!conb[r.val])
			constant(r);
		conb[r.val] = 1;
		break;
	case RTmp:
		t = r.val;
		if (onb[t])
			break;
		if (!printing)
			home[t] = 0;
		assert(home[t] >= 0);
		out("    fill s%d -> t%d\n", home[t], t);
		known[t] = t;
		onb[t] = 1;
		break;
	}
}

/* a value was made: write it to its home */
static void
made(int t)
{
	onb[t] = 1;
	if (home[t] >= 0)
		out("    spill s%d, %%t%d\n", home[t], known[t]);
}

/* ---- control flow ------------------------------------------------------ */

static int
carried(Blk *b, int t)
{
	int n;

	for (n=0; n<ebb[b->id].n; n++)
		if (ebb[b->id].carry[n] == t)
			return 1;
	return 0;
}

static Phi *
phiof(Blk *b, int t)
{
	Phi *p;

	for (p=b->phi; p; p=p->link)
		if ((int)p->to.val == t)
			return p;
	return 0;
}

/* a phi of `b` whose value goes to its home on the edges that lead to `b` */
static int
stored(Blk *b, Phi *p)
{
	return bshas(b->in, p->to.val) && !carried(b, p->to.val);
}

static int
empty(Blk *b)
{
	uint n;

	for (n=0; n<b->nins; n++)
		if (b->ins[n].op != Onop)
			return 0;
	return !b->phi && b->jmp.type == Jjmp && b != fn->start;
}

/* Nothing to do in this block: the ones that lead to it can go on to the
 * next. Of a loop of empty blocks, one has to stay. */
static int
skipped(Blk *b)
{
	Phi *p;

	if (!empty(b) || (b->s1->id <= b->id && empty(b->s1)))
		return 0;
	for (p=b->s1->phi; p; p=p->link)
		if (stored(b->s1, p))
			return 0;
	return 1;
}

/* the block that is printed after this one */
static Blk *
after(Blk *b)
{
	uint n;

	for (n=b->id+1; n<fn->nblk; n++)
		if (!skipped(fn->rpo[n]))
			return fn->rpo[n];
	return 0;
}

static Edge
edge(Blk *b, Blk *s)
{
	Edge e;
	Phi *p;
	int n;

	while (skipped(s)) {
		b = s;
		s = s->s1;
	}
	e.to = s;
	e.n = ebb[s->id].n;
	for (n=0; n<e.n; n++) {
		p = phiof(s, ebb[s->id].carry[n]);
		e.arg[n] = p ? phiarg(p, b) : TMP(ebb[s->id].carry[n]);
	}
	return e;
}

/* The two ways out of a block with a conditional branch: `t` is where the
 * branch goes, `f` where it goes on. Returns 1 if the branch is taken when
 * the condition is zero. */
static int
exits(Blk *b, Edge *t, Edge *f)
{
	Edge e;
	Blk *nx;

	*t = edge(b, b->s1);
	*f = edge(b, b->s2);
	nx = after(b);
	/* a branch that carries nothing leaves the belt alone */
	if (t->to == nx || (f->to != nx && t->n > 0 && f->n == 0)) {
		e = *t;
		*t = *f;
		*f = e;
		return 1;
	}
	return 0;
}

/* `z` with those of `a` that are not in it */
static int
join(Ref *z, int n, Ref *a, int na)
{
	int i, j;

	for (i=0; i<na; i++) {
		for (j=0; j<n; j++)
			if (req(z[j], a[i]))
				break;
		if (j == n)
			z[n++] = a[i];
	}
	return n;
}

/* What the `conform` before a conditional branch lists. What the way on takes
 * can also be read after the branch, so `have` leaves out the values that
 * would have to be read just for that. */
static int
joined(Blk *b, Edge *t, Edge *f, Ref z[2*Ncarry+1], int have)
{
	int n, k;

	if (t->n == 0)
		return 0;
	for (n=0; n<t->n; n++)
		z[n] = t->arg[n];
	for (k=0; k<f->n; k++)
		if (!have || onbelt(f->arg[k]))
			n = join(z, n, &f->arg[k], 1);
	return join(z, n, &b->jmp.arg, 1);
}

/* ---- what travels on the belt ------------------------------------------ */

static int
nextuse(Blk *b, int t)
{
	return ebb[b->id].next[t];
}

static void
usedat(int *next, Ref r, int n)
{
	if (rtype(r) == RMem)
		r = fn->mem[r.val].base;
	if (rtype(r) == RTmp)
		next[r.val] = n;
}

/* for every block, how many instructions away each value's next use is */
static void
fillnext(void)
{
	Blk *b, *s, **ps;
	Phi *p;
	Ins *i;
	int *d, *old, t, n, x, chg;

	for (n=0; n<(int)fn->nblk; n++) {
		ebb[n].next = alloc(fn->ntmp * sizeof(int));
		for (t=0; t<fn->ntmp; t++)
			ebb[n].next[t] = INT_MAX/2;
	}
	d = alloc(fn->ntmp * sizeof d[0]);
	do {
		chg = 0;
		for (n=fn->nblk-1; n>=0; n--) {
			b = fn->rpo[n];
			for (t=0; t<fn->ntmp; t++)
				d[t] = INT_MAX/2;
			for (ps=(Blk*[]){b->s1, b->s2, 0}; (s=*ps); ps++) {
				for (t=Tmp0; bsiter(s->in, &t); t++) {
					x = nextuse(s, t);
					if (s->loop < b->loop && x < Far)
						x += Far;
					if (x < d[t])
						d[t] = x;
				}
				for (p=s->phi; p; p=p->link) {
					d[p->to.val] = INT_MAX/2;
					usedat(d, phiarg(p, b), 0);
				}
			}
			for (t=0; t<fn->ntmp; t++)
				if (d[t] < INT_MAX/2)
					d[t] += b->nins;
			usedat(d, b->jmp.arg, b->nins);
			for (i=&b->ins[b->nins]; i!=b->ins;) {
				--i;
				if (rtype(i->to) == RTmp)
					d[i->to.val] = INT_MAX/2;
				usedat(d, i->arg[0], i - b->ins);
				usedat(d, i->arg[1], i - b->ins);
			}
			old = ebb[n].next;
			for (t=0; t<fn->ntmp; t++)
				if (d[t] < old[t]) {
					old[t] = d[t];
					chg = 1;
				}
		}
	} while (chg);
}

static void
drop(Blk *b, int t)
{
	Ebb *e;
	int n, m;

	e = &ebb[b->id];
	for (n=m=0; n<e->n; n++)
		if (e->carry[n] != t)
			e->carry[m++] = e->carry[n];
	e->n = m;
}

/* `t` is only used after a loop that leads to `b`, not in the loop: taking it
 * along would cost something each time around */
static int
passenger(Blk *b, int t)
{
	Blk *p;
	uint n;

	for (n=0; n<b->npred; n++) {
		p = b->pred[n];
		while (empty(p) && p->npred == 1)
			p = p->pred[0];
		if (p->loop > b->loop && bshas(p->in, t) && nextuse(p, t) >= Far)
			return 1;
	}
	return 0;
}

static void
carry(void)
{
	Blk *b, *to;
	Edge x[2];
	Ref z[2*Ncarry+1];
	Ebb *e;
	int t, n, i, j, worst, chg;

	/* the ones used soonest; not those that only pass through a loop */
	for (n=1; n<(int)fn->nblk; n++) {
		b = fn->rpo[n];
		e = &ebb[n];
		for (t=Tmp0; bsiter(b->in, &t); t++) {
			if (nextuse(b, t) >= Far || passenger(b, t))
				continue;
			for (i=e->n; i>0; i--)
				if (nextuse(b, e->carry[i-1]) <= nextuse(b, t))
					break;
			if (i == Ncarry)
				continue;
			if (e->n < Ncarry)
				e->n++;
			for (j=e->n-1; j>i; j--)
				e->carry[j] = e->carry[j-1];
			e->carry[i] = t;
		}
	}

	/* both sides of a branch and its condition have to fit */
	do {
		chg = 0;
		for (n=0; n<(int)fn->nblk; n++) {
			b = fn->rpo[n];
			if (b->jmp.type != Jjnz || skipped(b))
				continue;
			for (;;) {
				exits(b, &x[0], &x[1]);
				if (joined(b, &x[0], &x[1], z, 0) <= Ncarry)
					break;
				to = 0;
				t = worst = -1;
				for (i=0; i<2; i++)
					for (j=0; j<x[i].n; j++) {
						e = &ebb[x[i].to->id];
						if (nextuse(x[i].to, e->carry[j]) > worst) {
							to = x[i].to;
							t = e->carry[j];
							worst = nextuse(to, t);
						}
					}
				drop(to, t);
				chg = 1;
			}
		}
	} while (chg);
}

static void
countedges(void)
{
	Blk *b;
	uint n;

	for (n=0; n<fn->nblk; n++)
		ebb[n].nin = 0;
	for (n=0; n<fn->nblk; n++) {
		b = fn->rpo[n];
		if (skipped(b))
			continue;
		if (b->s1)
			ebb[edge(b, b->s1).to->id].nin++;
		if (b->s2)
			ebb[edge(b, b->s2).to->id].nin++;
	}
}

/* ---- homes ------------------------------------------------------------- */

static void
clash(BSet *live, int t, BSet *with)
{
	int u;

	for (u=Tmp0; bsiter(live, &u); u++)
		if (u != t && home[u] >= 0 && home[t] >= 0) {
			bsset(&with[t], u);
			bsset(&with[u], t);
		}
}

/* two values can share a home if they are never alive at the same time */
static void
fillhomes(void)
{
	BSet *with, live[1];
	Blk *b;
	Phi *p;
	Ins *i;
	int t, u, k, arg;
	uint n;
	bits used;

	with = alloc(fn->ntmp * sizeof with[0]);
	for (t=0; t<fn->ntmp; t++)
		if (home[t] >= 0)
			bsinit(&with[t], fn->ntmp);
	bsinit(live, fn->ntmp);
	for (n=0; n<fn->nblk; n++) {
		b = fn->rpo[n];
		for (p=b->phi; p; p=p->link)
			clash(b->in, p->to.val, with);
		bscopy(live, b->out);
		if (rtype(b->jmp.arg) == RTmp)
			bsset(live, b->jmp.arg.val);
		for (i=&b->ins[b->nins]; i!=b->ins;) {
			--i;
			if (rtype(i->to) == RTmp) {
				bsclr(live, i->to.val);
				clash(live, i->to.val, with);
			}
			for (k=0; k<2; k++) {
				arg = -1;
				if (rtype(i->arg[k]) == RTmp)
					arg = i->arg[k].val;
				if (rtype(i->arg[k]) == RMem)
				if (rtype(fn->mem[i->arg[k].val].base) == RTmp)
					arg = fn->mem[i->arg[k].val].base.val;
				if (arg >= 0)
					bsset(live, arg);
			}
		}
	}
	for (t=Tmp0; t<fn->ntmp; t++) {
		if (home[t] < 0)
			continue;
		used = 0;
		for (u=Tmp0; bsiter(&with[t], &u) && u<t; u++)
			used |= BIT(home[u]);
		for (k=0; k<Nhome && (used & BIT(k)); k++)
			;
		/* ponytail: the scratchpad is all there is; spill to the
		 * frame in memory when a real program gets here */
		if (k == Nhome)
			err("$%s has more than %d values alive across blocks, "
				"too many for the scratchpad", fn->name, Nhome);
		home[t] = k;
	}
}

/* ---- instructions ------------------------------------------------------ */

static char *opname[NOp] = {
	[Oadd] = "add", [Osub] = "sub", [Omul] = "mul",
	[Odiv] = "div", [Orem] = "rem", [Oudiv] = "divu", [Ourem] = "remu",
	[Oand] = "and", [Oor] = "or", [Oxor] = "xor",
	[Oshl] = "shl", [Oshr] = "shr", [Osar] = "sar",
	[Oceql] = "eq", [Ocnel] = "ne",
	[Ocsltl] = "lt", [Ocslel] = "le", [Ocultl] = "ltu", [Oculel] = "leu",
	[Oloadsb] = "1, sign", [Oloadub] = "1, zero",
	[Oloadsh] = "2, sign", [Oloaduh] = "2, zero",
	[Oloadsw] = "4, sign", [Oloaduw] = "4, zero", [Oload] = "8, zero",
	[Ostoreb] = "1", [Ostoreh] = "2", [Ostorew] = "4", [Ostorel] = "8",
};

static void
outaddr(Ref r)
{
	Mem *m;

	if (rtype(r) == RMem) {
		m = &fn->mem[r.val];
		outref(m->base);
		out(", %"PRId64, m->offset.bits.i);
	} else {
		outref(r);
		out(", 0");
	}
}

static void
needaddr(Ref r)
{
	need(rtype(r) == RMem ? fn->mem[r.val].base : r);
}

static void
call(Ins *i, Ref *arg, int n)
{
	int k, sys;

	for (k=0; k<n; k++)
		need(arg[k]);
	sys = millet_sys(i->arg[0], fn);
	if (sys >= 0) {
		out("    sys %d", sys);
		for (k=0; k<n; k++) {
			out(", ");
			outref(arg[k]);
		}
	} else {
		if (rtype(i->arg[0]) == RCon) {
			out("    call ");
			outsym(str(fn->con[i->arg[0].val].sym.id), 0);
		} else {
			need(i->arg[0]);
			out("    calli ");
			outref(i->arg[0]);
		}
		/* the last one lands on b0 */
		while (n-- > 0) {
			out(", ");
			outref(arg[n]);
		}
	}
	if (!req(i->to, R)) {
		out(" -> t%d\n", i->to.val);
		known[i->to.val] = i->to.val;
		made(i->to.val);
	} else
		out(rtype(i->arg[0]) == RCon ? "\n" : " -> 1\n");
}

static void
instructions(Blk *b)
{
	Ins *i;
	Ref arg[Nbelt], cond;
	int n, t;

	n = 0;
	cond = R;
	for (i=b->ins; i<&b->ins[b->nins]; i++) {
		t = i->to.val;
		switch (i->op) {
		case Onop:
		case Opar:
			continue;
		case Oarg:
			assert(n < Nbelt);
			arg[n++] = i->arg[0];
			continue;
		case Ocall:
			call(i, arg, n);
			n = 0;
			continue;
		case Osel0:
			cond = i->arg[0];
			continue;
		case Osel1:
			need(cond);
			need(i->arg[0]);
			need(i->arg[1]);
			out("    pick ");
			outref(cond);
			out(", ");
			outref(i->arg[0]);
			out(", ");
			outref(i->arg[1]);
			break;
		case Ocopy:
			if (rtype(i->arg[0]) == RTmp) {
				/* one more name for the same value */
				need(i->arg[0]);
				known[t] = known[i->arg[0].val];
				made(t);
				continue;
			}
			need(i->arg[0]);
			out("    or ");
			outref(i->arg[0]);
			out(", ");
			outref(i->arg[0]);
			break;
		default:
			if (isload(i->op)) {
				needaddr(i->arg[0]);
				out("    load ");
				outaddr(i->arg[0]);
				out(", %s, 3", opname[i->op]);
				break;
			}
			if (isstore(i->op)) {
				needaddr(i->arg[1]);
				need(i->arg[0]);
				out("    store ");
				outaddr(i->arg[1]);
				out(", %s, ", opname[i->op]);
				outref(i->arg[0]);
				out("\n");
				continue;
			}
			assert(opname[i->op]);
			need(i->arg[0]);
			need(i->arg[1]);
			out("    %s ", opname[i->op]);
			outref(i->arg[0]);
			out(", ");
			outref(i->arg[1]);
			/* ponytail: the shortest delay a division can have. The
			 * core waits for what is missing. mspec could make it
			 * longer where there is other work to do meanwhile */
			if (INRANGE(i->op, Odiv, Ourem))
				out(", 4");
			break;
		}
		out(" -> t%d\n", t);
		known[t] = t;
		made(t);
	}
}

/* from here on, only these are on the belt */
static void
only(Ref *r, int n)
{
	memset(onb, 0, fn->ntmp);
	memset(conb, 0, fn->ncon);
	while (n-- > 0)
		if (rtype(r[n]) == RCon)
			conb[r[n].val] = 1;
		else
			onb[r[n].val] = 1;
}

static void
conform(Ref *r, int n)
{
	int k;

	if (n == 0)
		return;
	for (k=0; k<n; k++)
		need(r[k]);
	out("    conform ");
	for (k=0; k<n; k++) {
		out(k ? ", " : "");
		outref(r[k]);
	}
	out("\n");
	only(r, n);
}

static void
label(Blk *b)
{
	out("%s.%d", self->label, b->id);
}

static void
header(Blk *b)
{
	Ref r[Tmp0];
	Phi *p;
	Ins *i;
	int n, k, t;

	n = 0;
	if (b == fn->start) {
		for (i=b->ins; i<&b->ins[b->nins]; i++)
			if (i->op == Opar)
				r[n++] = i->to;
		out(".func %s", self->label);
	} else {
		for (; n<ebb[b->id].n; n++)
			r[n] = TMP(ebb[b->id].carry[n]);
		out("\n.ebb ");
		label(b);
	}
	for (t=0; t<fn->ntmp; t++)
		known[t] = t;
	only(r, n);
	out("(");
	for (k=0; k<n; k++)
		out("%st%d", k ? ", " : "", r[k].val);
	out(n ? ")" : "0)");
	if (b == fn->start)
		out(" -> 1\n");
	else
		out(" ; @%s\n", b->name);
	for (k=0; k<n; k++) {
		p = phiof(b, r[k].val);
		if (b == fn->start || p)
			made(r[k].val);
	}
}

/* keep count of what has to be read just to pass it on */
static void
tally(Blk *b, Edge *e)
{
	Ebb *to;
	int n;

	to = &ebb[e->to->id];
	to->freq += b->loop;
	for (n=0; n<e->n; n++)
		if (rtype(e->arg[n]) == RTmp && !onbelt(e->arg[n]))
			to->late[n] += b->loop;
}

/* A value that every way into an EBB has to read from the scratchpad first
 * is better read there, when it is needed. Returns 1 if there was one. */
static int
droplate(void)
{
	Ebb *e;
	Blk *b;
	int n, m, chg;

	chg = 0;
	for (b=fn->start; b; b=b->link) {
		e = &ebb[b->id];
		for (n=m=0; n<e->n; n++)
			if (e->late[n] < e->freq || phiof(b, e->carry[n]))
				e->carry[m++] = e->carry[n];
		chg |= m < e->n;
		e->n = m;
		e->freq = 0;
		memset(e->late, 0, sizeof e->late);
	}
	return chg;
}

/* returns 1 if the code of the next block goes on from here */
static int
leave(Blk *b)
{
	Edge t, f;
	Phi *p;
	Blk *nx;
	Ref z[2*Ncarry+1], r;
	int n, k, neg, falls;

	nx = after(b);
	switch (b->jmp.type) {
	case Jret0:
		b->jmp.arg = CON_Z;
		/* fall through */
	case Jretw:
	case Jretl:
		need(b->jmp.arg);
		out("    retn ");
		outref(b->jmp.arg);
		out("\n");
		return 0;
	case Jhlt:
		if (!b->nins || millet_sys(b->ins[b->nins-1].arg[0], fn) != 0)
			out("    halt\n");
		return 0;
	case Jjmp:
		f = edge(b, b->s1);
		tally(b, &f);
		if (!skipped(b->s1)) {
			/* all of them are read before one is written */
			for (p=b->s1->phi; p; p=p->link)
				if (stored(b->s1, p))
					need(phiarg(p, b));
			for (p=b->s1->phi; p; p=p->link)
				if (stored(b->s1, p)) {
					r = phiarg(p, b);
					k = home[p->to.val];
					if (!printing)
						home[p->to.val] = 0;
					for (n=0; n<f.n; n++)
						need(f.arg[n]);
					out("    spill s%d, ", k);
					outref(r);
					out("\n");
				}
		}
		n = 0;
		break;
	case Jjnz:
		neg = exits(b, &t, &f);
		tally(b, &t);
		tally(b, &f);
		need(b->jmp.arg);
		n = joined(b, &t, &f, z, 1);
		conform(z, n);
		out("    %s ", neg ? "brf" : "brt");
		outref(b->jmp.arg);
		out(", ");
		label(t.to);
		out("\n");
		break;
	default:
		die("unhandled jump %d", b->jmp.type);
	}
	falls = f.to == nx;
	if (falls && ebb[nx->id].nin == 1 && !nx->phi)
		return 1;
	for (k=0; k<f.n && k<n; k++)
		if (!req(f.arg[k], z[k]))
			break;
	if (k < f.n)
		conform(f.arg, f.n);
	if (!falls) {
		out("    br ");
		label(f.to);
		out("\n");
	}
	return 0;
}

static void
walk(void)
{
	Blk *b;
	int goon;

	goon = 0;
	for (b=fn->start; b; b=after(b)) {
		if (!goon)
			header(b);
		instructions(b);
		goon = leave(b);
	}
}

void
millet_emitfn(Fn *f, FILE *unused)
{
	Ins *i;
	int t;

	(void)unused;
	fn = f;
	self = newobj(fn->name, fn->lnk.export);
	self->isfn = 1;
	for (i=fn->start->ins; i<&fn->start->ins[fn->start->nins]; i++)
		self->npar += i->op == Opar;

	con32 = getcon(32, fn);
	ebb = alloc(fn->nblk * sizeof ebb[0]);
	onb = alloc(fn->ntmp);
	conb = alloc(fn->ncon);
	known = alloc(fn->ntmp * sizeof known[0]);
	home = alloc(fn->ntmp * sizeof home[0]);
	fillnext();
	carry();
	countedges();

	printing = 0;
	do {
		for (t=0; t<fn->ntmp; t++)
			home[t] = -1;
		len = 0;
		walk();
	} while (droplate());
	fillhomes();
	printing = 1;
	len = 0;
	walk();
	settext(self);
}

/* ---- data -------------------------------------------------------------- */

/* the bytes of a string in qbe's syntax, which is the assembler's */
static int64_t
string(char *s)
{
	int64_t n;
	int c, k;

	out("    .ascii \"");
	n = 0;
	for (s++; *s && *s != '"'; n++) {
		c = (uchar)*s++;
		if (c == '\\') {
			c = (uchar)*s++;
			switch (c) {
			case 'n': c = '\n'; break;
			case 't': c = '\t'; break;
			case 'r': c = '\r'; break;
			case 'b': c = '\b'; break;
			case 'f': c = '\f'; break;
			case 'x':
				for (c=0; *s && strchr("0123456789abcdefABCDEF", *s); s++)
					c = c*16 + (*s <= '9' ? *s-'0' : (*s|32)-'a'+10);
				break;
			default:
				if (c < '0' || c > '7')
					break;
				c -= '0';
				for (k=0; k<2 && '0' <= *s && *s <= '7'; k++)
					c = c*8 + *s++ - '0';
			}
			c &= 0xff;
		}
		if (c < ' ' || c > '~' || c == '"' || c == '\\')
			out("\\x%02x", c);
		else
			out("%c", c);
	}
	out("\"\n");
	return n;
}

void
millet_emitdat(Dat *d, FILE *unused)
{
	static struct {
		char *decl;
		int size;
	} di[] = {
		[DB] = {".u8", 1}, [DH] = {".u16", 2},
		[DW] = {".u32", 4}, [DL] = {".u64", 8},
	};
	static Obj *o;
	static int64_t zeros; /* not printed yet */
	int64_t n;

	(void)unused;
	switch (d->type) {
	case DStart:
		o = newobj(d->name, d->lnk->export);
		zeros = 0;
		len = 0;
		return;
	case DEnd:
		/* memory is zero to begin with */
		settext(o);
		o->align = d->lnk->align > 0 ? d->lnk->align : 1;
		return;
	case DZ:
		zeros += d->u.num;
		o->size += d->u.num;
		return;
	default:
		break;
	}
	if (zeros)
		out("    .zero %"PRId64"\n", zeros);
	zeros = 0;
	if (d->isstr) {
		if (d->type != DB)
			err("strings only supported for 'b' currently");
		o->size += string(d->u.str);
		return;
	}
	out("    %s ", di[d->type].decl);
	if (d->isref)
		outsym(d->u.ref.name, d->u.ref.off);
	else {
		n = d->u.num;
		if (di[d->type].size < 8)
			n &= (1ll << 8*di[d->type].size) - 1;
		out("%"PRIu64, (uint64_t)n);
	}
	out("\n");
	o->size += di[d->type].size;
}

/* ---- the whole program ------------------------------------------------- */

/* the next reference in `s`: its name, and its offset in `off` */
static char *
symref(char **s, char *name, size_t sz, int64_t *off)
{
	char *p, *e;

	p = strchr(*s, RefMark);
	if (!p)
		return 0;
	e = strchr(p+1, RefMark);
	if ((size_t)(e - p) >= sz)
		err("symbol name too long");
	memcpy(name, p+1, e-p-1);
	name[e-p-1] = 0;
	*off = strtoll(e+1, s, 10);
	++*s;
	return p;
}

static int failed;

static void
linkerr(char *what, char *name)
{
	fprintf(stderr, "qbe: %s $%s\n", what, name);
	failed = 1;
}

/* everything `name` refers to, directly or not, is part of the program */
static void
mark(char *name, int file)
{
	char ref[256], *s;
	int64_t off;
	Obj *o;

	o = findobj(name, file);
	if (!o && strncmp(name, ".Lcon.", 6) == 0) {
		o = newobj(name, 1);
		o->text = emalloc(64);
		sprintf(o->text, "    .u64 0x%s\n", name + 6);
		o->align = o->size = 8;
	}
	if (!o && strcmp(name, "__heap") == 0) {
		o = newobj(name, 1); /* its address is set last */
		o->text = "";
		o->align = 1;
	}
	if (!o) {
		linkerr("undefined symbol", name);
		return;
	}
	if (o->live)
		return;
	o->live = 1;
	for (s=o->text; symref(&s, ref, sizeof ref, &off);)
		mark(ref, o->file);
}

/* prints the text with its references filled in: data by address, functions
 * by name; an address of a function is its index in the function table */
static void
print(Obj *o, FILE *f)
{
	char name[256], *s, *p, *q;
	int64_t off;
	Obj *r;

	for (s=o->text; (q=s, p=symref(&s, name, sizeof name, &off));) {
		fwrite(q, 1, p-q, f);
		r = findobj(name, o->file);
		if (r->isfn && o->isfn)
			fprintf(f, "%s%s", p[-1] == ' ' && p[-2] == 'n' ? "@" : "", r->label);
		else
			fprintf(f, "%"PRId64, r->addr + off);
	}
	fputs(q, f);
}

void
millet_emitfin(FILE *f)
{
	Obj *o, *p, *start;
	int64_t end, top, a;
	int n;

	for (o=objs; o; o=o->link)
		for (p=o->link; p && o->export; p=p->link)
			if (p->export && p->file != inputno)
			if (strcmp(o->name, p->name) == 0)
				linkerr("two files define", o->name);

	mark("main", 0);
	if (failed)
		exit(1);
	start = findobj("main", 0);

	/* functions are numbered in the order they are printed; _start is 0,
	 * so that no other function's address is NULL */
	end = Data;
	n = 1;
	for (o=objs; o; o=o->link)
		if (o->live && o->isfn)
			o->addr = n++;
		else if (o->live) {
			end = (end + o->align-1) & -o->align;
			o->addr = end;
			end += o->size;
		}
	end = (end + 15) & -16;
	if ((o = findobj("__heap", 0)))
		o->addr = end;
	top = end + Page <= Ram ? Ram : (end + Arena + Page-1) & -Page;

	fprintf(f, "; Generated by qbe -t millet.\n\n.entry _start\n\n");

	fprintf(f, "; Memory from %#x to %#"PRIx64": data, heap, stack. "
		"A byte in each page backs it.\n", SPcell, top);
	for (a=SPcell+Page; a<top; a+=Page)
		fprintf(f, ".data %#"PRIx64"\n    .u8 0\n", a);
	fprintf(f, ".data %#x ; the stack pointer\n    .u64 %"PRId64"\n", SPcell, top);
	/* the first byte of the null pointer is the empty name */
	fprintf(f, ".data %#x ; argv\n    .u64 %#x\n    .u64 0\n", Argv, Argv+8);
	for (o=objs; o; o=o->link)
		if (o->live && !o->isfn && o->text[0]) {
			fprintf(f, ".data %"PRId64" ; %s\n", o->addr, o->name);
			print(o, f);
		}

	fprintf(f, "\n.func _start(0) -> 0\n");
	if (start->npar > 0) {
		fprintf(f, "    con 1 -> argc\n    con %d -> argv\n", Argv);
		if (start->npar > 2)
			fprintf(f, "    con %d -> envp\n", Argv+8);
	}
	fprintf(f, "    call %s%s%s%s -> status\n    sys 0, %%status\n",
		start->label,
		start->npar > 2 ? ", %envp" : "",
		start->npar > 1 ? ", %argv" : "",
		start->npar > 0 ? ", %argc" : "");
	for (o=objs; o; o=o->link)
		if (o->live && o->isfn) {
			fputs("\n", f);
			print(o, f);
		}
}
