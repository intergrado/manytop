# The executable includes a joined runtime image. Keep RPM's post-processing
# and debug tooling from rewriting it or adding build ID links.
%global __spec_install_post %{nil}
%global debug_package %{nil}
%global _enable_debug_packages 0
%global _build_id_links none

Name: manytop
Version: %{manytop_version}
Release: 1
Summary: Terminal monitor for local and remote machines
License: MIT
URL: https://github.com/intergrado/manytop
ExclusiveArch: x86_64 aarch64 i686 armv7hl
Provides: rackfinch = %{version}-%{release}
Obsoletes: rackfinch < %{version}-%{release}
Recommends: openssh-clients

%description
Watch CPU and memory use on Linux, macOS and Windows hosts in one terminal.
ManyTop samples local machines directly and connects to remote machines
with SSH.

%install
mkdir -p "%{buildroot}"
cp -a -- "$MANYTOP_PAYLOAD/." "%{buildroot}/"

%files
%defattr(-,root,root,-)
%{_bindir}/manytop
%{_datadir}/bash-completion/completions/manytop
%{_datadir}/zsh/site-functions/_manytop
%{_datadir}/fish/vendor_completions.d/manytop.fish
%doc %{_docdir}/manytop
%license %{_licensedir}/manytop
