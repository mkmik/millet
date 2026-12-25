/* loops over arrays: primes, eight queens, a matrix product */
#include <stdio.h>
#include <string.h>

#define N 2000
static char composite[N];
static int board[8], solutions;

static int sieve(void)
{
	int i, j, n = 0;

	for (i = 2; i < N; i++) {
		if (composite[i])
			continue;
		n++;
		for (j = i * i; j < N; j += i)
			composite[j] = 1;
	}
	return n;
}

static void queens(int row)
{
	int col, r;

	if (row == 6) {
		solutions++;
		return;
	}
	for (col = 0; col < 6; col++) {
		for (r = 0; r < row; r++)
			if (board[r] == col || board[r] - col == row - r || col - board[r] == row - r)
				break;
		if (r == row) {
			board[row] = col;
			queens(row + 1);
		}
	}
}

static long matrix(void)
{
	static short a[8][8], b[8][8];
	long c[8][8], trace = 0;
	int i, j, k;

	for (i = 0; i < 8; i++)
		for (j = 0; j < 8; j++) {
			a[i][j] = i * 100 - j;
			b[i][j] = j * 77 + i;
		}
	memset(c, 0, sizeof c);
	for (i = 0; i < 8; i++)
		for (j = 0; j < 8; j++)
			for (k = 0; k < 8; k++)
				c[i][j] += a[i][k] * b[k][j];
	for (i = 0; i < 8; i++)
		trace += c[i][i];
	return trace;
}

int main(void)
{
	int n = sieve();

	queens(0);
	printf("%d primes, %d solutions, trace %ld\n", n, solutions, matrix());
	return 0;
}
