/* the heap: a binary tree and a list */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct node { struct node *left, *right; int key, count; };
struct item { struct item *next; char text[]; };

static struct node *insert(struct node *t, int key)
{
	if (!t) {
		t = malloc(sizeof *t);
		assert(t);
		*t = (struct node){.key = key};
	}
	if (key < t->key)
		t->left = insert(t->left, key);
	else if (key > t->key)
		t->right = insert(t->right, key);
	else
		t->count++;
	return t;
}

static int depth(const struct node *t)
{
	int l, r;

	if (!t)
		return 0;
	l = depth(t->left);
	r = depth(t->right);
	return 1 + (l > r ? l : r);
}

static void walk(struct node *t, void (*visit)(struct node *))
{
	struct node *right;

	for (; t; t = right) {
		walk(t->left, visit);
		right = t->right;
		visit(t);
	}
}

static void print(struct node *t) { printf("%dx%d ", t->key, t->count); }
static void drop(struct node *t) { free(t); }

int main(void)
{
	struct node *root = 0;
	struct item *list = 0, *i, *next, *prev;
	char *s, buf[16];
	unsigned n = 1;
	int k;

	for (k = 0; k < 60; k++) {
		n = n * 1103515245 + 12345;
		root = insert(root, n >> 16 & 31);
	}
	walk(root, print);
	printf("\ndepth %d\n", depth(root));
	walk(root, drop);

	for (k = 0; k < 10; k++) {
		sprintf(buf, "item %.*s", k, "0123456789");
		i = malloc(sizeof *i + strlen(buf) + 1);
		strcpy(i->text, buf);
		i->next = list;
		list = i;
	}
	for (prev = 0; list; list = next) {
		next = list->next;
		list->next = prev;
		prev = list;
	}
	s = 0;
	k = 0;
	for (i = prev; i; i = next) {
		next = i->next;
		s = realloc(s, k + strlen(i->text) + 2);
		k += sprintf(s + k, "%s;", i->text);
		free(i);
	}
	puts(s);
	return k;
}
