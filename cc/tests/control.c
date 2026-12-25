/* loops, switch, goto, short circuits, many values alive at once */
#include <stdio.h>

static int trace(int x) { printf("%d ", x); return x; }

static const char *collatz(unsigned n, unsigned *steps)
{
	for (*steps = 0; n != 1; ++*steps) {
		if (*steps > 200)
			return "gave up";
		n = n % 2 ? 3 * n + 1 : n / 2;
	}
	return "one";
}

static int machine(const char *code)
{
	int stack[8], sp = 0, pc = 0;

	for (;;)
		switch (code[pc++]) {
		case '0': case '1': case '2': case '3': case '4':
		case '5': case '6': case '7': case '8': case '9':
			stack[sp++] = code[pc-1] - '0';
			break;
		case '+': sp--; stack[sp-1] += stack[sp]; break;
		case '*': sp--; stack[sp-1] *= stack[sp]; break;
		case 'd': stack[sp] = stack[sp-1]; sp++; break;
		case 's': {
			int t = stack[sp-1];
			stack[sp-1] = stack[sp-2];
			stack[sp-2] = t;
			break;
		}
		case 'j': /* back to the second one while it is below 1000 */
			if (stack[sp-1] < 1000)
				pc = 1;
			continue;
		case 0:
			return stack[sp-1];
		default:
			return -1;
		}
}

/* more values go around the loop than the belt has places for */
static unsigned busy(unsigned n)
{
	unsigned a = 1, b = 2, c = 3, d = 4, e = 5, f = 6, g = 7, h = 8;
	unsigned i, j = 9, k = 10, l = 11, m = 12, t;

	for (i = 0; i < n; i++) {
		t = a, a = b, b = c, c = d, d = e, e = f, f = g, g = h;
		h = t + i;
		if (i & 1)
			j += a ^ k;
		else
			k = l, l = m, m = j;
		while (j > 1000)
			j -= b + 13;
	}
	return a + 3*b + 5*c + 7*d + 11*e + 13*f + 17*g + 19*h + 23*j + 29*k + 31*l + 37*m;
}

int main(void)
{
	unsigned steps;
	const char *s;
	int i, j, n = 0;

	s = collatz(27, &steps);
	printf("%s %u\n", s, steps);
	printf("%d %d %d\n", machine("34+5*"), machine("7ds*x"), machine("3d+j2*"));
	printf("%u %u %u\n", busy(0), busy(7), busy(100));

	if (trace(0) && trace(1) || trace(2) && !trace(3) || trace(4))
		puts("yes");
	n = trace(5) ? trace(6), 7 : trace(8);
	for (i = 0; i < 10; i++) {
		if (i == 3)
			continue;
		for (j = 0;; j++) {
			if (j > i)
				break;
			if (i * j == 42)
				goto out;
			n += i ^ j;
		}
	}
out:
	do
		n = n * 3 % 1000;
	while (n > 100);
	printf("%d %d %d\n", i, j, n);
	return n;
}
