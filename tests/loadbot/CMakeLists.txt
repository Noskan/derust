# Bots de carga da B4 (docs/TESTES.md). O loadbot liga o tmsrv_core para ler o mundo com o código do
# TMSrv e usa o CPSock do servidor para a cifra; o tools/load_bots.py sobe a pilha e roda os bots.
add_executable(loadbot
  Main.cpp
  Bot.h
  Bot.cpp
  Plan.h
  Plan.cpp
  World.h
  World.cpp
)
target_link_libraries(loadbot PRIVATE tmsrv_core)
target_compile_features(loadbot PRIVATE cxx_std_17)
add_dependencies(loadbot game_tree)

# O mundo carrega, cada plano tem área de caça e caminho até ela, e as contas gravadas relêem.
add_test(NAME loadbot_selftest COMMAND loadbot selftest --tree "${DERUST_GAME_TREE}")
