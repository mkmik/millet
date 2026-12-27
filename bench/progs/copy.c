/* One pass after the other over three arrays: c = a + 3 * b. They are in the
 * DRAM, and read in order, so it is about how many lines can be on their way. */
#include <millet.h>
#include <stdint.h>

static uint64_t a[N], b[N], c[N];

int
main(void)
{
	uint64_t sum = 0;
	int i, k;

	for (i = 0; i < N; i++)
		a[i] = i, b[i] = i ^ 5;
	__sys1(2, "<", 1);
	for (k = 0; k < 4; k++) {
		for (i = 0; i < N; i++)
			c[i] = a[i] + 3 * b[i];
		for (i = 0; i < N; i++)
			a[i] = c[i];
	}
	__sys1(2, ">", 1);
	for (i = 0; i < N; i++) {
		uint64_t want = i;
		for (k = 0; k < 4; k++)
			want += 3 * (uint64_t)(i ^ 5);
		sum |= c[i] ^ want;
	}
	return sum != 0;
}
