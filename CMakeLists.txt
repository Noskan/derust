cmake_minimum_required(VERSION 3.24)

project(derust LANGUAGES CXX)

# O cliente (DirectX 9) só existe no Windows; os servidores de produção (DBSrv, TMSrv, w2db, w2gm)
# e toda a suíte de testes do servidor (loadbot, tmfuzz, tmscenario) vivem em Rust em services/.
if(WIN32)
  set(_derust_client_default ON)
else()
  set(_derust_client_default OFF)
endif()
option(DERUST_BUILD_CLIENT "Build TMProject client target" ${_derust_client_default})
option(W2PP_BUILD_CLIENT_PATCH "Build legacy ClientPatch_v7662 DLL" OFF)
option(DERUST_BUILD_TESTS "Build client unit tests (CTest)" ON)

if(MSVC AND NOT CMAKE_SIZEOF_VOID_P EQUAL 4)
  message(WARNING "derust targets Win32 (x86) for W2PP and TMProject DirectX 9 libs; current pointer size is ${CMAKE_SIZEOF_VOID_P} bytes.")
endif()

set_property(GLOBAL PROPERTY USE_FOLDERS ON)

# Cabeçalhos comuns de protocolo (shared/protocol), usados pelo cliente e como referência pelos serviços Rust.
add_subdirectory(shared)

if(DERUST_BUILD_CLIENT)
  add_subdirectory(client)
endif()

# DLL do cliente (patch do v7662): não depende dos servidores.
if(W2PP_BUILD_CLIENT_PATCH)
  add_subdirectory(client/patch)
endif()

if(DERUST_BUILD_TESTS AND DERUST_BUILD_CLIENT)
  enable_testing()
  add_subdirectory(tests)
endif()
