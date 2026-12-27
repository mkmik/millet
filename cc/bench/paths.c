/* shortest paths over a grid of 96 x 96 fields, where up and down cost 3 more
   than sideways. Dijkstra's algorithm with a binary heap: branches that are hard to guess, and jumps through memory */
#include <stdio.h>

#define N 96
#define FAR 0x7fffffff

struct entry { int dist, at; };

static unsigned char cost[N * N];
static int dist[N * N];
static struct entry heap[4 * N * N];
static int size, pushes;

static void push(int d, int at)
{
	int i = size++, up;

	pushes++;
	for (; i > 0; i = up) {
		up = (i - 1) / 2;
		if (heap[up].dist <= d)
			break;
		heap[i] = heap[up];
	}
	heap[i].dist = d;
	heap[i].at = at;
}

static struct entry pop(void)
{
	struct entry top = heap[0], last = heap[--size];
	int i = 0, k;

	while ((k = 2 * i + 1) < size) {
		if (k + 1 < size && heap[k + 1].dist < heap[k].dist)
			k++;
		if (last.dist <= heap[k].dist)
			break;
		heap[i] = heap[k];
		i = k;
	}
	heap[i] = last;
	return top;
}

static void visit(int d, int at)
{
	d += cost[at];
	if (d < dist[at]) {
		dist[at] = d;
		push(d, at);
	}
}

int main(void)
{
	unsigned x = 7;
	int i, far = 0;
	struct entry e;

	for (i = 0; i < N * N; i++) {
		x = x * 1103515245 + 12345;
		cost[i] = 1 + (x >> 16) % 9;
		dist[i] = FAR;
	}
	dist[0] = 0;
	push(0, 0);
	while (size) {
		e = pop();
		if (e.dist != dist[e.at])
			continue;
		if (e.at % N > 0)
			visit(e.dist, e.at - 1);
		if (e.at % N < N - 1)
			visit(e.dist, e.at + 1);
		if (e.at >= N)
			visit(e.dist + 3, e.at - N);
		if (e.at < N * (N - 1))
			visit(e.dist + 3, e.at + N);
	}
	for (i = 0; i < N * N; i++)
		if (dist[i] > far)
			far = dist[i];
	printf("to the other corner %d, to the farthest field %d, %d pushes\n",
		dist[N * N - 1], far, pushes);
	return 0;
}
