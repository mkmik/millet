/* compress a text of 48 KB and unpack it again, the way LZ4 does it: a hash
   table finds earlier copies of the next four bytes */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define N (48 * 1024)
#define HASH 4096

static unsigned char text[N], packed[N + N / 8], again[N];
static int table[HASH];

static void make_text(void)
{
	static const char *const words[] = {
		"the ", "belt ", "of ", "a ", "mill ", "carries ", "every ", "value ",
		"until ", "it ", "falls ", "off, ", "and ", "nobody ", "misses ", "it.\n",
	};
	uint32_t x = 1;
	int n = 0, k;
	const char *w;

	while (n < N) {
		x = x * 1664525 + 1013904223;
		k = x >> 28;
		if ((x >> 20 & 15) == 0) { /* something new now and then */
			text[n++] = 'a' + (x >> 8) % 26;
			continue;
		}
		for (w = words[k]; *w && n < N; w++)
			text[n++] = *w;
	}
}

static uint32_t four(const unsigned char *p)
{
	return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24;
}

static unsigned char *literals(unsigned char *out, const unsigned char *from, int n)
{
	int k;

	for (; n > 0; n -= k, from += k, out += k) {
		k = n < 127 ? n : 127;
		*out++ = k;
		memcpy(out, from, k);
	}
	return out;
}

/* a byte below 128: so many literals follow; else a copy: length, distance */
static int pack(const unsigned char *in, int n, unsigned char *out)
{
	unsigned char *start = out;
	int i = 0, from = 0, at, len, h;

	while (i + 4 <= n) {
		h = four(in + i) * 2654435761u >> 20;
		at = table[h] - 1;
		table[h] = i + 1;
		if (at < 0 || i - at > 65535 || four(in + at) != four(in + i)) {
			i++;
			continue;
		}
		for (len = 4; len < 131 && i + len < n && in[at + len] == in[i + len]; len++)
			;
		out = literals(out, in + from, i - from);
		*out++ = 128 + len - 4;
		*out++ = i - at;
		*out++ = (i - at) >> 8;
		i += len;
		from = i;
	}
	return literals(out, in + from, n - from) - start;
}

static int unpack(const unsigned char *in, int n, unsigned char *out)
{
	const unsigned char *end = in + n, *copy;
	unsigned char *start = out;
	int k;

	while (in < end) {
		k = *in++;
		if (k < 128) {
			memcpy(out, in, k);
			in += k;
			out += k;
		} else {
			copy = out - (in[0] | in[1] << 8);
			in += 2;
			for (k -= 124; k > 0; k--)
				*out++ = *copy++;
		}
	}
	return out - start;
}

int main(void)
{
	int n, m;

	make_text();
	n = pack(text, N, packed);
	m = unpack(packed, n, again);
	printf("%d bytes, packed %d, unpacked %d, %s\n", N, n, m,
		memcmp(text, again, N) ? "different" : "the same");
	return 0;
}
