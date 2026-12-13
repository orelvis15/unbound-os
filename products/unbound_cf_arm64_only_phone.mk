# Cuttlefish ARM64 (hosts ARM64 con KVM).
$(call inherit-product, device/google/cuttlefish/vsoc_arm64_only/phone/aosp_cf.mk)
$(call inherit-product, vendor/unbound/products/unbound_common.mk)

PRODUCT_NAME := unbound_cf_arm64_only_phone
PRODUCT_DEVICE := vsoc_arm64_only
PRODUCT_BRAND := Unbound
PRODUCT_MANUFACTURER := Unbound
PRODUCT_MODEL := Unbound OS Cuttlefish arm64
