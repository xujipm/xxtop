%global debug_package %{nil}
%global _binary_payload w6.xzdio
Name: xxtop-release
Version: 1
Release: 2
Summary: Signed repository configuration for xxtop
URL: https://github.com/xujipm/xxtop
License: MIT
BuildArch: noarch
Source0: xxtop.repo
Source1: key.asc
Source2: LICENSE

%description
Enables the xxtop yum/dnf repository for Linux x86_64 and aarch64.
Contains the repository definition, public signing key and project license.

%install
install -Dm644 %{SOURCE0} %{buildroot}/etc/yum.repos.d/xxtop.repo
install -Dm644 %{SOURCE1} %{buildroot}/etc/pki/rpm-gpg/RPM-GPG-KEY-xxtop

install -Dm644 %{SOURCE2} %{buildroot}/usr/share/licenses/xxtop-release/LICENSE

%files
%license /usr/share/licenses/xxtop-release/LICENSE
%config(noreplace) /etc/yum.repos.d/xxtop.repo
%config(noreplace) /etc/pki/rpm-gpg/RPM-GPG-KEY-xxtop
