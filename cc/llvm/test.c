// What the programs in ../tests do not use, or cproc does not have.
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define NOINLINE __attribute__((noinline))
typedef unsigned __int128 u128;

// More values live from block to block than the scratchpad has slots for.
#define EACH(X) \
	X(0) X(1) X(2) X(3) X(4) X(5) X(6) X(7) X(8) X(9) X(10) X(11) X(12) X(13) \
	X(14) X(15) X(16) X(17) X(18) X(19) X(20) X(21) X(22) X(23) X(24) X(25) \
	X(26) X(27) X(28) X(29) X(30) X(31) X(32) X(33) X(34) X(35) X(36) X(37) \
	X(38) X(39) X(40) X(41) X(42) X(43) X(44) X(45) X(46) X(47) X(48) X(49) \
	X(50) X(51) X(52) X(53) X(54) X(55) X(56) X(57) X(58) X(59) X(60) X(61) \
	X(62) X(63) X(64) X(65) X(66) X(67) X(68) X(69) X(70) X(71) X(72) X(73)
// `b1` is also a name for the second value on the belt.
NOINLINE static unsigned b1(unsigned x) { return x * 1103515245u + 12345u; }
NOINLINE static unsigned crowd(unsigned seed, int rounds, const unsigned *more) {
#define DECLARE(N) unsigned v##N = more[N] * 3 + seed;
#define CHANGE(N) if ((r ^ v##N) & 1) v##N += b1(r + N);
#define ROTATE(N) v##N = v##N * 3 + h; h ^= v##N;
#define SUM(N) h = h * 31 + v##N;
	EACH(DECLARE)
	unsigned h = 0;
	for (int r = 0; r < rounds; r++) {
		EACH(CHANGE)
		if (r % 3 == 0) {
			EACH(ROTATE)
		}
	}
	EACH(SUM)
	return h;
}
// No division without its `if`: some of the values wait in memory, and that
// cannot hold what a division by 0 gives.
NOINLINE static unsigned guarded(long a, long b, int n, const unsigned *more, const volatile int *ok) {
#define MOVE(N) if ((h ^ v##N) & 1) v##N += h + r;
	unsigned seed = 3, h = 0;
	EACH(DECLARE)
	for (int r = 0; r < n; r++) {
		if (ok[r])
			h += a / b;
		h ^= r;
		EACH(MOVE)
		if (ok[r + 1])
			h = h * 5 + a / b;
	}
	EACH(SUM)
	return h;
}

// The stack pointer moves while the function runs.
NOINLINE static int fill(char *p, int n) {
	memset(p, n, n);
	return p[n - 1];
}
NOINLINE static long vla(int n) {
	long sum = 0;
	for (int i = 1; i < n; i++) {
		char a[i];
		int b[i + 3];
		b[i] = fill(a, i);
		b[0] = a[0];
		sum += b[i] + b[0];
		// six arguments: three of them are below the arrays
		sum += snprintf(a, i, "%d-%d-%d", b[i], i, n);
		sum += a[0] == 0 ? 0 : 1;
	}
	return sum;
}
// The function for `%` gets a part of its arguments on the stack, too.
NOINLINE static long divide(int n, u128 x) {
	for (int i = 1; i < n; i++) {
		char a[i * 9];
		fill(a, i);
		x = x * a[i / 2] + x % (x >> 70 | i);
	}
	return x ^ x >> 64;
}
// This is for the time it takes: LLVM can need twice as long for each more call.
static volatile unsigned notes;
NOINLINE static void note(int n, ...) {
	va_list ap;
	va_start(ap, n);
	while (n--)
		notes = notes * 5 + va_arg(ap, int);
	va_end(ap);
}
NOINLINE static u128 calls(u128 x, u128 y) {
#define FOUR(i) note(2, i, 1, 2, 3, 4); note(3, 5, i, 6, 7, 8); note(4, 9, 0, i, 1, 2); note(5, 3, 4, 5, i, 6);
	FOUR(0) FOUR(4) FOUR(8) FOUR(12) FOUR(16)
	return x / y;
}
NOINLINE static int aligned(int n) {
	_Alignas(128) char a[100];
	_Alignas(64) long b[3];
	b[n] = fill(a, 100) + (uintptr_t)a % 128 + (uintptr_t)b % 64;
	char s[64];
	return snprintf(s, 64, "%d-%d-%d-%d", a[99], (int)b[n], n, 4);
}
NOINLINE static long nest(int n) {
	long a[n + 1];
	for (int i = 0; i <= n; i++)
		a[i] = i * n;
	return n ? nest(n - 1) + a[n / 2] + a[n] : a[0];
}

