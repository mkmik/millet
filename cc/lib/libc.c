/* The part of the C library that small programs need. mcc compiles it with
 * every program; what a program does not use is left out of its image. */
#include <ctype.h>
#include <limits.h>
#include <millet.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- string.h ---- */

/* struct copies come here too, so it is worth to go by eight bytes */
void *
memcpy(void *restrict to, const void *restrict from, size_t n)
{
	unsigned char *d = to;
	const unsigned char *s = from;

	if (((uintptr_t)d | (uintptr_t)s) % 8 == 0)
		for (; n >= 8; n -= 8, d += 8, s += 8)
			*(uint64_t *)d = *(const uint64_t *)s;
	for (; n; n--)
		*d++ = *s++;
	return to;
}

void *
memmove(void *to, const void *from, size_t n)
{
	unsigned char *d = to;
	const unsigned char *s = from;

	if ((uintptr_t)d - (uintptr_t)s < n) {
		while (n--)
			d[n] = s[n];
		return to;
	}
	/* not memcpy(): the end of `to` can be the start of `from` */
	if (((uintptr_t)d | (uintptr_t)s) % 8 == 0)
		for (; n >= 8; n -= 8, d += 8, s += 8)
			*(uint64_t *)d = *(const uint64_t *)s;
	for (; n; n--)
		*d++ = *s++;
	return to;
}

void *
memset(void *to, int c, size_t n)
{
	unsigned char *d = to;
	uint64_t w = (unsigned char)c * 0x0101010101010101;

	for (; n && (uintptr_t)d % 8; n--)
		*d++ = c;
	for (; n >= 8; n -= 8, d += 8)
		*(uint64_t *)d = w;
	for (; n; n--)
		*d++ = c;
	return to;
}

void *
memchr(const void *p, int c, size_t n)
{
	const unsigned char *s = p;

	for (; n; n--, s++)
		if (*s == (unsigned char)c)
			return (void *)s;
	return 0;
}

int
memcmp(const void *p, const void *q, size_t n)
{
	const unsigned char *a = p, *b = q;

	for (; n; n--, a++, b++)
		if (*a != *b)
			return *a - *b;
	return 0;
}

size_t
strlen(const char *s)
{
	const char *p = s;

	while (*p)
		p++;
	return p - s;
}

int
strncmp(const char *a, const char *b, size_t n)
{
	for (; n; n--, a++, b++)
		if (*a != *b || !*a)
			return *(const unsigned char *)a - *(const unsigned char *)b;
	return 0;
}

int
strcmp(const char *a, const char *b)
{
	return strncmp(a, b, SIZE_MAX);
}

char *
strcpy(char *restrict to, const char *restrict from)
{
	return memcpy(to, from, strlen(from) + 1);
}

char *
strncpy(char *restrict to, const char *restrict from, size_t n)
{
	size_t i;

	for (i = 0; i < n && from[i]; i++)
		to[i] = from[i];
	memset(to + i, 0, n - i);
	return to;
}

char *
strcat(char *restrict to, const char *restrict from)
{
	strcpy(to + strlen(to), from);
	return to;
}

char *
strchr(const char *s, int c)
{
	return memchr(s, c, strlen(s) + 1);
}

char *
strrchr(const char *s, int c)
{
	size_t n = strlen(s) + 1;

	while (n--)
		if (s[n] == (char)c)
			return (char *)s + n;
	return 0;
}

char *
strstr(const char *s, const char *what)
{
	size_t n = strlen(what);

	do
		if (strncmp(s, what, n) == 0)
			return (char *)s;
	while (*s++);
	return 0;
}

/* ---- ctype.h ---- */

int isdigit(int c) { return (unsigned)c - '0' < 10; }
int islower(int c) { return (unsigned)c - 'a' < 26; }
int isupper(int c) { return (unsigned)c - 'A' < 26; }
int isalpha(int c) { return islower(c | 32); }
int isalnum(int c) { return isalpha(c) || isdigit(c); }
int isxdigit(int c) { return isdigit(c) || ((unsigned)c | 32) - 'a' < 6; }
int isspace(int c) { return c == ' ' || (unsigned)c - '\t' < 5; }
int isprint(int c) { return (unsigned)c - ' ' < 95; }
int ispunct(int c) { return isprint(c) && c != ' ' && !isalnum(c); }
int tolower(int c) { return isupper(c) ? c | 32 : c; }
int toupper(int c) { return islower(c) ? c & ~32 : c; }

/* ---- stdlib.h ---- */

_Noreturn void
exit(int status)
{
	__sys0(status);
	for (;;)
		;
}

_Noreturn void
abort(void)
{
	exit(134); /* what a shell says for SIGABRT */
}

_Noreturn void
__assert_fail(const char *what, const char *file, int line)
{
	printf("%s:%d: assertion failed: %s\n", file, line, what);
	abort();
}

/* The heap goes from the end of the data up to the stack. Every block has a
 * header with its size, free ones are in a list ordered by address. */
