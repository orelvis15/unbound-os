# Configuración común de Unbound OS para todos los productos.
#
# Las aplicaciones se compilan con Gradle (apps/) y el motor de red con Cargo
# (net/), y entran en la imagen como prebuilts firmados con la clave de
# plataforma (prebuilt/Android.bp, generado por scripts/build-apks.sh). Si las
# APK aún no existen, el producto compila sin ellas y avisa.

UNBOUND_VERSION := 0.2.0
UNBOUND_DIR := vendor/unbound

# ---------------------------------------------------------------- identidad
PRODUCT_SYSTEM_EXT_PROPERTIES += \
    ro.unbound.version=$(UNBOUND_VERSION) \
    ro.unbound.build.channel=lab

# VPN del producto impuesta con bloqueo desde el primer arranque (NET-01).
# La aplica el parche patches/frameworks/base/0001-*.patch en Vpn.java.
PRODUCT_SYSTEM_EXT_PROPERTIES += \
    ro.unbound.vpn.default_package=com.neomambi.unbound.tunnel

# ------------------------------------------------------------- aplicaciones
ifneq ($(wildcard $(UNBOUND_DIR)/prebuilt/apk/UnboundTunnel.apk),)
PRODUCT_PACKAGES += \
    UnboundTunnel \
    UnboundSettings \
    privapp-permissions-unbound.xml \
    sysconfig-unbound.xml
ifneq ($(wildcard $(UNBOUND_DIR)/prebuilt/apk/UnboundMesh.apk),)
PRODUCT_PACKAGES += UnboundMesh
endif
# La sonda solo existe en builds de laboratorio (§13, §14).
PRODUCT_PACKAGES_DEBUG += UnboundProbe
else
$(warning Unbound: faltan las APK en $(UNBOUND_DIR)/prebuilt/apk; ejecutar scripts/build-apks.sh)
endif

# ------------------------------------------------------------- endurecimiento
# Tethering deshabilitado en el perfil protegido hasta auditarlo (§2).
PRODUCT_PACKAGES += UnboundTetheringOverlay

# Builds de distribución (§7): generar siempre variante user, que ya trae
# SELinux enforcing y ADB desactivado. Las claves de prueba se sustituyen al
# firmar con scripts/sign-release.sh (pendiente, ver docs/ESTADO.md).

# Dominios SELinux propios para las aplicaciones de Unbound (§4). Desactivado
# por defecto hasta validarlo en Cuttlefish: sin él, las apps corren como
# platform_app con la política estándar.
UNBOUND_SEPOLICY_CUSTOM_DOMAINS ?= false
ifeq ($(UNBOUND_SEPOLICY_CUSTOM_DOMAINS),true)
PRODUCT_PRIVATE_SEPOLICY_DIRS += $(UNBOUND_DIR)/products/sepolicy/private
endif
