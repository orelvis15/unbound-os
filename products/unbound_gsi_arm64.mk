# Unbound OS como imagen genérica de sistema (GSI) arm64: nivel 2 de
# docs/DISPOSITIVOS.md. Para teléfonos con Project Treble, vendor de
# Android 12 o posterior (PRODUCT_EXTRA_VNDK_VERSIONS 31–34 de gsi_release.mk)
# y cargador de arranque desbloqueable. Sigue a aosp_arm64.mk, salvo que la
# imagen de sistema la define Make (no aosp_system_image de Soong) para que
# entren los paquetes de vendor/unbound.

$(call inherit-product, $(SRC_TARGET_DIR)/product/core_64_bit.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/generic_system.mk)
PRODUCT_ENFORCE_ARTIFACT_PATH_REQUIREMENTS := relaxed
$(call inherit-product, $(SRC_TARGET_DIR)/product/handheld_system_ext.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/telephony_system_ext.mk)
$(call inherit-product-if-exists, packages/modules/Virtualization/apex/product_packages.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/aosp_product.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/board/generic_arm64/device.mk)

AB_OTA_UPDATER := true
AB_OTA_PARTITIONS ?= system
MODULE_BUILD_FROM_SOURCE ?= true
$(call inherit-product, $(SRC_TARGET_DIR)/product/gsi_release.mk)

$(call inherit-product, vendor/unbound/products/unbound_common.mk)

PRODUCT_NAME := unbound_gsi_arm64
PRODUCT_DEVICE := generic_arm64
PRODUCT_BRAND := Unbound
PRODUCT_MANUFACTURER := Unbound
PRODUCT_MODEL := Unbound OS (GSI arm64)
PRODUCT_NO_BIONIC_PAGE_SIZE_MACRO := true
PRODUCT_ENABLE_UFFD_GC := true