// Two and three results on the belt, and one that goes through memory.
struct two { long a; int b; };
struct three { long a, b, c; };
struct big { int a[9]; };
NOINLINE __attribute__((aligned(16))) static struct two two(int x) { return (struct two){x * 3L, -x}; }
NOINLINE static struct three three(struct three s, int k) {
	return (struct three){s.c + k, s.a * k, s.b - k};
}
NOINLINE static struct big big(struct big b, int k) {
	for (int i = 0; i < 9; i++)
		b.a[i] = b.a[i] * k + i;
	return b;
}
static struct two (*volatile pointer)(int) = two;
NOINLINE static struct three never(int x) {
	printf("never %d\n", x);
	exit(x);
}

NOINLINE static u128 mul(u128 a, u128 b) { return a * b + (a >> 77) - (b << 13); }
NOINLINE static long wide(int n, ...) {
	va_list ap;
	long sum = 0;
	va_start(ap, n);
	while (n--) {
		sum += va_arg(ap, int);
		u128 x = va_arg(ap, u128);
		sum += (long)(x >> 64) * 7 + (long)x;
	}
	va_end(ap);
	return sum;
}

static int order;
__attribute__((constructor)) static void before(void) { order = order * 10 + 1; }
__attribute__((constructor(101))) static void first(void) { order = order * 10 + 2; }

// data with addresses in it
static int add(int a, int b) { return a + b; }
static int sub(int a, int b) { return a - b; }
static struct { const char *name; int (*f)(int, int); const int *arg; } table[] = {
	{"add", add, (int[]){5}}, {"sub", sub, &(int[]){7, 8, 9}[1]}};
static const char *const words[] = {"zero", "one", "two"};
#ifdef __APPLE__ // its linker only takes addresses at multiples of 8
#define PACKED
#else
#define PACKED __attribute__((packed))
#endif
static struct PACKED {
	char c; int *p; short s; const char *name;
} tight[] = {{1, &order, -2, "tight"}, {3, 0, 4, "er"}};
static union { char c[8]; uint64_t x; } zero;

NOINLINE static const char *name(int x) {
	switch (x) {
	case 1: return "one"; case 2: return "two"; case 3: return "three";
	case 5: return "five"; case 8: return "eight"; case 13: return "thirteen";
	case -1: return "minus one"; case 1 << 30: return "a lot";
	}
	return "?";
}

NOINLINE static int go(int x) {
	static const void *const where[] = {&&a, &&b, &&c};
	int n = 0;
next:
	if (x == 0)
		return n;
	goto *where[x % 3];
a:	n += 1; x /= 3; goto next;
b:	n += 10; x -= 1; goto next;
c:	n += 100; x /= 2; goto next;
}

// The `goto *` can only go to one place, so LLVM makes a `goto` of it.
NOINLINE static int label(int n) {
	static void *const where[] = {&&here};
	void *to = where[n];
	__asm__("" : "+r"(to));
	goto *to;
here:
	return n + 17;
}

// A type for eight numbers. The machine does the work for each one.
typedef int eight __attribute__((vector_size(32)));
NOINLINE static eight vector(eight x, eight y) {
	eight by = {1, 4, 2, 8, 3, 3, 1 << 30, 7};
	return x / by + y % by + (x < y) - (x >> by % 32);
}

// LLVM knows library functions for these. Ours does not have them.
NOINLINE static long count(const int *p) {
	const int *s = p;
	while (*s)
		s++;
	return s - p;
}
NOINLINE static int copy(char *to, const char *s) {
	int n = sprintf(to, "%s", s);
	return n + (memcmp(to, words[n % 3], 4) == 0);
}

