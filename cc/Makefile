# Builds the C compiler for Millet:
#
#   make         qbe and cproc, in build/, and the Rust tools
#   make test    the programs in tests/ and bench/, on this computer and on Millet
#   make bench   how fast the programs in bench/ are (MSIM=: msim's options)
#
# qbe and cproc are not in this repository. The first `make` fetches them.

QBE_URL      = https://c9x.me/compile/release/qbe-1.3.tar.xz
QBE_SHA256   = d587905d620dc5e1d2bfa7c2cc642b9b837aa89a3188c6e37b53d756cf66e320
CPROC_GIT    = https://github.com/michaelforney/cproc
CPROC_COMMIT = d1c53ddf56571573a7025324c8dd5c6d547a4d1f

.PHONY: all test bench clean
all: build/qbe/qbe build/cproc/cproc-qbe
	cd .. && cargo build --release -p millet-asm -p millet-sim

test: all
	./run_tests.sh

# another memory: make bench MSIM="--cache 32k,4 --mem-latency 60"
MSIM = --cache 16k
bench: all
	@for f in bench/*.c; do \
	  echo "== $$f" && ./mcc -o build/bench.mimg $$f && \
	  ../target/release/msim $(MSIM) build/bench.mimg || exit 1; \
	done

clean:
	rm -rf build

build/qbe/.fetched: qbe/qbe.patch
	rm -rf build/qbe && mkdir -p build/qbe
	curl -fsSL -o build/qbe.tar.xz $(QBE_URL)
	echo "$(QBE_SHA256)  build/qbe.tar.xz" | shasum -a 256 -c -
	tar -xJf build/qbe.tar.xz -C build/qbe --strip-components 1
	patch -d build/qbe -p1 < qbe/qbe.patch
	touch $@

build/qbe/qbe: build/qbe/.fetched $(wildcard qbe/millet/*.[ch])
	mkdir -p build/qbe/millet && cp qbe/millet/*.[ch] build/qbe/millet
	$(MAKE) -C build/qbe qbe CFLAGS="-std=c99 -O2 -w"

build/cproc/cproc-qbe: cproc.patch
	rm -rf build/cproc && git init -q build/cproc
	git -C build/cproc fetch -q --depth 1 $(CPROC_GIT) $(CPROC_COMMIT)
	git -C build/cproc checkout -q FETCH_HEAD
	patch -d build/cproc -p1 < cproc.patch
	$(MAKE) -C build/cproc ./cproc-qbe CC=cc CFLAGS="-std=c11 -O2 -w"
