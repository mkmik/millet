/* Embench's main, with the marks for the test benches around the part that
 * counts. The exit status says if the result was right. It is printed too, so
 * that run.py can compare it: xgboost would take any. */
#include <millet.h>
#include "support.h"

int
main(void)
{
	int r, i;

	initialise_benchmark();
	warm_caches(WARMUP_HEAT);
	__sys1(2, "<", 1);
	r = benchmark();
	__sys1(2, ">", 1);
	for (i = 28; i >= 0; i -= 4)
		__sys1(1, &"0123456789abcdef"[r >> i & 15], 1);
	return !verify_benchmark(r);
}