// An `asm` without text hides a value from LLVM.
NOINLINE static long hidden(int a, long b, u128 c) {
	int in, new, mem = 3;
	__asm__("" : "=r"(in) : "0"(a));
	__asm__("" : "=r"(new));
	__asm__ volatile("" : "+r"(b), "+r"(c) : "r"(&mem), "m"(mem) : "memory", "cc");
	__asm__ volatile("" : "+m"(mem) : "g"(a), "i"(4));
	return in + b * 2 + (long)(c >> 60) + mem + (new & 0);
}

// The library's malloc() and calloc() are in the program, and LLVM has its own
// idea of what functions with these names do.
NOINLINE static int allocate(size_t n) {
	char *a = realloc(0, n), *b = realloc(0, n);
	int *zero = malloc(n * 4);
	memset(zero, 0, n * 4);
	strcpy(a, "one");
	strcpy(b, "two");
	int same = a == b || strcmp(a, "one") || zero[n - 1];
	free(zero);
	free(b);
	free(a);
	return same;
}

static _Atomic int ticks;
NOINLINE static int tick(int n) {
	long x = n, want = 3;
	ticks += n;
	ticks ^= 5;
	__atomic_fetch_add(&x, 4, __ATOMIC_SEQ_CST);
	int same = __atomic_compare_exchange_n(&x, &want, 9, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);
	return ticks * 100 + x * 10 + same + want;
}

// There is no arithmetic for `double`, but a program can bring its own. For LLVM
// a call to this one is not a call until it is too late to look for the function.
double floor(double x) {
	uint64_t bits;
	memcpy(&bits, &x, 8);
	int from = 1075 - (bits >> 52); // the first bit that stays; only for 1 <= x < 2^52
	bits = bits >> from << from;
	memcpy(&x, &bits, 8);
	return x;
}

// two names that are only different in what is not a letter for the assembler
volatile int é = 1, è = 20;

// an address that `con` has no room for, before something is added to it
NOINLINE static int offset(long n) { return words[n - 3000000][0]; }

// a frame that is too big for the offsets of loads and stores
NOINLINE static long far(int n) {
	volatile char pad[3000];
	volatile long x[600];
	pad[n] = n;
	x[n] = n * 2;
	x[599] = 5;
	x[1] = 9;
	return pad[n] + x[n] + x[599] + x[1];
}

NOINLINE static void bits(uint64_t x) {
	uint32_t w = x;
	printf("%d %d %d %d %d %d\n", __builtin_popcountll(x), __builtin_popcount(w),
	       __builtin_clzll(x | 1), __builtin_clz(w | 1), __builtin_ctzll(x | 1ull << 63),
	       __builtin_ctz(w | 1u << 31));
	printf("%lx %x %x %lx %x\n", (long)__builtin_bswap64(x), __builtin_bswap32(w),
	       __builtin_bswap16(w), (long)(x << 13 | x >> 51), w << 7 | w >> 25);
	int64_t s = x;
	printf("%ld %ld %ld %lu %lu %lu\n", (long)(s / 10), (long)(s % 10), (long)(s / -7),
	       (long)(x / 10), (long)(x % 1000), (long)(x / 7));
	int32_t a = w, sum, product;
	int over = __builtin_add_overflow(a, 0x7000000, &sum);
	over = over * 2 + __builtin_mul_overflow(a, 77, &product);
	long lsum, lproduct;
	over = over * 2 + __builtin_sub_overflow(s, 1l << 62, &lsum);
	over = over * 2 + __builtin_mul_overflow(s, 3l, &lproduct);
	printf("%d %d %d %ld %ld\n", over, sum, product, lsum, lproduct);
	printf("%d %d %d %d\n", (int8_t)w >> 3, (int16_t)w * 5, (uint8_t)w < (int8_t)(w >> 8),
	       (int)(x >> 60) - 9);
}

