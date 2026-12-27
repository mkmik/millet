/* If a program has its own malloc(), the library's calloc() uses that one. */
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
	return 0;
}
