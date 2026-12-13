# GSI arm64 para teléfonos de 2–3 GB con vendor de Android 12 o posterior.
$(call inherit-product, vendor/unbound/products/unbound_gsi_arm64.mk)
$(call inherit-product, vendor/unbound/products/unbound_lowram.mk)

PRODUCT_NAME := unbound_gsi_arm64_lite
PRODUCT_MODEL := Unbound OS (GSI arm64 lite)