union header {
	struct {
		union header *next;
		size_t size; /* in headers, with this one */
	};
	char align[16];
};

extern union header __heap[]; /* qbe puts it after the data */
static union header *brk, *freelist;

void *
malloc(size_t n)
{
	union header *h, **p, *stack;

	if (n > PTRDIFF_MAX)
		return 0;
	n = (n + 2*sizeof *h - 1) / sizeof *h;
	for (p = &freelist; (h = *p); p = &h->next)
		if (h->size >= n) {
			if (h->size == n)
				*p = h->next;
			else {
				h->size -= n;
				h += h->size;
				h->size = n;
			}
			return h + 1;
		}
	if (!brk)
		brk = __heap;
#ifdef __millet__
	stack = *(union header **)0x1000; /* the stack pointer */
#else /* bench/ compiles this for RISC-V, too */
	stack = (union header *)((uintptr_t)&n & -16);
#endif
	if (stack - brk < n + 1024/sizeof *h) /* leave some room for calls */
		return 0;
	h = brk;
	brk += n;
	h->size = n;
	return h + 1;
}

void
free(void *ptr)
{
	union header *h, *prev, *next;

	if (!ptr)
		return;
	h = (union header *)ptr - 1;
	prev = 0;
	for (next = freelist; next && next < h; next = next->next)
		prev = next;
	h->next = next;
	if (next && h + h->size == next) {
		h->size += next->size;
		h->next = next->next;
	}
	if (!prev)
		freelist = h;
	else if (prev + prev->size == h) {
		prev->size += h->size;
		prev->next = h->next;
	} else
		prev->next = h;
}

void *
calloc(size_t n, size_t size)
{
	void *p;

	if (size && n > SIZE_MAX / size)
		return 0;
	p = malloc(n * size);
	return p ? memset(p, 0, n * size) : 0;
}

void *
realloc(void *old, size_t n)
{
	void *p;
	size_t had;

	if (!old)
		return malloc(n);
	had = (((union header *)old)[-1].size - 1) * sizeof(union header);
	if (n <= had)
		return old;
	if ((p = malloc(n))) {
		memcpy(p, old, had);
		free(old);
	}
	return p;
}

int abs(int n) { return n < 0 ? -n : n; }
long labs(long n) { return n < 0 ? -n : n; }

long
strtol(const char *restrict s, char **restrict end, int base)
{
	const char *p = s;
	unsigned long n = 0, max;
	int neg, d, any = 0, over = 0;

	while (isspace(*p))
		p++;
	neg = *p == '-';
	if (*p == '-' || *p == '+')
		p++;
	if ((base == 0 || base == 16) && *p == '0' && (p[1] | 32) == 'x'
	    && isxdigit(p[2])) {
		p += 2;
		base = 16;
	}
	if (base == 0)
		base = *p == '0' ? 8 : 10;
	max = (unsigned long)LONG_MAX + neg;
	for (;; p++) {
		if (isdigit(*p))
			d = *p - '0';
		else if (isalpha(*p))
			d = (*p | 32) - 'a' + 10;
		else
			break;
		if (d >= base)
			break;
		any = 1;
		if (over || n > (max - d) / base)
			over = 1;
		else
			n = n * base + d;
	}
	if (end)
		*end = (char *)(any ? p : s);
	if (over)
		n = max;
	return neg ? -n : n;
}

int atoi(const char *s) { return strtol(s, 0, 10); }

static uint64_t seed = 1;

void srand(unsigned n) { seed = n; }

int
rand(void)
{
	seed = seed * 6364136223846793005 + 1;
	return seed >> 33;
}

static void
swap(char *a, char *b, size_t n)
{
	char c;

	for (; n; n--) {
		c = *a;
		*a++ = *b;
		*b++ = c;
	}
}

/* heap sort: no recursion, and no slow case */
void
qsort(void *base, size_t n, size_t size,
	int (*cmp)(const void *, const void *))
{
	char *a = base;
	size_t top, i, kid;

	if (n < 2)
		return;
	for (top = n / 2; n > 1;) {
		if (top > 0)
			top--;
		else
			swap(a, a + --n * size, size);
		for (i = top; (kid = 2*i + 1) < n; i = kid) {
			if (kid + 1 < n && cmp(a + kid*size, a + (kid+1)*size) < 0)
				kid++;
			if (cmp(a + i*size, a + kid*size) >= 0)
				break;
			swap(a + i*size, a + kid*size, size);
		}
	}
}

/* ---- stdio.h ---- */

int getchar(void) { return __sys3(); }

int
putchar(int c)
{
	__sys4((unsigned char)c);
	return (unsigned char)c;
}

int
puts(const char *s)
{
	__sys1(1, s, strlen(s));
	return putchar('\n');
}

struct out {
	char *buf; /* null: print it */
	size_t size, n;
};

static void
put(struct out *o, const char *s, size_t n)
{
	size_t i;

	if (!o->buf)
		__sys1(1, s, n);
	else
		for (i = 0; i < n && o->n + i < o->size; i++)
			o->buf[o->n + i] = s[i];
	o->n += n;
}

