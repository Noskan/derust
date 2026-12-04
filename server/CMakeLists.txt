cmake_minimum_required(VERSION 3.24)

# Bibliotecas C++ legadas (w2pp_common, tmsrv_core) mantidas temporariamente no Linux apenas para
# os testes unitários e de caracterização legados (w2pp_*_tests, account_layout_dump). Os binários
# de produção (DBSrv, TMSrv), os bots de carga (loadbot), o fuzzing (tmfuzz) e os cenários/varreduras
# (tmscenario) vivem em Rust em services/.
if(NOT CMAKE_SYSTEM_NAME STREQUAL "Linux")
  message(FATAL_ERROR "As bibliotecas legadas de server/ compilam só no Linux (DERUST_BUILD_SERVER=OFF nos outros sistemas).")
endif()

add_subdirectory(common)
add_subdirectory(tmsrv)
