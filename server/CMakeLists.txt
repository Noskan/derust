cmake_minimum_required(VERSION 3.24)

# Bibliotecas C++ legadas (w2pp_common, tmsrv_core) mantidas temporariamente no Linux apenas para
# os harnesses de teste (tests/scenario, tests/fuzz). Os binários de produção
# (DBSrv, TMSrv) e os bots de carga (loadbot) vivem em Rust em services/.
if(NOT CMAKE_SYSTEM_NAME STREQUAL "Linux")
  message(FATAL_ERROR "As bibliotecas legadas de server/ compilam só no Linux (DERUST_BUILD_SERVER=OFF nos outros sistemas).")
endif()

add_subdirectory(common)
add_subdirectory(tmsrv)
