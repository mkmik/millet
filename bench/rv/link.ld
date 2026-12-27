/* Everything is in the DRAM: code at 0, data, heap, and the stack from 2 MB down. */
ENTRY(_start)
SECTIONS {
	. = 0;
	.text : { *(.text.start) *(.text .text.*) }
	. = ALIGN(64);
	/* .bss too: the zeros have to be in the image, nothing else writes them */
	.data : {
		*(.rodata .rodata.* .srodata .srodata.*) *(.data .data.* .sdata .sdata.*)
		*(.bss .bss.* .sbss .sbss.* COMMON)
	}
	. = ALIGN(64);
	__heap = .;
	__stack = 0x200000;
	/DISCARD/ : { *(.note.*) *(.comment) *(.riscv.attributes) *(.eh_frame*) }
}
