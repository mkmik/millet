/* structs that are passed, returned, copied; unions, bit-fields */
#include <stdio.h>

struct point { int x, y; };
struct line { struct point from, to; char name[7]; };
struct flags { unsigned a : 3, b : 7; int c : 5; unsigned long d : 40; };
/* a load's offset ends at 1023, a store's at 4095 */
struct big { long a[127], b, c, d[382], e, f; };
union bits { long l; unsigned char c[8]; unsigned short s[4]; };

static struct point add(struct point a, struct point b)
{
	a.x += b.x; /* the caller's stays as it is */
	a.y += b.y;
	return a;
}

static struct line longer(struct line l, int by, char *name)
{
	int i;

	l.to = add(l.to, (struct point){by, -by});
	for (i = 0; i < 6 && name[i]; i++)
		l.name[i] = name[i];
	l.name[i] = 0;
	return l;
}

static int area(int n, struct line l, struct line *p, struct point q, int m)
{
	return n * (l.to.x - l.from.x) * (p->to.y - p->from.y) + q.x * q.y + m;
}

static long ends(struct big *p)
{
	return p->a[126] + p->b * 1000 + p->c * 100 + p->e * 10 + p->f;
}

static long set(struct big *p)
{
	p->b = 1;
	p->c = 2;
	p->e = 4;
	p->f = 8;
	return ends(p);
}

int main(void)
{
	static struct big far;
	struct line l = {{1, 2}, {10, 20}, "first"}, k;
	struct point grid[3][4], *p;
	struct flags f = {5, 100, -3, 0x9876543210};
	union bits u;
	int i, j, sum = 0;

	k = longer(l, 5, "second line");
	printf("%s %d %d, %s %d %d\n", l.name, l.to.x, l.to.y, k.name, k.to.x, k.to.y);
	printf("%d\n", area(2, l, &k, add(l.from, k.to), 7));

	for (i = 0; i < 3; i++)
		for (j = 0; j < 4; j++)
			grid[i][j] = (struct point){i * j, i - j};
	for (p = &grid[0][0]; p <= &grid[2][3]; p++)
		sum = sum * 3 + p->x - p->y;
	printf("%d\n", sum);

	f.b += 30;
	f.c--;
	f.d++;
	printf("%d %d %d %lx %d\n", f.a, f.b, f.c, (long)f.d, (int)sizeof f);
	u.l = 0x1122334455667788;
	u.c[1] = 0xff;
	u.s[3] ^= 0xf0f0;
	printf("%lx\n", u.l);
	printf("%ld\n", set(&far));
	return 0;
}
