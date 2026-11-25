include $(TOPDIR)/rules.mk

PKG_NAME:=rpichecksum
PKG_VERSION:=0.1.3
PKG_RELEASE:=1
PKG_LICENSE:=MIT
PKG_LICENSE_FILES:=LICENSE-MIT
PKG_MAINTAINER:=Artem R <topmarnet@gmail.com>
PKGARCH:=aarch64_cortex-a72
PKG_BUILD_DIR:=$(BUILD_DIR)/$(PKG_NAME)-$(PKG_VERSION)

RPICHECKSUM_BINARY?=
PKG_FILE_DEPENDS+=$(RPICHECKSUM_BINARY)
RPICHECKSUM_BINARY_SHA256:=$(if $(RPICHECKSUM_BINARY),\
  $(word 1,$(shell test -f "$(RPICHECKSUM_BINARY)" && sha256sum < "$(RPICHECKSUM_BINARY)")))
PKG_PREPARED_DEPENDS+=RPICHECKSUM_BINARY_SHA256

include $(INCLUDE_DIR)/package.mk

define Package/rpichecksum
  SECTION:=utils
  CATEGORY:=Utilities
  TITLE:=CRC32C integrity utility for AArch64 OpenWrt
  URL:=https://github.com/ryzhov-artem/rpichecksum
  DEPENDS:=@TARGET_bcm27xx_bcm2711
endef

define Package/rpichecksum/description
 A statically linked CRC32C command-line utility with runtime dispatch between
 portable scalar code and the AArch64 ACLE CRC instruction backend. It does
 not install services, startup hooks, scheduled tasks, or network settings.
endef

define Build/Prepare
	test -n "$(RPICHECKSUM_BINARY)" || \
		{ echo "RPICHECKSUM_BINARY must name the inspected static AArch64 musl artifact" >&2; exit 1; }
	test -f "$(RPICHECKSUM_BINARY)"
	test -x "$(RPICHECKSUM_BINARY)"
	rm -rf "$(PKG_BUILD_DIR)"
	mkdir -p "$(PKG_BUILD_DIR)"
	$(INSTALL_BIN) "$(RPICHECKSUM_BINARY)" "$(PKG_BUILD_DIR)/rpichecksum"
endef

define Build/Compile
	true
endef

define Package/rpichecksum/install
	$(INSTALL_DIR) $(1)/usr/bin
	$(INSTALL_BIN) $(PKG_BUILD_DIR)/rpichecksum $(1)/usr/bin/rpichecksum
endef

$(eval $(call BuildPackage,rpichecksum))
