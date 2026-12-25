/* calls: deep, double, mutual, with more arguments than fit on the belt */
#include <stdio.h>

int fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }

int ack(int m, int n)
{
	return m == 0 ? n + 1 : ack(m - 1, n ? ack(m, n - 1) : 1);
}

int odd(unsigned n);
int even(unsigned n) { return n == 0 || odd(n - 1); }
int odd(unsigned n) { return n != 0 && even(n - 1); }

long gcd(long a, long b) { return b ? gcd(b, a % b) : a; }

int moves;
void hanoi(int n, char from, char to, char via, int *top)
{
	if (n == 0)
		return;
	hanoi(n - 1, from, via, to, top);
	if (n == *top)
		printf("disk %d: %c to %c\n", n, from, to);
	moves++;
	hanoi(n - 1, via, to, from, top);
}

int main(void)
{
	int n = 6;

	printf("fib %d, ack %d, gcd %ld\n", fib(15), ack(2, 5), gcd(1071l << 30, 462l << 30));
	printf("even %d %d\n", even(20), even(33));
	hanoi(n, 'a', 'b', 'c', &n);
	printf("%d moves\n", moves);
	return fib(11);
}
