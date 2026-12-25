/* a calculator: reads expressions, one a line, from the input */
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>

static int c;
static long vars[26];
static char *error;

static long expr(int level);

static void next(void)
{
	do
		c = getchar();
	while (c == ' ' || c == '\t');
}

static long atom(void)
{
	long n = 0;

	switch (c) {
	case '(':
		next();
		n = expr(0);
		if (c != ')')
			error = "missing )";
		else
			next();
		return n;
	case '-':
		next();
		return -atom();
	case '~':
		next();
		return ~atom();
	}
	if (isdigit(c)) {
		for (; isdigit(c); next())
			n = n * 10 + c - '0';
		return n;
	}
	if (islower(c)) {
		n = vars[c - 'a'];
		next();
		return n;
	}
	error = "expected a number";
	return 0;
}

static int prec(int op)
{
	switch (op) {
	case '|': return 1;
	case '^': return 2;
	case '&': return 3;
	case '<': case '>': return 4;
	case '+': case '-': return 5;
	case '*': case '/': case '%': return 6;
	default: return 0;
	}
}

static long apply(int op, long a, long b)
{
	switch (op) {
	case '|': return a | b;
	case '^': return a ^ b;
	case '&': return a & b;
	case '<': return a << b;
	case '>': return a >> b;
	case '+': return a + b;
	case '-': return a - b;
	case '*': return a * b;
	}
	if (b == 0) {
		error = "division by zero";
		return 0;
	}
	return op == '/' ? a / b : a % b;
}

static long expr(int level)
{
	long a = atom();
	int op;

	while (!error && prec(c) > level) {
		op = c;
		next();
		a = apply(op, a, expr(prec(op)));
	}
	return a;
}

int main(void)
{
	int line, bad = 0, var;
	long v;

	for (line = 1, next(); c != EOF; line++, next()) {
		if (c == '\n')
			continue;
		error = 0;
		var = -1;
		if (c == '=') {
			next();
			if (islower(c))
				var = c - 'a';
			next();
		}
		v = expr(0);
		if (!error && c != '\n')
			error = "unexpected character";
		if (error) {
			printf("%d: %s\n", line, error);
			bad++;
		} else if (var >= 0)
			vars[var] = v;
		else
			printf("%ld\n", v);
		while (c != '\n' && c != EOF)
			next();
	}
	return bad;
}
