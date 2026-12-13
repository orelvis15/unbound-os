# Productos de Unbound OS (§3, §12). Heredan los destinos virtuales de la rama
# de GrapheneOS fijada en default.xml y añaden la configuración común.
#
#   lunch unbound_cf_x86_64_only_phone-cur-userdebug   # Cuttlefish (Linux + KVM)
#   lunch unbound_sdk_phone64_arm64-cur-userdebug      # emulador en Mac Apple Silicon
#   lunch unbound_sdk_phone64_x86_64-cur-userdebug     # emulador en Linux/Windows x86_64

PRODUCT_MAKEFILES := \
    $(LOCAL_DIR)/unbound_cf_x86_64_only_phone.mk \
    $(LOCAL_DIR)/unbound_cf_arm64_only_phone.mk \
    $(LOCAL_DIR)/unbound_sdk_phone64_arm64.mk \
    $(LOCAL_DIR)/unbound_sdk_phone64_x86_64.mk \
    $(LOCAL_DIR)/unbound_gsi_arm64.mk \
    $(LOCAL_DIR)/unbound_gsi_arm64_lite.mk \
    $(LOCAL_DIR)/unbound_gsi_arm_lite.mk

COMMON_LUNCH_CHOICES := \
    unbound_cf_x86_64_only_phone-cur-userdebug \
    unbound_cf_arm64_only_phone-cur-userdebug \
    unbound_sdk_phone64_arm64-cur-userdebug \
    unbound_sdk_phone64_x86_64-cur-userdebug \
    unbound_gsi_arm64-cur-userdebug \
    unbound_gsi_arm64_lite-cur-userdebug \
    unbound_gsi_arm_lite-cur-userdebug
