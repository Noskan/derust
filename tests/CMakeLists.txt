cmake_minimum_required(VERSION 3.24)

# Os dados reais do jogo (data/, conferidos pelo data/MANIFEST) passam pelos mesmos geradores do
# deploy, e os testes de caracterização rodam na saída deles. Refeitos quando data/ ou um gerador
# mudam.
# Os geradores rodam com PYTHONUTF8=1: no Windows o console é cp1252 e eles imprimem em UTF-8.
if(DERUST_BUILD_SERVER OR DERUST_BUILD_CLIENT)
  find_package(Python3 REQUIRED COMPONENTS Interpreter)
  set(_gen_deps
    ${CMAKE_SOURCE_DIR}/data/MANIFEST
    ${CMAKE_SOURCE_DIR}/tools/global_server_data.py
    ${CMAKE_SOURCE_DIR}/tools/global_client_data.py
    ${CMAKE_SOURCE_DIR}/tools/w2_bin_csv.py
    ${CMAKE_SOURCE_DIR}/tools/linux_deploy.py
    ${CMAKE_SOURCE_DIR}/tools/data_lint.py
    ${CMAKE_SOURCE_DIR}/tools/data_lint_known.txt
    ${CMAKE_SOURCE_DIR}/server/tmsrv/core/Language.h
    ${CMAKE_SOURCE_DIR}/server/common/ItemEffect.h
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
endif()

# Testes das regras do servidor (w2pp_common).
if(DERUST_BUILD_SERVER)
  add_executable(w2pp_common_tests
    w2pp_common_tests.cpp
  )

  target_link_libraries(w2pp_common_tests PRIVATE w2pp_common)

  add_test(NAME w2pp_common_tests COMMAND w2pp_common_tests)

  # Testes de caracterização das funções BASE_* nas tabelas e nos mobs reais (hashes em kExpected).
  add_executable(w2pp_characterization_tests
    w2pp_characterization_tests.cpp
  )

  target_link_libraries(w2pp_characterization_tests PRIVATE w2pp_common)
  add_dependencies(w2pp_characterization_tests game_tree)

  add_test(NAME w2pp_characterization_tests COMMAND w2pp_characterization_tests "${DERUST_GAME_TREE}")

  # Cenários do TMSrv inteiro no mundo real (tests/scenario).
  add_subdirectory(scenario)

  # Bots de carga da B4 (tests/loadbot; o runner é o tools/load_bots.py).
  add_subdirectory(loadbot)

  # Layout do arquivo de conta, referência do codec do w2db (services/w2db/src/legacy.rs).
  add_executable(account_layout_dump
    account_layout_dump.cpp
  )

  target_link_libraries(account_layout_dump PRIVATE w2pp_common)

  add_test(NAME account_layout COMMAND account_layout_dump ${CMAKE_SOURCE_DIR}/shared/protocol/account_layout.txt)

  # Conversão arquivo de conta <-> proto do DBSrv contra o codec do w2db (os .pb das contas de teste,
  # que o teste golden_protos do Rust gera).
  if(TARGET w2db_cpp)
    add_executable(w2db_convert_tests
      w2db_convert_tests.cpp
    )

    target_link_libraries(w2db_convert_tests PRIVATE w2db_cpp)

    add_test(NAME w2db_convert COMMAND w2db_convert_tests ${CMAKE_SOURCE_DIR}/services/w2db/tests/data/account/D
      ${CMAKE_SOURCE_DIR}/services/w2db/tests/data/golden)
  endif()
endif()

# Testes de caracterização das funções BASE_* do cliente (TMProject). Compila só o que esses
# fontes usam (client/src/common/Base*.cpp e as variáveis globais de TMGlobal/TMLog), sem o
# restante do cliente.
if(DERUST_BUILD_CLIENT)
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
  add_executable(tmproject_characterization_tests
    tmproject_characterization_tests.cpp
    ${_tm_src}/common/Basedef.cpp
    ${_tm_src}/common/BaseItem.cpp
    ${_tm_src}/common/BaseCombat.cpp
    ${_tm_src}/common/BaseWorld.cpp
    ${_tm_src}/core/TMGlobal.cpp
    ${_tm_src}/core/TMLog.cpp
  )
  # Mesmo DirectX SDK legado e mesmas definições do TMProject (client/CMakeLists.txt).
  set_target_properties(tmproject_characterization_tests PROPERTIES
    VS_USER_PROPS "${CMAKE_BINARY_DIR}/client/tm_directx.props"
  )
  target_include_directories(tmproject_characterization_tests PRIVATE ${_tm_src})
  target_compile_features(tmproject_characterization_tests PRIVATE cxx_std_17)
  target_compile_definitions(tmproject_characterization_tests PRIVATE
    WIN32 _WINDOWS _MBCS _CRT_SECURE_NO_WARNINGS _WINSOCK_DEPRECATED_NO_WARNINGS
  )
  target_compile_options(tmproject_characterization_tests PRIVATE
    $<$<CXX_COMPILER_ID:MSVC>:/W3 /permissive->
  )
  target_link_libraries(tmproject_characterization_tests PRIVATE w2_shared tm_directx wininet)
  add_dependencies(tmproject_characterization_tests client_layer game_tree)
  add_test(NAME tmproject_characterization_tests COMMAND tmproject_characterization_tests
    "${DERUST_CLIENT_LAYER}" "${CMAKE_SOURCE_DIR}/data/global" "${DERUST_GAME_TREE}")

  # Cliente de teste do login e do jogo (tools/login_client), com o CPSock e as estruturas do cliente. Não
  # é um teste do CTest: precisa do DBSrv e do TMSrv no ar, e quem o roda é
  # tools/server_boot_smoke.py.
  add_executable(LoginClient
    ${CMAKE_SOURCE_DIR}/tools/login_client/LoginClient.cpp
    ${_tm_src}/net/CPSock.cpp
    ${_tm_src}/common/Basedef.cpp
    ${_tm_src}/common/BaseItem.cpp
    ${_tm_src}/common/BaseCombat.cpp
    ${_tm_src}/common/BaseWorld.cpp
    ${_tm_src}/core/TMGlobal.cpp
    ${_tm_src}/core/TMLog.cpp
  )
  set_target_properties(LoginClient PROPERTIES
    VS_USER_PROPS "${CMAKE_BINARY_DIR}/client/tm_directx.props"
  )
  target_include_directories(LoginClient PRIVATE ${_tm_src})
  target_compile_features(LoginClient PRIVATE cxx_std_17)
  target_compile_definitions(LoginClient PRIVATE
    WIN32 _WINDOWS _MBCS _CRT_SECURE_NO_WARNINGS _WINSOCK_DEPRECATED_NO_WARNINGS
  )
  target_compile_options(LoginClient PRIVATE
    $<$<CXX_COMPILER_ID:MSVC>:/W3 /permissive->
  )
  target_link_libraries(LoginClient PRIVATE w2_shared tm_directx wininet ws2_32 iphlpapi winmm)
endif()
