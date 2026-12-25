#pragma once
/* What the machine does for a program. `__sysN(...)` compiles to `sys N`. */
void __sys0(long status);                       /* the end */
long __sys1(long fd, const void *buf, long len); /* write */
long __sys2(long fd, void *buf, long len);       /* read */
long __sys3(void);                               /* a byte, or -1 */
void __sys4(long byte);                          /* print a byte */
