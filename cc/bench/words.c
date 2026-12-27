/* count the words of a text in a hash table with chains on the heap, and print
   the most common ones: strings, malloc, pointers, qsort */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define BUCKETS 512

struct word { struct word *next; int count; char text[]; };

static struct word *bucket[BUCKETS];
static int different;

static void count(const char *s, int n)
{
	unsigned h = 2166136261u;
	struct word *w;
	int i;

	for (i = 0; i < n; i++)
		h = (h ^ s[i]) * 16777619;
	h = (h ^ h >> 15) % BUCKETS;
	for (w = bucket[h]; w; w = w->next)
		if (!strncmp(w->text, s, n) && !w->text[n]) {
			w->count++;
			return;
		}
	w = malloc(sizeof *w + n + 1);
	if (!w)
		abort();
	memcpy(w->text, s, n);
	w->text[n] = 0;
	w->count = 1;
	w->next = bucket[h];
	bucket[h] = w;
	different++;
}

static int more(const void *a, const void *b)
{
	const struct word *v = *(struct word **)a, *w = *(struct word **)b;

	return v->count != w->count ? w->count - v->count : strcmp(v->text, w->text);
}

/* words of two to four syllables, the first syllables more often */
static int make_text(char *s, int size)
{
	static const char syllable[16][3] = {
		"mi", "la", "be", "to", "ru", "sa", "ne", "ko",
		"du", "pi", "va", "ge", "zo", "hy", "fe", "ju",
	};
	unsigned x = 42, r;
	int n = 0, k;

	while (n + 10 < size) {
		x = x * 1103515245 + 12345;
		r = x >> 8;
		for (k = 2 + (r & 1) + (r >> 1 & 1); k > 0; k--) {
			x = x * 1103515245 + 12345;
			r = (x >> 16 & 15) * (x >> 20 & 15) >> 4;
			memcpy(s + n, syllable[r], 2);
			n += 2;
		}
		s[n++] = ' ';
	}
	return n;
}

int main(void)
{
	static char text[40000];
	struct word **all, *w;
	int size = make_text(text, sizeof text), i, k, n = 0;

	for (i = 0; i < size; i = k + 1) {
		for (k = i; text[k] != ' '; k++)
			;
		count(text + i, k - i);
		n++;
	}
	all = malloc(different * sizeof *all);
	if (!all)
		abort();
	for (i = k = 0; i < BUCKETS; i++)
		for (w = bucket[i]; w; w = w->next)
			all[k++] = w;
	qsort(all, different, sizeof *all, more);
	printf("%d words, %d different\n", n, different);
	for (i = 0; i < 8; i++)
		printf("%5d %s\n", all[i]->count, all[i]->text);
	return 0;
}
