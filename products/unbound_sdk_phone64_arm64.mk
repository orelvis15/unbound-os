# Imagen del Android Emulator para ARM64 (Mac Apple Silicon). Se compila en
# Linux x86_64 y se instala como system image del SDK (docs/COMPILACION.md).
$(call inherit-product, device/generic/goldfish/64bitonly/product/sdk_phone64_arm64.mk)
$(call inherit-product, vendor/unbound/products/unbound_common.mk)

PRODUCT_NAME := unbound_sdk_phone64_arm64
PRODUCT_DEVICE := emu64a
PRODUCT_BRAND := Unbound
PRODUCT_MANUFACTURER := Unbound
PRODUCT_MODEL := Unbound OS Emulator arm64
