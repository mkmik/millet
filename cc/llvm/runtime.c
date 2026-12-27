// What LLVM calls for operations on 128 bits, which Millet does not have.
// Without `/` on 128 bits here: that would call these functions.
// ponytail: nothing for `float` and `double`. compiler-rt has it in C
// (`__adddf3` and so on) if a program needs it.
#include <stdint.h>

typedef __int128 i128;
typedef unsigned __int128 u128;

// ponytail: one bit at a time, 128 times around
static u128 divide(u128 a, u128 b, u128 *rest) {
	u128 r = 0;
	for (int i = 0; i < 128; i++) {
		uint64_t over = r >> 127;
		r = r << 1 | a >> 127;
		a <<= 1;
		if (over || r >= b) {
			r -= b;
			a |= 1;
		}
	}
	*rest = r;
	return a;
}

u128 __udivti3(u128 a, u128 b) {
	u128 r;
	return divide(a, b, &r);
}

u128 __umodti3(u128 a, u128 b) {
	u128 r;
	divide(a, b, &r);
	return r;
}

i128 __divti3(i128 a, i128 b) {
	u128 r, q = divide(a < 0 ? -(u128)a : a, b < 0 ? -(u128)b : b, &r);
	return (a < 0) != (b < 0) ? -q : q;
}

i128 __modti3(i128 a, i128 b) {
	u128 r;
	divide(a < 0 ? -(u128)a : a, b < 0 ? -(u128)b : b, &r);
	return a < 0 ? -r : r;
}
