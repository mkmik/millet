/* The primes below 256 K, one byte for each number: stores with a stride. */
#include <millet.h>
#include <string.h>

#define N (256 * 1024)
static unsigned char no[N];

int
main(void)
{
	int i, j, n = 0;

	__sys1(2, "<", 1);
	for (i = 2; i < N; i++) {
		if (no[i])
			continue;
		n++;
		if (i < 512)
			for (j = i * i; j < N; j += i)
				no[j] = 1;
	}
	__sys1(2, ">", 1);
	return n != 23000;
}
