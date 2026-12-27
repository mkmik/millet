# What a C program needs to run on the RISC-V side: the start, and the system
# calls of <millet.h>. Those write to the addresses that tb_rv.sv watches.
	.section .text.start, "ax"
	.globl	_start
_start:	la	sp, __stack
	la	t0, trap
	csrw	mtvec, t0
	call	main
	j	__sys0
	.balign	4
trap:	li	a0, 255			# say, an address that is not aligned
	.globl	__sys0
__sys0:	lui	t0, 0x10000
	sd	a0, 16(t0)
1:	j	1b
	.globl	__sys1
__sys1:	lui	t0, 0x10000		# fd 1 is at 0, fd 2 at 8
	slli	a0, a0, 3
	add	t0, t0, a0
	mv	a0, a2
	beqz	a2, 2f
1:	lbu	a3, 0(a1)
	addi	a1, a1, 1
	addi	a2, a2, -1
	sb	a3, -8(t0)
	bnez	a2, 1b
2:	ret
	.globl	__sys2			# there is no input
__sys2:	li	a0, 0
	ret
	.globl	__sys3
__sys3:	li	a0, -1
	ret
	.globl	__sys4
__sys4:	lui	t0, 0x10000
	sb	a0, 0(t0)
	ret
