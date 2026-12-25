/* arrays, pointers, function pointers */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int up(const void *a, const void *b)
{
	return *(int *)a - *(int *)b;
}

static int bylength(const void *a, const void *b)
{
	const char *s = *(char **)a, *t = *(char **)b;
	int n = strlen(s) - strlen(t);

	return n ? n : strcmp(s, t);
}

static void insertion(int *a, int n)
{
	int i, j, x;

	for (i = 1; i < n; i++) {
		x = a[i];
		for (j = i; j > 0 && a[j-1] > x; j--)
			a[j] = a[j-1];
		a[j] = x;
	}
}

static void quick(int *a, int n)
{
	int i, j, p, t;

	if (n < 2)
		return;
	p = a[n / 2];
	for (i = 0, j = n - 1;; i++, j--) {
		while (a[i] < p)
			i++;
		while (a[j] > p)
			j--;
		if (i >= j)
			break;
		t = a[i], a[i] = a[j], a[j] = t;
	}
	quick(a, i);
	quick(a + i, n - i);
}

static void lib(int *a, int n) { qsort(a, n, sizeof *a, up); }

int main(void)
{
	static struct {
		char *name;
		void (*sort)(int *, int);
	} how[] = {{"insertion", insertion}, {"quick", quick}, {"library", lib}};
	char *words[] = {"millet", "belt", "a", "bundle", "of", "wheat", "is", "one"};
	int a[40], i, k;

	for (k = 0; k < 3; k++) {
		for (i = 0; i < 40; i++)
			a[i] = (i * 7919 + k) % 101 - 50;
		how[k].sort(a, 40);
		printf("%s:", how[k].name);
		for (i = 0; i < 40; i++)
			printf(" %d", a[i]);
		printf("\n");
	}
	qsort(words, 8, sizeof words[0], bylength);
	for (i = 0; i < 8; i++)
		puts(words[i]);
	return 0;
}
