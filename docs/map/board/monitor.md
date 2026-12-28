+++
title = "Monitor"
summary = "A Millet program on the board that loads and starts other programs"
aka = ["mon.mil", "GDB protocol", "boot"]
kind = "software"
intent = "induced"
research = "done"
status = "done"
refs = ["hw/mon.mil", "docs/src/inside/monitor.md"]
+++

180 bundles of Millet assembly. It speaks a subset of GDB's protocol over the
USB serial port, so one bitstream runs every program.
