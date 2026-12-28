PREFIX ?= $(HOME)/.local
BINDIR ?= $(PREFIX)/bin
DOCDIR ?= $(PREFIX)/share/doc/rackfinch

.PHONY: all toolchain clean test test-ssh benchmark proof notices package install

all:
	@tools/build

toolchain:
	@tools/fetch-rattle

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

benchmark: all
	tests/ssh-loopback.sh python3 -B tests/benchmark-ssh.py

notices:
	@tools/notices

package: all notices
	@tools/package

install: all notices
	install -Dm755 rackfinch "$(DESTDIR)$(BINDIR)/rackfinch"
	install -Dm644 build/THIRD-PARTY-NOTICES.txt "$(DESTDIR)$(DOCDIR)/THIRD-PARTY-NOTICES.txt"
	install -Dm644 README.md "$(DESTDIR)$(DOCDIR)/README.md"
	install -Dm644 docs/collector.md "$(DESTDIR)$(DOCDIR)/docs/collector.md"
	install -Dm644 docs/preview.png "$(DESTDIR)$(DOCDIR)/docs/preview.png"
	install -Dm644 docs/details.png "$(DESTDIR)$(DOCDIR)/docs/details.png"