struct __attribute__((packed)) odd { char c; int i; short s; long l; };
NOINLINE static long unaligned(struct odd *o) {
	o->i += 3; o->l ^= o->i; o->s--;
	return o->l + o->s;
}
struct fields { unsigned a : 3; int b : 11; unsigned long c : 40; int d : 5; };
NOINLINE static long fields(struct fields *f, int x) {
	f->a += x; f->b -= x; f->c = f->c * 5 + x; f->d ^= x;
	return f->a + f->b + (long)f->c + f->d;
}

int main(void) {
	unsigned more[74];
	for (int i = 0; i < 74; i++)
		more[i] = i * 2654435761u;
	printf("crowd %u %u\n", crowd(1, 10, more), crowd(12345, 7, more));
	printf("guarded %u %u\n", guarded(100, 7, 9, more, (volatile int[10]){1, 0, 1, 1, 1}), guarded(100, 0, 9, more, (volatile int[10]){0}));
	long third = calls((u128)more[5] << 90, more[6]);
	printf("calls %u %lx\n", notes, third);
	printf("vla %ld %ld %d %lx\n", vla(40), nest(20), aligned(1), divide(50, (u128)77 << 90));

	struct two t = pointer(14);
	struct three s = three((struct three){1, 2, 3}, t.b);
	struct big b = big(big((struct big){{1, 2, 3}}, 4), t.b);
	uintptr_t where = (uintptr_t)pointer % 16;
	printf("structs %d %ld %d, %ld %ld %ld, %d %d %d\n", where != 0, t.a, t.b, s.a, s.b, s.c, b.a[0], b.a[2],
	       b.a[8]);

	u128 x = mul((u128)0x123456789abcdefull << 40 | 77, (u128)3 << 65 | 0xfedcba9876543210ull);
	printf("int128 %lx %lx %d\n", (long)(x >> 64), (long)x, x > (u128)1 << 100);
	x = x / 1000003 + x % 12345678901ull;
	printf("int128 %lx %lx\n", (long)(x >> 64), (long)x);
	__int128 y = -(__int128)x / 1234567 + -(__int128)x % 1000000007;
	printf("int128 %lx %lx\n", (long)(y >> 64), (long)y);
	printf("wide %ld\n", wide(3, 1, x, 2, x >> 3, -3, ~x));

	volatile double exact = 1234.75;
	double whole = floor(exact);
	long number;
	memcpy(&number, &whole, 8);
	printf("floor %lx\n", number);
	printf("constructors %d, names %d\n", order, é + è);
	for (int i = 0; i < 2; i++)
		printf("%s %d\n", table[i].name, table[i].f(*table[i].arg, 3));
	printf("%s %s %lu\n", words[order % 3], words[order % 2], (long)zero.x);
	for (int i = 0; i < 2; i++)
		printf("%d %d %d %s\n", tight[i].c, tight[i].p == &order, tight[i].s, tight[i].name);
	char text[9];
	printf("%ld %d %s\n", count((int[]){3, -1, 1 << 31, 0}), copy(text, words[more[0]]), text);
	printf("%d %d\n", tick(more[0] + 7), allocate(more[0] + 10));
	for (int i = -1; i < 14; i++)
		printf("%s ", name(i));
	printf("%s\n", name(1 << 30));
	printf("hidden %ld\n", hidden(-5, 1l << 40, (u128)77 << 64));
	printf("goto %d %d %d\n", go(123456), go(65535), label(more[0]));
	eight v = {73, -9123, 32761, -8191, -9, 9, -(1 << 30), 12345678};
	v = vector(v, vector(-v, v / 3));
	for (int i = 0; i < 8; i++)
		printf("%d ", v[i]);
	printf("\n");
	printf("far %ld %d\n", far(100), offset(3000002 + more[0]));

	bits(0x8123456789abcdef);
	bits(1000);
	bits(-1);
	bits((uint64_t)INT32_MIN);

	struct odd o = {1, 2, 3, 4};
	// one call per statement: C does not say which argument is computed first
	long once = unaligned(&o);
	printf("odd %ld %ld\n", once, unaligned(&o));
	struct fields f = {5, -100, 1ul << 39, -9};
	once = fields(&f, 3);
	printf("fields %ld %ld\n", once, fields(&f, 300));
	__asm__ volatile("" : : : "memory");
	return never(5).b;
}
