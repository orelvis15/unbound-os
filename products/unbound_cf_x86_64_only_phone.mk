# Cuttlefish x86_64 (§3: canal de pruebas repetibles de sistema y OTA).
$(call inherit-product, device/google/cuttlefish/vsoc_x86_64_only/phone/aosp_cf.mk)
$(call inherit-product, vendor/unbound/products/unbound_common.mk)

PRODUCT_NAME := unbound_cf_x86_64_only_phone
PRODUCT_DEVICE := vsoc_x86_64_only
PRODUCT_BRAND := Unbound
PRODUCT_MANUFACTURER := Unbound
PRODUCT_MODEL := Unbound OS Cuttlefish x86_64
