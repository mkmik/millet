#include "all.h"

/* Prints `.gm` code.
 *
 * There is not much left to do. qbe's blocks are EBBs, its temporaries are
 * names, and what its phis say goes on the branches. Where a value waits until
 * it is needed is up to `mspec`; so are bundles, the belt and the scratchpad.
 * `mld` gives data their addresses.
 */

static Fn *fn;
static Ref *same;    /* temporary -> what it is a copy of */
static uchar *known; /* constant -> it has a name in this block */

static uint64_t *longs; /* constants that come from memory */
static uint nlong;

/* a name without the quotes that qbe allows around it */
static char *
bare(char *s)
{
	return s[0] == '"' ? strf(PFn, "%.*s", (int)strlen(s)-2, s+1) : s;
}

static void
address(char *name, int64_t off, FILE *f)
{
	fprintf(f, "@%s", bare(name));
	if (off)
		fprintf(f, "%+"PRId64, off);
}

/* ---- values ------------------------------------------------------------ */

static Ref
find(Ref r)
{
	while (rtype(r) == RTmp && !req(same[r.val], R))
		r = same[r.val];
	return r;
}

static void
value(Ref r, FILE *f)
{
	r = find(r);
	if (rtype(r) == RCon)
		fprintf(f, "%%c%d", r.val);
	else if (req(r, millet_sp))
		fputs("%sp", f);
	else if (req(r, millet_old))
		fputs("%old", f);
	else
		fprintf(f, "%%t%d", r.val);
}

/* what `con` can hold */
static int
fits(int64_t v)
{
	return -(1<<23) <= v && v < 1<<23;
}

/* If this is a constant, give it a name. What is made twice in a function is
 * no loss: mspec makes most of them again anyway. */
