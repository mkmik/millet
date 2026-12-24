// tb_top +pty: the simulated board's serial port as a pseudo-terminal. The
// host tool (mdb) opens the path pty_open prints, as it would the real port.
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <termios.h>
#include <unistd.h>

static int m = -1;

extern "C" int pty_open() {
    m = posix_openpt(O_RDWR | O_NOCTTY);
    if (m < 0 || grantpt(m) || unlockpt(m)) return -1;
    // Hold the other end open, raw, so the port stays up between host runs.
    int s = open(ptsname(m), O_RDWR | O_NOCTTY);
    struct termios t;
    if (s < 0 || tcgetattr(s, &t)) return -1;
    cfmakeraw(&t);
    tcsetattr(s, TCSANOW, &t);
    fcntl(m, F_SETFL, O_NONBLOCK);
    printf("tb_top: the board's serial port is %s\n", ptsname(m));
    fflush(stdout);
    return 0;
}

// The next byte from the host, or -1 if none has come.
extern "C" int pty_getc() {
    unsigned char c;
    return read(m, &c, 1) == 1 ? c : -1;
}

extern "C" void pty_putc(int c) {
    unsigned char b = c;
    if (write(m, &b, 1) != 1) perror("tb_top: pty");
}
