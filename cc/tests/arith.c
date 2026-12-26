/* every width and signedness, where the 64-bit machine could show through */
#include <limits.h>
#include <stdint.h>
#include <stdio.h>

int ints[] = {0, 1, -1, 7, -7, 100, 0x7fffffff, INT_MIN, 0x12345678};
long longs[] = {0, 1, -1, 0x123456789abcdef0, LONG_MIN, LONG_MAX, 1l << 40};
#define N(a) (sizeof(a) / sizeof(a)[0])

static void
pair(int a, int b)
{
	unsigned u = a, v = b;

	printf("%d %d: %d %d %d", a, b, (int)(u + v), (int)(u - v), (int)(u * v));
	if (b && !(a == INT_MIN && b == -1))
		printf(" %d %d", a / b, a % b);
	if (v)
		printf(" %u %u", u / v, u % v);
	printf(" %x %x %x", a & b, a | b, a ^ ~b);
	printf(" %d%d%d%d%d%d", a < b, a <= b, a == b, a != b, a > b, a >= b);
	printf(" %d%d%d%d", u < v, u <= v, u > v, u >= v);
	printf(" %x %x %x\n", u << (b & 31), u >> (b & 31), a >> (b & 31));
}

static void
lpair(long a, long b)
{
	unsigned long u = a, v = b;

	printf("%ld %ld: %lx %lx %lx", a, b, u + v, u - v, u * v);
	if (b && !(a == LONG_MIN && b == -1))
		printf(" %ld %ld", a / b, a % b);
	if (v)
		printf(" %lu %lu", u / v, u % v);
	printf(" %d%d%d %d%d", a < b, a <= b, a == b, u < v, u <= v);
	printf(" %lx %lx %lx\n", u << (b & 63), u >> (b & 63), a >> (b & 63));
}

static void
narrow(long n)
{
	int8_t i8 = n;
	uint8_t u8 = n;
	int16_t i16 = n;
	uint16_t u16 = n;
	int32_t i32 = n;
	uint32_t u32 = n;

	printf("%lx: %d %d %d %d %d %u\n", n, i8, u8, i16, u16, i32, u32);
	i8++, u8--, i16 += 1000, u16 -= 1000, i32 ^= 0x55, u32 >>= 3;
	printf("    %d %d %d %d %d %u\n", i8, u8, i16, u16, i32, u32);
	printf("    %ld %lu %ld\n", (long)i32 * 3, (unsigned long)u32 << 4, (long)(u32 + 1) - i16);
}

int
main(void)
{
	int i, j;

	for (i = 0; i < N(ints); i++)
		for (j = 0; j < N(ints); j++)
			pair(ints[i], ints[j]);
	for (i = 0; i < N(longs); i++)
		for (j = 0; j < N(longs); j++)
			lpair(longs[i], longs[j]);
	for (i = 0; i < N(longs); i++)
		narrow(longs[i] ^ 0x8081);
	return 0;
}
