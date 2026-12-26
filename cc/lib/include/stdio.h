#pragma once
#include <stdarg.h>
#include <stddef.h>
#define EOF (-1)
int getchar(void);
int putchar(int);
int puts(const char *);
int printf(const char *restrict, ...);
int sprintf(char *restrict, const char *restrict, ...);
int snprintf(char *restrict, size_t, const char *restrict, ...);
int vprintf(const char *restrict, va_list);
int vsnprintf(char *restrict, size_t, const char *restrict, va_list);
