PREFIX ?= $(HOME)/.local
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
DOCDIR ?= $(DATADIR)/doc/manytop
LICENSEDIR ?= $(DATADIR)/licenses/manytop
NATIVE_DIR ?= build/native
export SOURCE_DATE_EPOCH ?= $(shell git log -1 --format=%ct 2>/dev/null || echo 1)

.PHONY: all toolchain clean test test-ssh test-portable test-native benchmark proof proof-inventory notices package release release-all test-packages install

all:
	@tools/build

toolchain:
	@tools/fetch-rattle
	@tools/fetch-musl

proof:
	@tools/prove

proof-inventory:
	@python3 -B tools/proofs.py

clean:
	rm -rf build manytop

test: all
	bash tests/host_stats.sh
	bash tests/runtime.sh
	bash tests/mac_bindings.sh
	bash tests/win_api.sh
	bash tests/process_stats.sh
	sh tests/probe.sh
	sh tests/processes.sh
	python3 -B -m unittest discover -s tests -p 'test_*.py' -v

test-ssh: all
	tests/ssh-loopback.sh
	tests/ssh-loopback.sh python3 -B tests/ssh-stream.py

test-portable: all
	python3 -B tests/portable.py

test-native:
	cargo test --locked
	cargo build --locked --release
	python3 -B tests/native.py target/release/manytop

benchmark: all
	tests/ssh-loopback.sh python3 -B tests/benchmark-ssh.py

notices:
	@tools/notices

package: all notices
	@tools/package

release: package
	@tools/release

release-all: release
	@tools/release-all "$(NATIVE_DIR)"

test-packages: release
	@tests/packages.sh dist "$$(./manytop --version | cut -d' ' -f2)"

install: all notices
	@tools/install-files "$(DESTDIR)$(BINDIR)" "$(DESTDIR)$(DOCDIR)" "$(DESTDIR)$(LICENSEDIR)" "$(DESTDIR)$(DATADIR)"
