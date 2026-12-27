/* two calls stay in order: the first `b * 5` is in a block that nothing goes
 * to; qbe 1.3 keeps the multiplication, and puts it and the call that makes
 * `b` before the other call */
#include <stdio.h>

static int n;

static int
next(void)
{
	return ++n;
}

int
main(void)
{
	int a = next(), b = next(), s = 0, none = 0, i;

	for (i = 0; i < 3; i++) {
		switch (none) {
		case 1:
			n = b * 5;
		}
		s += b * 5;
	}
	printf("%d %d %d\n", a, b, s);
	return 0;
}
