#include "../all.h"

/* Millet has no registers, so qbe's register allocator does not run. The
 * passes here take over after qbe's optimizer:
 *
 *   abi.c   calls, arguments, stack frames
 *   isel.c  rewrites every instruction into ones Millet has
 *   emit.c  decides where values live across blocks, prints `.gm`
 *
 * The output is `.gm`, code without bundles or belt positions. `mspec` makes
 * the `.mil` for one member of the family out of it.
 */

enum {
	/* memory; see emitfin() */
	SPcell  = 0x1000,  /* holds the stack pointer */
	Argv    = 0x1008,  /* main's argv: an empty name and a null pointer */
	Data    = 0x1018,  /* where the program's data starts */
	Ram     = 0x8000,  /* the board's block RAM */
	Page    = 0x1000,
	/* Heap and stack of a program too big for that.
	 * ponytail: only msim has memory there. To run such a program on the
	 * board, put it all into the DRAM, at 0x10000000. */
	Arena   = 0x100000,

	Nbelt   = 3,  /* arguments a call passes on the belt */
};

/* All the files of a program go through qbe at once, so it is the linker,
 * too. The last file is the library: where it defines the same name as
 * another file, its definition gives way. */

#define Nofp "floating point is not supported on millet"

/* abi.c */
extern Ref millet_sp; /* bottom of the frame, R if there is none */
int millet_sys(Ref, Fn *); /* N if it is __sysN, or -1 */
void millet_abi(Fn *);

/* isel.c */
void millet_isel(Fn *);

/* emit.c */
void millet_emitfn(Fn *, FILE *);
void millet_emitdat(Dat *, FILE *);
void millet_emitfin(FILE *);
