/* printf in all its forms, and functions with `...` of our own */
#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static long sum(int n, ...)
{
	va_list ap, copy;
	long s = 0, twice = 0;
	int i;

	va_start(ap, n);
	va_copy(copy, ap);
	for (i = 0; i < n; i++)
		s += i % 2 ? va_arg(ap, long) : va_arg(ap, int);
	for (i = 0; i < n; i++)
		twice += i % 2 ? va_arg(copy, long) : va_arg(copy, int);
	va_end(copy);
	va_end(ap);
	return s * 1000 + twice;
}

static char *join(char *to, int a, int b, int c, int d, const char *first, ...)
{
	const char *s;
	va_list ap;

	to += sprintf(to, "%d", a + b * c - d);
	va_start(ap, first);
	for (s = first; s; s = va_arg(ap, const char *)) {
		strcpy(to, s);
		to += strlen(s);
	}
	va_end(ap);
	return to;
}

int main(void)
{
	char buf[100];
	int n;

	printf("%ld\n", sum(5, 1, -2l, 3, 1l << 33, -5));
	n = join(buf, 1, 2, 3, 4, "one", " two", " three", (char *)0) - buf;
	printf("%d <%s>\n", n, buf);

	printf("[%d|%5d|%-5d|%05d|%+d|% d|%.3d|%6.3d|%-6.3d|%+05d]\n",
		-12, -12, -12, -12, 12, 12, 7, 7, 7, 12);
	printf("[%x|%X|%#x|%#o|%o|%#x|%08x|%#8x|%-#8x|%#08x]\n",
		0xbeef, 0xbeef, 0xbeef, 8, 8, 0, 0xbeef, 0xbeef, 0xbeef, 0xbeef);
	printf("[%s|%8s|%-8s|%.2s|%8.2s|%.*s|%*s|%-*s|%c|%3c|%%]\n",
		"abc", "abc", "abc", "abc", "abc", 1, "abc", 5, "abc", 5, "abc", 'x', 'y');
	printf("[%ld|%lu|%lx|%lld|%hhd|%hd|%hhu|%hu|%zu|%u]\n", LONG_MIN, ULONG_MAX,
		LONG_MAX, LLONG_MAX, 300, 70000, 300, 70000, sizeof buf, UINT_MAX);
	printf("[%.0d|%5.0d|%d|%i]\n", 0, 0, INT_MIN, INT_MAX);
	n = snprintf(buf, 6, "%s-%d", "long", 12345);
	printf("%d <%s> %d\n", n, buf, snprintf(0, 0, "%5d", 1));
	return 0;
}
