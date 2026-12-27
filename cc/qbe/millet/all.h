#include "../all.h"

/* Millet has no registers, so qbe's register allocator does not run. The
 * passes here take over after qbe's optimizer:
 *
 *   abi.c   calls, arguments, stack frames
 *   isel.c  rewrites every instruction into ones Millet has
 *   emit.c  prints `.gm`
 *
 * The output is `.gm`, code without bundles or belt positions. `mld` links it,
 * and `mspec` makes the `.mil` for one member of the family out of it.
 */

enum {
	Nbelt = 3, /* arguments a call passes on the belt */
};

#define Nofp "floating point is not supported on millet"

/* abi.c */
extern Ref millet_sp;  /* bottom of the frame */
extern Ref millet_old; /* where the caller's begins */
extern int64_t millet_frame; /* bytes, or -1 if it needs none of this */
int millet_sys(Ref, Fn *); /* N if it is __sysN, or -1 */
void millet_abi(Fn *);

/* isel.c */
void millet_isel(Fn *);

/* emit.c */
void millet_emitfn(Fn *, FILE *);
void millet_emitdat(Dat *, FILE *);
void millet_emitfin(FILE *);
