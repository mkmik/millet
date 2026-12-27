/* If a program has its own malloc(), the library's calloc() uses that one. It
 * can also bring functions that the library does not have. */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>

static int blocks;

#ifdef __millet__
void *malloc(size_t n)
{
	static long memory[99], *next = memory;
	long *p = next;

	next += (n + 7) / 8;
	blocks++;
	return p;
}

void free(void *p) { blocks--; }

typedef struct { int calls; } FILE;
static FILE screen;
#define stdout (&screen)

int fprintf(FILE *f, const char *format, ...)
{
	va_list ap;
	int n;

	f->calls++;
	va_start(ap, format);
	n = vprintf(format, ap);
	va_end(ap);
	return n;
}

int fputs(const char *s, FILE *f)
{
	f->calls++;
	return printf("%s", s);
}
#else
/* This computer's library keeps to itself, so count here. */
#define calloc(n, size) (blocks++, calloc(n, size))
#define free(p) (blocks--, free(p))
#endif

int main(void)
{
	int *p = calloc(3, 4);

	printf("%d blocks, %d\n", blocks, p[2]);
	free(p);
	printf("%d blocks\n", blocks);
	fprintf(stdout, "hello\n");
	fprintf(stdout, "%c", 'x');
	fprintf(stdout, "%s", "yz");
	fputs("one\n", stdout);
	return 0;
}
