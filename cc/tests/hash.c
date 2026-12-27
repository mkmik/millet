/* 32-bit arithmetic: CRC-32, SHA-256, xorshift */
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static uint32_t crc(const char *s, int n)
{
	uint32_t c = ~0u;
	int k;

	while (n--) {
		c ^= (unsigned char)*s++;
		for (k = 0; k < 8; k++)
			c = c >> 1 ^ (c & 1 ? 0xedb88320 : 0);
	}
	return ~c;
}

static uint32_t ror(uint32_t x, int n) { return x >> n | x << (32 - n); }

/* the constants are the first bits of roots of primes; work them out */
static uint32_t root(uint32_t p, int cube)
{
	uint64_t lo = 0, hi = 1ull << 36, mid; /* 4.32 bits, as root < 16 */
	uint64_t h, l, sq;

	while (hi - lo > 1) {
		mid = (lo + hi) / 2;
		/* mid^2 with 32 bits after the point, rounded down */
		h = mid >> 32, l = mid & 0xffffffff;
		sq = (h * h << 32) + 2 * h * l + (l * l >> 32);
		if (cube)
			sq = (sq >> 32) * mid + ((sq & 0xffffffff) * h) + ((sq & 0xffffffff) * l >> 32);
		if (sq >> 32 >= p)
			hi = mid;
		else
			lo = mid;
	}
	return lo;
}

static void sha256(const char *msg, unsigned n)
{
	static uint32_t k[64];
	uint32_t w[64], h[8], v[8], t1, t2;
	unsigned char block[64] = {0};
	int i, p, d, np;

	for (p = 2, np = 0; np < 64; p++) {
		for (d = 2; d * d <= p && p % d; d++)
			;
		if (d * d <= p)
			continue;
		if (np < 8)
			h[np] = root(p, 0);
		k[np++] = root(p, 1);
	}
	memcpy(block, msg, n); /* one block will do */
	block[n] = 0x80;
	block[62] = n * 8 >> 8;
	block[63] = n * 8;
	for (i = 0; i < 16; i++)
		w[i] = block[4*i] << 24 | block[4*i+1] << 16 | block[4*i+2] << 8 | block[4*i+3];
	for (; i < 64; i++) {
		t1 = ror(w[i-15], 7) ^ ror(w[i-15], 18) ^ w[i-15] >> 3;
		t2 = ror(w[i-2], 17) ^ ror(w[i-2], 19) ^ w[i-2] >> 10;
		w[i] = w[i-16] + t1 + w[i-7] + t2;
	}
	memcpy(v, h, sizeof v);
	for (i = 0; i < 64; i++) {
		t1 = v[7] + (ror(v[4], 6) ^ ror(v[4], 11) ^ ror(v[4], 25))
			+ (v[4] & v[5] ^ ~v[4] & v[6]) + k[i] + w[i];
		t2 = (ror(v[0], 2) ^ ror(v[0], 13) ^ ror(v[0], 22))
			+ (v[0] & v[1] ^ v[0] & v[2] ^ v[1] & v[2]);
		memmove(v + 1, v, 7 * sizeof v[0]);
		v[4] += t1;
		v[0] = t1 + t2;
	}
	for (i = 0; i < 8; i++)
		printf("%08x", h[i] + v[i]);
	printf("\n");
}

int main(void)
{
	const char *s = "The quick brown fox jumps over the lazy dog";
	uint32_t x = 2463534242;
	uint64_t y = 88172645463325252;
	int i;

	printf("%08x\n", crc(s, strlen(s)));
	sha256("abc", 3);
	sha256(s, strlen(s));
	for (i = 0; i < 100; i++) {
		x ^= x << 13, x ^= x >> 17, x ^= x << 5;
		y ^= y << 13, y ^= y >> 7, y ^= y << 17;
	}
	printf("%u %lu\n", x, y);
	uint64_t row[] = {1, 2, 3, 4, 5};
	memmove(row, row + 1, 4 * sizeof row[0]);
	for (i = 0; i < 5; i++)
		printf("%lu ", (unsigned long)row[i]);
	printf("\n");
	return 0;
}
