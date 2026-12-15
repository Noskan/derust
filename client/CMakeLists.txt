cmake_minimum_required(VERSION 3.24)

set(TM_BACKEND "WEBGPU" CACHE STRING "Client GPU backend: WEBGPU or NULL")
set(WGPU_NATIVE_DIR "$ENV{HOME}/.local/wgpu-native" CACHE PATH "Path to wgpu-native SDK (include/webgpu and lib/)")

add_library(tm_crypto INTERFACE)

target_include_directories(tm_crypto
  INTERFACE
    ${CMAKE_CURRENT_SOURCE_DIR}/src
)

# Biblioteca estática Safe Rust (services/tmclient-ffi -> 11 crates tmclient-*).
find_program(CARGO_EXECUTABLE cargo REQUIRED)
if(EMSCRIPTEN)
  set(_tmclient_rust_target "wasm32-unknown-emscripten")
else()
  set(_tmclient_rust_target "x86_64-unknown-linux-gnu")
endif()
set(_tmclient_ffi_archive "${CMAKE_SOURCE_DIR}/services/target/${_tmclient_rust_target}/release/libtmclient_ffi.a")

file(GLOB_RECURSE _tmclient_rust_sources CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/services/tmclient-net/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-net/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-common/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-common/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-gameplay/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-gameplay/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-world/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-world/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-inventory/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-inventory/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-combat/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-combat/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-scene/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-scene/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ui/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ui/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-assets/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-assets/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-entities/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-entities/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-vfx/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-vfx/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ffi/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ffi/Cargo.toml"
)

add_custom_command(
  OUTPUT "${_tmclient_ffi_archive}"
  COMMAND "${CARGO_EXECUTABLE}" build
    --manifest-path "${CMAKE_SOURCE_DIR}/services/Cargo.toml"
    --release
    --target "${_tmclient_rust_target}"
    -p tmclient-ffi
    --locked
  DEPENDS ${_tmclient_rust_sources} "${CMAKE_SOURCE_DIR}/services/Cargo.lock"
  WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/services"
  COMMENT "Building Safe Rust staticlib tmclient-ffi (${_tmclient_rust_target})"
  VERBATIM
)

add_custom_target(tmclient_ffi_build DEPENDS "${_tmclient_ffi_archive}")

add_library(tmclient_ffi INTERFACE)
add_dependencies(tmclient_ffi tmclient_ffi_build)
target_link_libraries(tmclient_ffi
  INTERFACE
    "${_tmclient_ffi_archive}"
)