static void
pad(struct out *o, char c, int n)
{
	for (; n > 0; n--)
		put(o, &c, 1);
}

/* everything but floating point, wide characters and %n */
static int
format(struct out *o, const char *f, va_list ap)
{
	enum { Left = 1, Zero = 2, Plus = 4, Space = 8, Alt = 16 };
	const char *s;
	char tmp[24], sign[2], c;
	int flags, width, prec, n, drop, base, digit, nsign, zeros;
	size_t len;
	unsigned long v;

	for (; *f; f++) {
		for (s = f; *f && *f != '%'; f++)
			;
		if (f != s)
			put(o, s, f - s);
		if (!*f++)
			break;
		for (flags = 0;; f++)
			if (*f == '-')
				flags |= Left;
			else if (*f == '0')
				flags |= Zero;
			else if (*f == '+')
				flags |= Plus;
			else if (*f == ' ')
				flags |= Space;
			else if (*f == '#')
				flags |= Alt;
			else
				break;
		for (width = prec = -1;; f++) {
			n = 0;
			if (*f == '*') {
				n = va_arg(ap, int);
				f++;
			} else
				for (; isdigit(*f); f++)
					n = n * 10 + *f - '0';
			if (width >= 0) {
				prec = n;
				break;
			}
			if (n < 0) {
				flags |= Left;
				n = -n;
			}
			width = n;
			if (*f != '.')
				break;
		}
		for (drop = 32;; f++) /* bits to ignore */
			if (*f == 'h')
				drop += (64 - drop) / 2;
			else if (*f == 'l' || *f == 'z' || *f == 'j' || *f == 't')
				drop = 0;
			else
				break;

		c = *f;
		nsign = zeros = base = 0;
		s = tmp;
		len = 1;
		switch (c) {
		case 'c':
			tmp[0] = va_arg(ap, int);
			break;
		case '%':
			tmp[0] = c;
			break;
		case 's':
			s = va_arg(ap, const char *);
			if (!s)
				s = "(null)";
			for (len = 0; len != prec && s[len]; len++)
				;
			break;
		case 'p':
			flags |= Alt;
			drop = 0;
			/* fall through */
		case 'x':
		case 'X':
			base = 6;
			/* fall through */
		case 'd':
		case 'i':
		case 'u':
			base += 2;
			/* fall through */
		case 'o':
			base += 8;
			/* arguments take up eight bytes, whatever their size */
			v = va_arg(ap, unsigned long) << drop;
			if (c == 'd' || c == 'i') {
				v = (long)v >> drop;
				if ((long)v < 0) {
					sign[nsign++] = '-';
					v = -v;
				} else if (flags & (Plus|Space))
					sign[nsign++] = flags & Plus ? '+' : ' ';
			} else
				v >>= drop;
			if (flags & Alt && base == 16 && (v || c == 'p')) {
				sign[nsign++] = '0';
				sign[nsign++] = c == 'X' ? c : 'x';
			}
			s = tmp + sizeof tmp;
			for (; v; v /= base) {
				digit = v % base;
				if (digit > 9)
					digit += (c == 'X' ? 'A' : 'a') - '0' - 10;
				*(char *)--s = '0' + digit;
			}
			len = tmp + sizeof tmp - s;
			if (flags & Alt && base == 8 && prec <= (int)len)
				prec = len + 1;
			if (prec < 0) {
				prec = 1;
				if ((flags & (Zero|Left)) == Zero && width > nsign)
					prec = width - nsign;
			}
			zeros = prec - (int)len;
			if (zeros < 0)
				zeros = 0;
			break;
		default:
			return -1;
		}
		width -= nsign + zeros + len;
		if (!(flags & Left))
			pad(o, ' ', width);
		put(o, sign, nsign);
		pad(o, '0', zeros);
		put(o, s, len);
		if (flags & Left)
			pad(o, ' ', width);
	}
	return o->n;
}

int
vprintf(const char *restrict f, va_list ap)
{
	struct out o = {0};

	return format(&o, f, ap);
}

int
vsnprintf(char *restrict buf, size_t size, const char *restrict f, va_list ap)
{
	struct out o = {buf ? buf : "", size, 0};
	int n;

	n = format(&o, f, ap);
	if (size)
		buf[o.n < size ? o.n : size - 1] = 0;
	return n;
}

int
printf(const char *restrict f, ...)
{
	struct out o = {0};
	va_list ap;
	int n;

	va_start(ap, f);
	n = format(&o, f, ap);
	va_end(ap);
	return n;
}

int
sprintf(char *restrict buf, const char *restrict f, ...)
{
	va_list ap;
	int n;

	va_start(ap, f);
	n = vsnprintf(buf, INT_MAX, f, ap);
	va_end(ap);
	return n;
}

int
snprintf(char *restrict buf, size_t size, const char *restrict f, ...)
{
	va_list ap;
	int n;

	va_start(ap, f);
	n = vsnprintf(buf, size, f, ap);
	va_end(ap);
	return n;
}
