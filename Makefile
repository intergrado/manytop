PREFIX ?= $(HOME)/.local
BINDIR ?= $(PREFIX)/bin
DOCDIR ?= $(PREFIX)/share/doc/rackfinch
LICENSEDIR ?= $(PREFIX)/share/licenses/rackfinch
export SOURCE_DATE_EPOCH ?= $(shell git log -1 --format=%ct 2>/dev/null || echo 1)

.PHONY: all toolchain clean test test-ssh test-portable benchmark proof notices package release test-packages install

all:
	@tools/build

toolchain:
	@tools/fetch-rattle
	@tools/fetch-musl

proof:
	@tools/prove-rates

clean:
	rm -rf build rackfinch

test: all
	bash tests/host_stats.sh
	bash tests/process_stats.sh
	sh tests/probe.sh
	sh tests/processes.sh
	python3 -B -m unittest discover -s tests -p 'test_*.py' -v

test-ssh: all
	tests/ssh-loopback.sh
	tests/ssh-loopback.sh python3 -B tests/ssh-stream.py

test-portable: all
	python3 -B tests/portable.py

benchmark: all
	tests/ssh-loopback.sh python3 -B tests/benchmark-ssh.py

notices:
	@tools/notices

package: all notices
	@tools/package

release: package
	@tools/release

test-packages: release
	@tests/packages.sh dist "$$(./rackfinch --version | cut -d' ' -f2)"

install: all notices
	@tools/install-files "$(DESTDIR)$(BINDIR)" "$(DESTDIR)$(DOCDIR)" "$(DESTDIR)$(LICENSEDIR)"
