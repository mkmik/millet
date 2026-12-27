/* one matrix product in two loop orders: the same work, but the first walks
   down the columns and misses the cache, the second goes along the rows */
#include <stdio.h>
#include <string.h>

#define N 72

static int a[N][N], b[N][N], c[N][N], d[N][N];

static void columns(void)
{
	int i, j, k, sum;

	for (i = 0; i < N; i++)
		for (j = 0; j < N; j++) {
			sum = 0;
			for (k = 0; k < N; k++)
				sum += a[i][k] * b[k][j];
			c[i][j] = sum;
		}
}

static void rows(void)
{
	int i, j, k, x;
	int *to, *from;

	for (i = 0; i < N; i++)
		for (k = 0; k < N; k++) {
			x = a[i][k];
			to = d[i];
			from = b[k];
			for (j = 0; j < N; j++)
				to[j] += x * from[j];
		}
}

int main(void)
{
	int i, j;
	long trace = 0;

	for (i = 0; i < N; i++)
		for (j = 0; j < N; j++) {
			a[i][j] = i * 3 - j;
			b[i][j] = i ^ j;
		}
	columns();
	rows();
	for (i = 0; i < N; i++)
		trace += c[i][i];
	printf("trace %ld, %s\n", trace, memcmp(c, d, sizeof c) ? "different" : "the same");
	return 0;
}
