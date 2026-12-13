# Ajustes de poca memoria para teléfonos de 2–3 GB (docs/DISPOSITIVOS.md).
#
# En una GSI no hay partición vendor: ro.config.low_ram lo decide el
# fabricante. Aquí solo se ajusta lo que vive en system: memoria de ART y del
# asignador, compilación de system_server y el perfil "lite" de Unbound, que
# el túnel usa para limitar la memoria de Tor (además de detectar ≤ 3 GB).

PRODUCT_SYSTEM_SERVER_COMPILER_FILTER := speed-profile
PRODUCT_ART_TARGET_INCLUDE_DEBUG_BUILD := false
PRODUCT_MINIMIZE_JAVA_DEBUG_INFO := true
ifeq (,$(filter eng, $(TARGET_BUILD_VARIANT)))
  MALLOC_LOW_MEMORY := true
endif

# lmkd y ART como en Android Go (build/make/target/board/go_defaults_common.prop).
TARGET_SYSTEM_PROP += build/make/target/board/go_defaults_common.prop

PRODUCT_SYSTEM_EXT_PROPERTIES += \
    ro.unbound.profile=lite