static void
need(Ref r, FILE *f)
{
	Con *c;
	int64_t v;
	int n;
	uint k;

	r = find(r);
	if (rtype(r) != RCon || known[r.val])
		return;
	known[r.val] = 1;
	c = &fn->con[r.val];
	if (c->type == CAddr) {
		fputs("    con ", f);
		address(str(c->sym.id), c->bits.i, f);
		fprintf(f, " -> c%d\n", r.val);
		return;
	}
	v = c->bits.i;
	for (n=0; n<63 && v && !((v >> n) & 1); n++)
		;
	if (n >= 32 && fits(v >> 32))
		n = 32; /* others shift by that, too */
	if (fits(v))
		fprintf(f, "    con %"PRId64" -> c%d\n", v, r.val);
	else if (fits(v >> n))
		fprintf(f, "    con %"PRId64" -> v%d\n    con %d -> n%d\n"
			"    shl %%v%d, %%n%d -> c%d\n",
			v>>n, r.val, n, r.val, r.val, r.val, r.val);
	else {
		for (k=0; k<nlong && longs[k]!=(uint64_t)v; k++)
			;
		if (k == nlong) {
			if (!longs)
				longs = vnew(1, sizeof longs[0], PHeap);
			vgrow(&longs, ++nlong);
			longs[k] = v;
		}
		fprintf(f, "    con @.Lcon.%"PRIx64" -> a%d\n"
			"    load %%a%d, 0, 8, zero, 3 -> c%d ; %"PRId64"\n",
			(uint64_t)v, r.val, r.val, r.val, v);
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

/* prints `op a, b, ...` */
static void
operation(char *op, Ref *arg, int n, FILE *f)
{
	int k;

	fprintf(f, "    %s", op);
	for (k=0; k<n; k++) {
		fputs(k ? ", " : " ", f);
		value(arg[k], f);
	}
}

/* a load, or a store of `v` */
static void
memory(char *op, Ref r, char *how, Ref v, FILE *f)
{
	Mem *m;
	int64_t off;

	off = 0;
	if (rtype(r) == RMem) {
		m = &fn->mem[r.val];
		r = m->base;
		off = m->offset.bits.i;
	}
	need(r, f);
	need(v, f);
	operation(op, &r, 1, f);
	fprintf(f, ", %"PRId64", %s, ", off, how);
	if (req(v, R))
		fputs("3", f);
	else
		value(v, f);
}

static void
call(Ins *i, Ref *arg, int n, FILE *f)
{
	int k, sys, direct;
	Ref to;

	for (k=0; k<n; k++)
		need(arg[k], f);
	to = find(i->arg[0]);
	sys = millet_sys(to, fn);
	direct = rtype(to) == RCon && fn->con[to.val].type == CAddr;
	if (sys >= 0)
		fprintf(f, "    sys %d", sys);
	else if (direct)
		fprintf(f, "    call %s", bare(str(fn->con[to.val].sym.id)));
	else {
		need(to, f);
		operation("calli", &to, 1, f);
	}
	for (k=0; k<n; k++) {
		fputs(", ", f);
		/* the last one of a call lands on b0 */
		value(arg[sys >= 0 ? k : n-1-k], f);
	}
	if (req(i->to, R) && !direct)
		fputs(" -> 1", f);
}

static void
instructions(Blk *b, FILE *f)
{
	Ins *i;
	Ref arg[Nbelt], cond;
	int n;

	n = 0;
	cond = R;
	for (i=b->ins; i<&b->ins[b->nins]; i++) {
		switch (i->op) {
		case Onop:
		case Opar:
		case Ocopy:
			continue;
		case Oarg:
			assert(n < Nbelt);
			arg[n++] = i->arg[0];
			continue;
		case Osel0:
			cond = i->arg[0];
			continue;
		case Ocall:
			call(i, arg, n, f);
			n = 0;
			break;
		case Osel1:
			need(cond, f);
			need(i->arg[0], f);
			need(i->arg[1], f);
			operation("pick", (Ref[]){cond, i->arg[0], i->arg[1]}, 3, f);
			break;
		default:
			assert(opname[i->op]);
			if (isload(i->op)) {
				memory("load", i->arg[0], opname[i->op], R, f);
				break;
			}
			if (isstore(i->op)) {
				memory("store", i->arg[1], opname[i->op], i->arg[0], f);
				break;
			}
			need(i->arg[0], f);
			need(i->arg[1], f);
			operation(opname[i->op], i->arg, 2, f);
			/* the shortest delay it can have; mspec makes it longer */
			if (INRANGE(i->op, Odiv, Ourem))
				fputs(", 4", f);
		}
		if (!req(i->to, R))
			fprintf(f, " -> t%d", i->to.val);
		fputc('\n', f);
	}
}

/* ---- control flow ------------------------------------------------------ */

/* the constants that go along to `s` */
static void
needphis(Blk *b, Blk *s, FILE *f)
{
	Phi *p;

	for (p=s->phi; p; p=p->link)
		need(phiarg(p, b), f);
}

static void
label(Blk *b, FILE *f)
{
	/* `:` is in no name of a function */
	fprintf(f, "%s:%d", bare(fn->name), b->id);
}

static void
branch(char *op, Blk *b, Blk *s, FILE *f)
{
	Phi *p;
	char *sep;

	operation(op, &b->jmp.arg, b->jmp.type == Jjnz && strcmp(op, "br"), f);
	fputs(strcmp(op, "br") ? ", " : " ", f);
	label(s, f);
	for (sep="(", p=s->phi; p; sep=", ", p=p->link) {
		fputs(sep, f);
		value(phiarg(p, b), f);
	}
	fputs(s->phi ? ")\n" : "\n", f);
}

static void
leave(Blk *b, FILE *f)
{
	switch (b->jmp.type) {
	case Jret0:
		b->jmp.arg = CON_Z;
		/* fall through */
	case Jretw:
	case Jretl:
		need(b->jmp.arg, f);
		operation("retn", &b->jmp.arg, 1, f);
		fputc('\n', f);
		break;
	case Jhlt:
		if (!b->nins || millet_sys(b->ins[b->nins-1].arg[0], fn) != 0)
			fputs("    halt\n", f);
		break;
	case Jjnz:
		need(b->jmp.arg, f);
		needphis(b, b->s1, f);
		needphis(b, b->s2, f);
		if (b->s1 != b->s2)
			branch("brt", b, b->s1, f);
		branch("br", b, b->s2, f);
		break;
	case Jjmp:
		needphis(b, b->s1, f);
		branch("br", b, b->s1, f);
		break;
	default:
		die("unhandled jump %d", b->jmp.type);
	}
}

static void
fillsame(void)
{
	Blk *b;
	Ins *i;

	same = alloc(fn->ntmp * sizeof same[0]);
	for (b=fn->start; b; b=b->link)
		for (i=b->ins; i<&b->ins[b->nins]; i++)
			if (i->op == Ocopy)
				same[i->to.val] = i->arg[0];
}

static void
head(char *name, Lnk *lnk, FILE *f)
{
	fputc('\n', f);
	if (!lnk->export)
		fprintf(f, ".local %s\n", bare(name));
}

void
millet_emitfn(Fn *function, FILE *f)
{
	Blk *b;
	Ins *i;
	Phi *p;
	char *sep;

	fn = function;
	fillsame();
	known = alloc(fn->ncon);
	head(fn->name, &fn->lnk, f);
	fprintf(f, ".func %s(", bare(fn->name));
	sep = "";
	for (i=fn->start->ins; i<&fn->start->ins[fn->start->nins]; i++)
		if (i->op == Opar) {
			fprintf(f, "%st%d", sep, i->to.val);
			sep = ", ";
		}
	fprintf(f, "%s) -> 1\n", *sep ? "" : "0");
	if (millet_frame >= 0)
		fprintf(f, "    frame %"PRId64" -> sp, old\n", millet_frame);
	for (b=fn->start; b; b=b->link) {
		if (b != fn->start) {
			fputs("\n.ebb ", f);
			label(b, f);
			for (sep="(", p=b->phi; p; sep=", ", p=p->link)
				fprintf(f, "%st%d", sep, p->to.val);
			fprintf(f, "%s ; @%s\n", b->phi ? ")" : "(0)", b->name);
		}
		memset(known, 0, fn->ncon);
		instructions(b, f);
		leave(b, f);
	}
}

/* ---- data -------------------------------------------------------------- */

/* a string in qbe's syntax, which is the assembler's */
static void
string(char *s, FILE *f)
{
	int c, k;

	fputs("    .ascii \"", f);
	for (s++; *s && *s != '"';) {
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
		fprintf(f, c < ' ' || c > '~' || c == '"' || c == '\\' ? "\\x%02x" : "%c", c);
	}
	fputs("\"\n", f);
}

void
millet_emitdat(Dat *d, FILE *f)
{
	static struct {
		char *decl;
		uint64_t mask;
	} di[] = {
		[DB] = {".u8", 0xff}, [DH] = {".u16", 0xffff},
		[DW] = {".u32", 0xffffffff}, [DL] = {".u64", -1},
	};

	switch (d->type) {
	case DStart:
		head(d->name, d->lnk, f);
		fprintf(f, ".data @%s %d\n", bare(d->name), d->lnk->align);
		return;
	case DEnd:
		return;
	case DZ:
		fprintf(f, "    .zero %"PRId64"\n", d->u.num);
		return;
	default:
		break;
	}
	if (d->isstr) {
		if (d->type != DB)
			err("strings only supported for 'b' currently");
		string(d->u.str, f);
		return;
	}
	fprintf(f, "    %s ", di[d->type].decl);
	if (d->isref)
		address(d->u.ref.name, d->u.ref.off, f);
	else
		fprintf(f, "%"PRIu64, d->u.num & di[d->type].mask);
	fputc('\n', f);
}

void
millet_emitfin(FILE *f)
{
	uint n;

	for (n=0; n<nlong; n++)
		fprintf(f, "\n.local .Lcon.%"PRIx64"\n.data @.Lcon.%"PRIx64" 8\n"
			"    .u64 0x%"PRIx64"\n", longs[n], longs[n], longs[n]);
}
