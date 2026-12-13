cmake_minimum_required(VERSION 3.24)

# Os dados reais do jogo (data/, conferidos pelo data/MANIFEST) passam pelos mesmos geradores do
# deploy, e os testes de caracterização rodam na saída deles. Refeitos quando data/ ou um gerador
# mudam.
if(DERUST_BUILD_CLIENT)
  find_package(Python3 REQUIRED COMPONENTS Interpreter)
  set(_gen_deps
    ${CMAKE_SOURCE_DIR}/data/MANIFEST
    ${CMAKE_SOURCE_DIR}/tools/global_server_data.py
    ${CMAKE_SOURCE_DIR}/tools/global_client_data.py
    ${CMAKE_SOURCE_DIR}/tools/w2_bin_csv.py
    ${CMAKE_SOURCE_DIR}/tools/linux_deploy.py
    ${CMAKE_SOURCE_DIR}/tools/data_lint.py
    ${CMAKE_SOURCE_DIR}/tools/data_lint_known.txt
    ${CMAKE_SOURCE_DIR}/shared/protocol/Language.h
    ${CMAKE_SOURCE_DIR}/shared/protocol/ItemEffect.h
  )
  # A árvore do servidor (tools/global_server_data.py build): tabelas, BaseMob e npc.
  set(DERUST_GAME_TREE "${CMAKE_BINARY_DIR}/game-tree")
  add_custom_command(
    OUTPUT "${DERUST_GAME_TREE}.stamp"
    COMMAND ${CMAKE_COMMAND} -E rm -rf "${DERUST_GAME_TREE}"
    COMMAND ${CMAKE_COMMAND} -E env PYTHONUTF8=1 $<TARGET_FILE:Python3::Interpreter> tools/global_server_data.py build data/w2pp data/global "${DERUST_GAME_TREE}"
      --ip 127.0.0.1 --no-binaries --user derust
    COMMAND ${CMAKE_COMMAND} -E touch "${DERUST_GAME_TREE}.stamp"
    DEPENDS ${_gen_deps}
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Montando a árvore do servidor de data/ (tools/global_server_data.py build)"
    VERBATIM
  )
  add_custom_target(game_tree ALL DEPENDS "${DERUST_GAME_TREE}.stamp")

  # O Mixlist.bin do painel de composição como a camada do cliente o grava (tools/global_client_data.py
  # mixlist): a varredura de composição confere essas receitas contra o servidor.
  set(DERUST_CLIENT_MIXLIST "${CMAKE_BINARY_DIR}/client-mixlist/Mixlist.bin")
  add_custom_command(
    OUTPUT "${DERUST_CLIENT_MIXLIST}"
    COMMAND ${CMAKE_COMMAND} -E env PYTHONUTF8=1 $<TARGET_FILE:Python3::Interpreter> tools/global_client_data.py mixlist data/global/Mixlist.bin "${DERUST_CLIENT_MIXLIST}"
    DEPENDS ${_gen_deps} ${CMAKE_SOURCE_DIR}/data/global/Mixlist.bin
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Gravando o Mixlist.bin da camada do cliente (tools/global_client_data.py mixlist)"
    VERBATIM
  )
  add_custom_target(client_mixlist ALL DEPENDS "${DERUST_CLIENT_MIXLIST}")

  # A camada do cliente (tools/global_client_data.py build): o ItemList.bin no layout do 7662, o
  # SkillData.bin e o AttributeMap.dat com a soma, como no pacote dos jogadores.
  set(DERUST_CLIENT_LAYER "${CMAKE_BINARY_DIR}/client-layer")
  add_custom_command(
    OUTPUT "${DERUST_CLIENT_LAYER}.stamp"
    COMMAND ${CMAKE_COMMAND} -E rm -rf "${DERUST_CLIENT_LAYER}"
    COMMAND ${CMAKE_COMMAND} -E env PYTHONUTF8=1 $<TARGET_FILE:Python3::Interpreter> tools/global_client_data.py build data/global "${DERUST_CLIENT_LAYER}"
      --status-url http://127.0.0.1/serv00.htm --ip 127.0.0.1
    COMMAND ${CMAKE_COMMAND} -E touch "${DERUST_CLIENT_LAYER}.stamp"
    DEPENDS ${_gen_deps}
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Montando a camada do cliente de data/global (tools/global_client_data.py build)"
    VERBATIM
  )
  add_custom_target(client_layer ALL DEPENDS "${DERUST_CLIENT_LAYER}.stamp")

  set(_tm_src "${CMAKE_SOURCE_DIR}/client/src")
  set(_tm_compat_inc "${_tm_src}/platform/compat_inc")
  set(_tm_test_compile_opts
    -fno-strict-aliasing
    -Wno-unknown-pragmas
    -Wno-format-security
    -Wno-switch
    -Wno-unused-value
    -Wno-deprecated-declarations
    $<$<CXX_COMPILER_ID:Clang>:-Wno-writable-strings -Wno-invalid-source-encoding -Wno-c++11-narrowing>
    $<$<CXX_COMPILER_ID:GNU>:-Wno-write-strings -Wno-narrowing>
  )

  # Testes de caracterização das funções BASE_* do cliente (TMProject), nativo no Linux.
  add_executable(tmproject_characterization_tests
    tmproject_characterization_tests.cpp
    linux_test_stubs.cpp
    ${_tm_src}/platform/vfs.cpp
    ${_tm_src}/common/Basedef.cpp
    ${_tm_src}/common/BaseItem.cpp
    ${_tm_src}/common/BaseCombat.cpp
    ${_tm_src}/common/BaseWorld.cpp
    ${_tm_src}/core/TMGlobal.cpp
    ${_tm_src}/core/TMLog.cpp
  )
  target_include_directories(tmproject_characterization_tests BEFORE PRIVATE ${_tm_compat_inc})
  target_include_directories(tmproject_characterization_tests PRIVATE ${_tm_src})
  target_compile_features(tmproject_characterization_tests PRIVATE cxx_std_17)
  target_compile_options(tmproject_characterization_tests PRIVATE ${_tm_test_compile_opts})
  target_link_libraries(tmproject_characterization_tests PRIVATE w2_shared tmclient_ffi pthread dl m)
  add_dependencies(tmproject_characterization_tests client_layer game_tree)
  add_test(NAME tmproject_characterization_tests COMMAND tmproject_characterization_tests
    "${DERUST_CLIENT_LAYER}" "${CMAKE_SOURCE_DIR}/data/global" "${DERUST_GAME_TREE}")

  # Cliente de teste do login e do jogo (tools/login_client), nativo no Linux (sem Wine/MinGW).
  # Não é um teste do CTest: precisa do DBSrv e do TMSrv no ar, e quem o roda é
  # tools/server_boot_smoke.py.
  add_executable(LoginClient
    ${CMAKE_SOURCE_DIR}/tools/login_client/LoginClient.cpp
    linux_test_stubs.cpp
    ${_tm_src}/platform/vfs.cpp
    ${_tm_src}/platform/net_transport.cpp
    ${_tm_src}/net/CPSock.cpp
    ${_tm_src}/common/Basedef.cpp
    ${_tm_src}/common/BaseItem.cpp
    ${_tm_src}/common/BaseCombat.cpp
    ${_tm_src}/common/BaseWorld.cpp
    ${_tm_src}/core/TMGlobal.cpp
    ${_tm_src}/core/TMLog.cpp
  )
  target_include_directories(LoginClient BEFORE PRIVATE ${_tm_compat_inc})
  target_include_directories(LoginClient PRIVATE ${_tm_src})
  target_compile_features(LoginClient PRIVATE cxx_std_17)
  target_compile_options(LoginClient PRIVATE ${_tm_test_compile_opts})
  target_link_libraries(LoginClient PRIVATE w2_shared tmclient_ffi pthread dl m)
endif()
