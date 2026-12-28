# The executable includes a joined runtime image. Keep RPM's post-processing
# and debug tooling from rewriting it or adding build ID links.
%global __spec_install_post %{nil}
%global debug_package %{nil}
%global _enable_debug_packages 0
%global _build_id_links none

Name: rackfinch
Version: %{rackfinch_version}
Release: 1
Summary: Terminal monitor for local and remote machines
License: MIT
URL: https://github.com/intergrado/rackfinch
ExclusiveArch: x86_64 aarch64 i686 armv7hl
Recommends: openssh-clients

%description
Watch CPU and memory use on Linux, macOS and Windows hosts in one terminal.
Rackfinch samples local machines directly and connects to remote machines
with SSH.

%install
mkdir -p "%{buildroot}"
cp -a -- "$RACKFINCH_PAYLOAD/." "%{buildroot}/"

%files
%defattr(-,root,root,-)
%{_bindir}/rackfinch
%doc %{_docdir}/rackfinch
%license %{_licensedir}/rackfinch