set(TMPROJECT_SOURCES
  src/common/Basedef.cpp
  src/common/BaseCombat.cpp
  src/common/BaseItem.cpp
  src/common/BaseWorld.cpp
  src/common/ProtocolLayoutCheck.cpp
  src/core/EventTranslator.cpp
  src/core/NewApp.cpp
  src/core/TMGlobal.cpp
  src/core/TMLog.cpp
  src/core/TMProject.cpp
  src/core/TMUtil.cpp
  src/core/TimerManager.cpp
  src/effects/TMEffect.cpp
  src/effects/TMEffectBillBoard.cpp
  src/effects/TMEffectBillBoard2.cpp
  src/effects/TMEffectBillBoard3.cpp
  src/effects/TMEffectBillBoard4.cpp
  src/effects/TMEffectCharge.cpp
  src/effects/TMEffectDust.cpp
  src/effects/TMEffectFirework.cpp
  src/effects/TMEffectGold.cpp
  src/effects/TMEffectLevelUp.cpp
  src/effects/TMEffectMesh.cpp
  src/effects/TMEffectMeshRotate.cpp
  src/effects/TMEffectParticle.cpp
  src/effects/TMEffectSWSwing.cpp
  src/effects/TMEffectSkinMesh.cpp
  src/effects/TMEffectSpark.cpp
  src/effects/TMEffectSpark2.cpp
  src/effects/TMEffectStart.cpp
  src/effects/TMFireEffect.cpp
  src/entities/TMArrow.cpp
  src/entities/TMBike.cpp
  src/entities/TMButterFly.cpp
  src/entities/TMCannon.cpp
  src/entities/TMDrop.cpp
  src/entities/TMDust.cpp
  src/entities/TMFish.cpp
  src/entities/TMFlail.cpp
  src/entities/TMFloat.cpp
  src/entities/TMHuman.cpp
  src/entities/TMHuman_FrameMove.cpp
  src/entities/TMHuman_Render.cpp
  src/entities/TMHuman_Animation.cpp
  src/entities/TMHuman_Combat.cpp
  src/entities/TMHuman_Effects.cpp
  src/entities/TMHuman_Packets.cpp
  src/entities/TMItem.cpp
  src/entities/TMLeaf.cpp
  src/entities/TMShade.cpp
  src/gameplay/Mission.cpp
  src/gameplay/MrItemMix.cpp
  src/net/CPSock.cpp
  src/render/CFrame.cpp
  src/render/CMesh.cpp
  src/render/D3DDevice.cpp
  src/render/D3DEnumeration.cpp
  src/render/DXUtil.cpp
  src/render/GeomObject.cpp
  src/render/JBlur.cpp
  src/render/MeshManager.cpp
  src/render/RenderDevice.cpp
  src/render/RenderDevice_Geom.cpp
  src/render/RenderDevice_Rect.cpp
  src/render/RenderDevice_Shaders.cpp
  src/render/TMCamera.cpp
  src/render/TMFont2.cpp
  src/render/TMFont3.cpp
  src/render/TMLight.cpp
  src/render/TMMesh.cpp
  src/render/TMSkinMesh.cpp
  src/render/TextureManager.cpp
  src/scene/ObjectManager.cpp
  src/scene/TMDemoScene.cpp
  src/scene/TMFieldScene.cpp
  src/scene/TMFieldScene_FrameMove.cpp
  src/scene/TMFieldScene_Init.cpp
  src/scene/TMFieldScene_Combat.cpp
  src/scene/TMFieldScene_AutoSkill.cpp
  src/scene/TMFieldScene_Items.cpp
  src/scene/TMFieldScene_Input.cpp
  src/scene/TMFieldScene_Packets.cpp
  src/scene/TMFieldScene_PacketAttack.cpp
  src/scene/TMFieldScene_PacketItems.cpp
  src/scene/TMFieldScene_UI.cpp
  src/scene/TMFieldScene_Controls.cpp
  src/scene/TMFieldScene_HUD.cpp
  src/scene/TMFieldScene_MsgBox.cpp
  src/scene/TMFieldScene_Panels.cpp
  src/scene/TMObject.cpp
  src/scene/TMObjectContainer.cpp
  src/scene/TMScene.cpp
  src/scene/TMScene_Ground.cpp
  src/scene/TMScene_Packets.cpp
  src/scene/TMScene_Resources.cpp
  src/scene/TMSelectCharScene.cpp
  src/scene/TMSelectServerScene.cpp
  src/scene/TreeNode.cpp
  src/skills/TMSkillBash.cpp
  src/skills/TMSkillCure.cpp
  src/skills/TMSkillDoubleSwing.cpp
  src/skills/TMSkillExplosion2.cpp
  src/skills/TMSkillFire.cpp
  src/skills/TMSkillFlash.cpp
  src/skills/TMSkillFreezeBlade.cpp
  src/skills/TMSkillHaste.cpp
  src/skills/TMSkillHeal.cpp
  src/skills/TMSkillHeavenDust.cpp
  src/skills/TMSkillHolyTouch.cpp
  src/skills/TMSkillIceSpear.cpp
  src/skills/TMSkillJudgement.cpp
  src/skills/TMSkillLusterFurnish.cpp
  src/skills/TMSkillMagicArrow.cpp
  src/skills/TMSkillMagicShield.cpp
  src/skills/TMSkillMeteorStorm.cpp
  src/skills/TMSkillPoison.cpp
  src/skills/TMSkillSlowSlash.cpp
  src/skills/TMSkillSnow.cpp
  src/skills/TMSkillSpChange.cpp
  src/skills/TMSkillSpeedUp.cpp
  src/skills/TMSkillThunderBolt.cpp
  src/skills/TMSkillTownPortal.cpp
  src/ui/ComposeHub.cpp
  src/ui/ImGuiOverlay.cpp
  src/ui/MarketHub.cpp
  src/ui/MmoStyle.cpp
  src/ui/QolHub.cpp
  src/ui/SControl.cpp
  src/ui/SControl_Buttons.cpp
  src/ui/SControl_List.cpp
  src/ui/SControl_Text.cpp
  src/ui/SControlContainer.cpp
  src/ui/SGrid.cpp
  src/ui/SGrid_Input.cpp
  src/ui/SGrid_Tooltip.cpp
  src/ui/SGrid_Trade.cpp
  src/world/TMGate.cpp
  src/world/TMGround.cpp
  src/world/TMGround_Render.cpp
  src/world/TMGround_Tables.cpp
  src/world/TMHouse.cpp
  src/world/TMRain.cpp
  src/world/TMSea.cpp
  src/world/TMShip.cpp
  src/world/TMSky.cpp
  src/world/TMSnow.cpp
  src/world/TMSun.cpp
  src/world/TMTree.cpp
  src/platform/vfs.cpp
  src/platform/d3dx_compat.cpp
  src/platform/font_ft2.cpp
  src/platform/net_transport.cpp
  src/platform/audio_sdl.cpp
  src/platform/audio_compat.cpp
  src/platform/sdl_host.cpp
)

if(TM_BACKEND STREQUAL "NULL")
  list(APPEND TMPROJECT_SOURCES src/platform/d3d9_null.cpp)
