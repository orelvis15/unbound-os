# Imagen del Android Emulator para x86_64.
$(call inherit-product, device/generic/goldfish/64bitonly/product/sdk_phone64_x86_64.mk)
$(call inherit-product, vendor/unbound/products/unbound_common.mk)

PRODUCT_NAME := unbound_sdk_phone64_x86_64
PRODUCT_DEVICE := emu64x
PRODUCT_BRAND := Unbound
PRODUCT_MANUFACTURER := Unbound
PRODUCT_MODEL := Unbound OS Emulator x86_64
