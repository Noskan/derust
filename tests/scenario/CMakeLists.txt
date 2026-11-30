# Harness de cenários do TMSrv (docs/TESTES.md, T1 e T2). A biblioteca tmsrv_scenario é o harness
# (Scenario.h); o scenario_tests junta o executor e os cenários. O tmsrv_core é uma biblioteca
# OBJECT: quem liga o harness liga o tmsrv_core também (os objetos dele não passam adiante).
add_library(tmsrv_scenario OBJECT
  Scenario.h
  Harness.cpp
)
target_include_directories(tmsrv_scenario PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(tmsrv_scenario PUBLIC tmsrv_core)
target_compile_features(tmsrv_scenario PUBLIC cxx_std_17)

add_executable(scenario_tests
  Runner.cpp
  sc_combat.cpp
  sc_items.cpp
  sc_account.cpp
  sc_world.cpp
  sc_trade.cpp
  sc_social.cpp
  sc_combine.cpp
  sc_systems.cpp
  sc_rejects.cpp
  sw_shops.cpp
  sw_quests.cpp
  sw_monsters.cpp
  sw_levels.cpp
  sw_skills.cpp
  sw_items.cpp
  sw_combine.cpp
  sw_map.cpp
)
target_link_libraries(scenario_tests PRIVATE tmsrv_scenario tmsrv_core)
# O Mixlist.bin da camada do cliente (tests/CMakeLists.txt), que a árvore do servidor não leva: a
# varredura de composição.
target_compile_definitions(scenario_tests PRIVATE DERUST_CLIENT_MIXLIST="${DERUST_CLIENT_MIXLIST}")
add_dependencies(scenario_tests game_tree client_mixlist)

add_test(NAME scenario_tests COMMAND scenario_tests "${DERUST_GAME_TREE}")
