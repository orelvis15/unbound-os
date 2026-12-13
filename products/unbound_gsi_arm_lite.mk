# EXPERIMENTAL. GSI de 32 bits (armeabi-v7a) para teléfonos Android Go con
# vendor de 32 bits y Android 12 o posterior (muchos de 1–2 GB). Sigue a
# aosp_arm.mk. Google ya no publica GSI de 32 bits y AOSP apenas lo prueba:
# validar en Cuttlefish/hardware antes de ofrecerla.

PRODUCT_USE_DYNAMIC_PARTITIONS := true
$(call inherit-product, $(SRC_TARGET_DIR)/product/generic_system.mk)
PRODUCT_ENFORCE_ARTIFACT_PATH_REQUIREMENTS := relaxed
$(call inherit-product, $(SRC_TARGET_DIR)/product/handheld_system_ext.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/telephony_system_ext.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/product/aosp_product.mk)
$(call inherit-product-if-exists, build/make/target/product/ramdisk_stub.mk)
$(call inherit-product, $(SRC_TARGET_DIR)/board/generic_x86/device.mk)

MODULE_BUILD_FROM_SOURCE ?= true
$(call inherit-product, $(SRC_TARGET_DIR)/product/gsi_release.mk)

$(call inherit-product, vendor/unbound/products/unbound_common.mk)
$(call inherit-product, vendor/unbound/products/unbound_lowram.mk)

PRODUCT_NAME := unbound_gsi_arm_lite
PRODUCT_DEVICE := generic
PRODUCT_BRAND := Unbound
PRODUCT_MANUFACTURER := Unbound
PRODUCT_MODEL := Unbound OS (GSI arm lite)
PRODUCT_ENABLE_UFFD_GC := true
