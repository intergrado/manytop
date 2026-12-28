PREFIX ?= $(HOME)/.local
BINDIR ?= $(PREFIX)/bin
DOCDIR ?= $(PREFIX)/share/doc/tiletop

.PHONY: all toolchain clean test test-ssh proof notices package install

all:
	@tools/build

toolchain:
	@tools/fetch-rattle

proof:
	@tools/prove-rates

clean:
	rm -rf build tiletop

test: all
	sh tests/probe.sh
	sh tests/processes.sh
	python3 tests/test_tiletop.py

test-ssh: all
	tests/ssh-loopback.sh
	tests/ssh-loopback.sh python3 tests/ssh-stream.py

notices:
	@tools/notices

package: all notices
	@tools/package

install: all notices
	install -Dm755 tiletop "$(DESTDIR)$(BINDIR)/tiletop"
	install -Dm644 build/THIRD-PARTY-NOTICES.txt "$(DESTDIR)$(DOCDIR)/THIRD-PARTY-NOTICES.txt"
	install -Dm644 README.md "$(DESTDIR)$(DOCDIR)/README.md"
	install -Dm644 docs/preview.png "$(DESTDIR)$(DOCDIR)/docs/preview.png"
	install -Dm644 docs/details.png "$(DESTDIR)$(DOCDIR)/docs/details.png"
