/* CoreMark on Millet, and on the RISC-V core next to it. */
#pragma once
#include <stddef.h>
#include <stdint.h>

#define HAS_FLOAT 0
#define HAS_STDIO 0
#define HAS_PRINTF 0
#define COMPILER_VERSION "-"
#define COMPILER_FLAGS "-"
#define MEM_METHOD MEM_STATIC
#define MEM_LOCATION "DRAM"
#define STATIC_MEMBLK_ATTR _Alignas(8) /* there are pointers in it */
#define SEED_METHOD SEED_VOLATILE
#define MULTITHREAD 1
#define MAIN_HAS_NOARGC 1
#define MAIN_HAS_NORETURN 0

typedef int16_t ee_s16;
typedef uint16_t ee_u16;
typedef int32_t ee_s32;
typedef uint8_t ee_u8;
typedef uint32_t ee_u32;
typedef uintptr_t ee_ptr_int;
typedef size_t ee_size_t;
typedef ee_u32 CORE_TICKS;
#define align_mem(x) (void *)(((ee_ptr_int)(x) + 3) & ~(ee_ptr_int)3)

typedef struct { int unused; } core_portable;
void portable_init(core_portable *, int *, char *[]);
void portable_fini(core_portable *);
extern ee_u32 default_num_contexts;

/* Only the text, not the numbers: with all of printf it is too long for Millet.
 * run.py looks at what CoreMark says of its checksums. */
void port_print(const char *);
#define FIRST(x, ...) x
#define ee_printf(...) port_print(FIRST(__VA_ARGS__, 0))
