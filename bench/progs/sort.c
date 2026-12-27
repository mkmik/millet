/* Heapsort of 16384 numbers, 64 KB: loads all over the place, and branches
 * nobody can foresee. */
#include <millet.h>
#include <stdint.h>

#define N 16384
static uint32_t a[N];

static void
sink(int i, int n)
{
	uint32_t x = a[i];
	int j;

	while ((j = 2 * i + 1) < n) {
		if (j + 1 < n && a[j + 1] > a[j])
			j++;
		if (a[j] <= x)
			break;
		a[i] = a[j];
		i = j;
	}
	a[i] = x;
}

int
main(void)
{
	uint32_t x = 1, sum = 0, t;
	int i, bad = 0;

	for (i = 0; i < N; i++) {
		x = x * 1664525 + 1013904223;
		sum += a[i] = x >> 4;
	}
	__sys1(2, "<", 1);
	for (i = N / 2; i-- > 0;)
		sink(i, N);
	for (i = N; --i > 0;) {
		t = a[0], a[0] = a[i], a[i] = t;
		sink(0, i);
	}
	__sys1(2, ">", 1);
	for (i = 0; i < N; i++) {
		sum -= a[i];
		bad |= i && a[i - 1] > a[i];
	}
	return bad || sum;
}
