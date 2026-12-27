/* A list of 4096 lines in random order: 256 KB. The address of every load is
 * what the last one read, so it is only about how long the DRAM takes. */
#include <millet.h>
#include <stdint.h>

#define N 4096
static struct node { struct node *next; long pad[7]; } node[N];

int
main(void)
{
	uint32_t x = 1;
	struct node *p, *t;
	int i, j;

	/* Sattolo's shuffle makes one circle of them all */
	for (i = 0; i < N; i++)
		node[i].next = &node[i];
	for (i = N - 1; i > 0; i--) {
		x = x * 1664525 + 1013904223;
		j = (x >> 8) % i;
		t = node[i].next, node[i].next = node[j].next, node[j].next = t;
	}
	p = node;
	__sys1(2, "<", 1);
	for (i = 0; i < 4 * N; i++)
		p = p->next;
	__sys1(2, ">", 1);
	return p != node;
}