elseif(TM_BACKEND STREQUAL "WEBGPU")
  list(APPEND TMPROJECT_SOURCES
    src/platform/d3d9_wgpu/tex_decode.cpp
    src/platform/d3d9_wgpu/d3d9_wgpu.cpp
    src/platform/imgui_d3d9_sdl.cpp
  )
else()
  message(FATAL_ERROR "Unsupported TM_BACKEND='${TM_BACKEND}' (expected WEBGPU or NULL)")
endif()

set(TMPROJECT_IMGUI_SOURCES
  third_party/imgui/imgui.cpp
  third_party/imgui/imgui_draw.cpp
  third_party/imgui/imgui_tables.cpp
  third_party/imgui/imgui_widgets.cpp
)

add_executable(TMProject ${TMPROJECT_SOURCES} ${TMPROJECT_IMGUI_SOURCES})

target_include_directories(TMProject
  BEFORE PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/compat_inc
)

target_include_directories(TMProject
  PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/src
    ${CMAKE_CURRENT_SOURCE_DIR}/third_party/imgui
)

target_compile_features(TMProject PRIVATE cxx_std_17)

target_compile_definitions(TMProject
  PRIVATE
    $<$<CONFIG:Debug>:_DEBUG>
    $<$<CONFIG:Release>:NDEBUG>
    $<$<STREQUAL:${TM_BACKEND},WEBGPU>:TM_BACKEND_WEBGPU>
)

target_compile_options(TMProject
  PRIVATE
    -fno-strict-aliasing
    -Wno-unknown-pragmas
    -Wno-format-security
    -Wno-switch
    -Wno-unused-value
    -Wno-deprecated-declarations
    $<$<CXX_COMPILER_ID:Clang>:-Wno-writable-strings -Wno-invalid-source-encoding -Wno-c++11-narrowing>
    $<$<CXX_COMPILER_ID:GNU>:-Wno-write-strings -Wno-narrowing>
)

target_precompile_headers(TMProject
  PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/src/core/pch.h
)

set_source_files_properties(
  ${CMAKE_CURRENT_SOURCE_DIR}/src/render/D3DEnumeration.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/render/DXUtil.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/vfs.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3dx_compat.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/font_ft2.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/net_transport.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/audio_sdl.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/sdl_host.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3d9_null.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3d9_wgpu/tex_decode.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3d9_wgpu/d3d9_wgpu.cpp
  ${TMPROJECT_IMGUI_SOURCES}
  PROPERTIES
    SKIP_PRECOMPILE_HEADERS ON
)

if(EMSCRIPTEN)
  target_compile_options(TMProject
    PRIVATE
      --use-port=sdl2
      --use-port=freetype
      --use-port=emdawnwebgpu
  )
  target_link_libraries(TMProject
    PRIVATE
      w2_shared
      tm_crypto
      tmclient_ffi
  )
  target_link_options(TMProject
    PRIVATE
      --use-port=sdl2
      --use-port=freetype
      --use-port=emdawnwebgpu
      -lwebsocket.js
      -sALLOW_MEMORY_GROWTH=1
      -sINITIAL_MEMORY=268435456
      -sMAXIMUM_MEMORY=2147483648
      -sSTACK_SIZE=8388608
      -sFORCE_FILESYSTEM=1
      -sMODULARIZE=1
      -sEXPORT_NAME=createDerustModule
      "-sEXPORTED_RUNTIME_METHODS=['FS','ccall','cwrap','UTF8ToString','stringToUTF8']"
      "-sEXPORTED_FUNCTIONS=['_main','_tm_web_start','_tm_web_background_tick','_tm_vfs_register_manifest_entry','_tm_vfs_mark_local','_tm_vfs_mark_failed']"
  )
  set_target_properties(TMProject PROPERTIES SUFFIX ".js")
else()
  find_package(PkgConfig REQUIRED)
  pkg_check_modules(SDL2 REQUIRED IMPORTED_TARGET sdl2)
  pkg_check_modules(FREETYPE REQUIRED IMPORTED_TARGET freetype2)
  target_link_libraries(TMProject
    PRIVATE
      w2_shared
      tm_crypto
      tmclient_ffi
      PkgConfig::SDL2
      PkgConfig::FREETYPE
      pthread
      dl
      m
  )
  if(TM_BACKEND STREQUAL "WEBGPU")
    target_include_directories(TMProject PRIVATE "${WGPU_NATIVE_DIR}/include")
    target_link_libraries(TMProject PRIVATE "${WGPU_NATIVE_DIR}/lib/libwgpu_native.so")
    set_target_properties(TMProject PROPERTIES
      BUILD_RPATH "${WGPU_NATIVE_DIR}/lib"
      INSTALL_RPATH "${WGPU_NATIVE_DIR}/lib"
    )
  endif()
endif()

source_group(TREE ${CMAKE_CURRENT_SOURCE_DIR}/src FILES ${TMPROJECT_SOURCES})
