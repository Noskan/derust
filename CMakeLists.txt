cmake_minimum_required(VERSION 3.24)

project(derust LANGUAGES CXX)

# Cliente oficial WebGPU/WASM (Emscripten) e alvo nativo Linux WebGPU/NULL para dev, testes e
# smoke headless; os servidores de produção (DBSrv, TMSrv, w2db, w2gm, ws-bridge) e a suíte de
# testes do servidor (loadbot, tmfuzz, tmscenario) vivem em Rust em services/.
option(DERUST_BUILD_CLIENT "Build TMProject client target" ON)
option(DERUST_BUILD_TESTS "Build client characterization tests and LoginClient (CTest)" OFF)

set_property(GLOBAL PROPERTY USE_FOLDERS ON)

# Cabeçalhos comuns de protocolo (shared/protocol), usados pelo cliente e como referência pelos serviços Rust.
add_subdirectory(shared)

if(DERUST_BUILD_CLIENT)
  add_subdirectory(client)
endif()

if(DERUST_BUILD_TESTS AND DERUST_BUILD_CLIENT AND NOT EMSCRIPTEN)
  enable_testing()
  add_subdirectory(tests)
endif()
