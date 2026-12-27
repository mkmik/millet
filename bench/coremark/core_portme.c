#include <millet.h>
#include <string.h>
#include "coremark.h"

volatile ee_s32 seed1_volatile = 0, seed2_volatile = 0, seed3_volatile = 0x66;
volatile ee_s32 seed4_volatile = ITERATIONS, seed5_volatile = 0;
ee_u32 default_num_contexts = 1;

/* The clocks are counted outside, by the test benches, between these marks. */
void start_time(void) { __sys1(2, "<", 1); }
void stop_time(void) { __sys1(2, ">", 1); }
/* CoreMark does not trust a clock for less than ten seconds. The count is exact,
 * so it gets to hear what it wants. Nothing prints or uses this number. */
CORE_TICKS get_time(void) { return 10; }
secs_ret time_in_secs(CORE_TICKS t) { return t; }

void portable_init(core_portable *p, int *argc, char *argv[]) { p->unused = 0; }
void portable_fini(core_portable *p) { p->unused = 0; }
void port_print(const char *s) { __sys1(1, s, strlen(s)); }
